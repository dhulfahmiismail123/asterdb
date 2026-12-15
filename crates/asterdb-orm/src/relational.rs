use crate::builder::OrderEntry;
use crate::driver::sqlite::QueryExecutor;
use crate::expr::{ColumnRef, Direction, FilterNode, IntoExpr, SingleTable};
use crate::{Column, SameColumnBase, TableMeta};
use asterdb_core::{
    BindContext, CompiledQuery, Dialect, Error, PostgresDialect, Result, SqliteDialect,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use sqlx::Row;
use std::marker::PhantomData;

pub trait RelationalModel: DeserializeOwned + Send + Sync + 'static {
    type Table: TableMeta<Model = Self>;
    fn table_name() -> &'static str;
    fn all_columns() -> &'static [&'static str];
}

pub trait HasRelations: TableMeta {
    type Relations;
    fn relations() -> Self::Relations;
}

#[derive(Debug, Clone, Copy)]
pub struct OneRel;

#[derive(Debug, Clone, Copy)]
pub struct ManyRel;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cardinality {
    One,
    Many,
}

#[derive(Debug)]
pub struct RelationDef<ParentModel, ChildModel, Card> {
    pub name: &'static str,
    pub cardinality: Cardinality,
    pub from: ColumnRef,
    pub to: ColumnRef,
    pub child_table: &'static str,
    pub child_columns: &'static [&'static str],
    _marker: PhantomData<(ParentModel, ChildModel, Card)>,
}

impl<P, C, Card> Clone for RelationDef<P, C, Card> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P, C, Card> Copy for RelationDef<P, C, Card> {}

impl<P, C> RelationDef<P, C, OneRel> {
    pub const fn new_one(
        name: &'static str,
        from: ColumnRef,
        to: ColumnRef,
        child_table: &'static str,
        child_columns: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            cardinality: Cardinality::One,
            from,
            to,
            child_table,
            child_columns,
            _marker: PhantomData,
        }
    }
}

impl<P, C> RelationDef<P, C, ManyRel> {
    pub const fn new_many(
        name: &'static str,
        from: ColumnRef,
        to: ColumnRef,
        child_table: &'static str,
        child_columns: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            cardinality: Cardinality::Many,
            from,
            to,
            child_table,
            child_columns,
            _marker: PhantomData,
        }
    }
}

pub const fn assert_relation_compatible<SrcTbl, FromTbl, ToTbl, V1, V2>(
    _src: &SrcTbl,
    _from: &Column<FromTbl, V1>,
    _to: &Column<ToTbl, V2>,
) where
    SrcTbl: TableMeta,
    FromTbl: TableMeta,
    ToTbl: TableMeta,
    V1: SameColumnBase<V2>,
{
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnSelection {
    All,
    Include(Vec<&'static str>),
    Exclude(Vec<&'static str>),
}

impl ColumnSelection {
    pub fn resolve(&self, all: &'static [&'static str]) -> Vec<&'static str> {
        match self {
            Self::All => all.to_vec(),
            Self::Include(cols) => all.iter().copied().filter(|c| cols.contains(c)).collect(),
            Self::Exclude(cols) => all.iter().copied().filter(|c| !cols.contains(c)).collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChildRelationSpec {
    pub name: &'static str,
    pub cardinality: Cardinality,
    pub from: ColumnRef,
    pub to: ColumnRef,
    pub child_table: &'static str,
    pub child_columns: &'static [&'static str],
    pub selection: ColumnSelection,
    pub filter: Option<FilterNode>,
    pub order_by: Vec<OrderEntry>,
    pub limit: Option<u64>,
    pub children: Vec<ChildRelationSpec>,
}

pub struct ChildIncludeBuilder<ChildModel: RelationalModel> {
    pub(crate) spec: ChildRelationSpec,
    _marker: PhantomData<fn() -> ChildModel>,
}

impl<ChildModel: RelationalModel> ChildIncludeBuilder<ChildModel> {
    pub fn new(
        name: &'static str,
        cardinality: Cardinality,
        from: ColumnRef,
        to: ColumnRef,
        child_table: &'static str,
        child_columns: &'static [&'static str],
    ) -> Self {
        Self {
            spec: ChildRelationSpec {
                name,
                cardinality,
                from,
                to,
                child_table,
                child_columns,
                selection: ColumnSelection::All,
                filter: None,
                order_by: Vec::new(),
                limit: None,
                children: Vec::new(),
            },
            _marker: PhantomData,
        }
    }

    pub fn columns(mut self, sel: ColumnSelection) -> Self {
        self.spec.selection = sel;
        self
    }

    pub fn where_clause<E>(mut self, expr: E) -> Self
    where
        E: IntoExpr<Tables = SingleTable<ChildModel::Table>>,
    {
        let node = expr.into_filter_node();
        self.spec.filter = Some(match self.spec.filter {
            Some(existing) => FilterNode::And(vec![existing, node]),
            None => node,
        });
        self
    }

    pub fn order_by<V>(mut self, col: Column<ChildModel::Table, V>, direction: Direction) -> Self {
        self.spec.order_by.push(OrderEntry {
            col: col.col_ref(),
            direction,
        });
        self
    }

    pub fn limit(mut self, limit: u64) -> Self {
        self.spec.limit = Some(limit);
        self
    }

    pub fn with<GrandChild, Card, F>(mut self, rel_selector: F) -> Self
    where
        ChildModel::Table: HasRelations,
        GrandChild: RelationalModel,
        F: FnOnce(
            <ChildModel::Table as HasRelations>::Relations,
        ) -> RelationDef<ChildModel, GrandChild, Card>,
    {
        let rel = rel_selector(<ChildModel::Table as HasRelations>::relations());
        self.spec.children.push(ChildRelationSpec {
            name: rel.name,
            cardinality: rel.cardinality,
            from: rel.from,
            to: rel.to,
            child_table: rel.child_table,
            child_columns: rel.child_columns,
            selection: ColumnSelection::All,
            filter: None,
            order_by: Vec::new(),
            limit: None,
            children: Vec::new(),
        });
        self
    }

    pub fn with_filtered<GrandChild, Card, F, B>(mut self, rel_selector: F, configure: B) -> Self
    where
        ChildModel::Table: HasRelations,
        GrandChild: RelationalModel,
        F: FnOnce(
            <ChildModel::Table as HasRelations>::Relations,
        ) -> RelationDef<ChildModel, GrandChild, Card>,
        B: FnOnce(ChildIncludeBuilder<GrandChild>) -> ChildIncludeBuilder<GrandChild>,
    {
        let rel = rel_selector(<ChildModel::Table as HasRelations>::relations());
        let child_builder = ChildIncludeBuilder::new(
            rel.name,
            rel.cardinality,
            rel.from,
            rel.to,
            rel.child_table,
            rel.child_columns,
        );
        let configured = configure(child_builder);
        self.spec.children.push(configured.spec);
        self
    }
}

pub struct RelationalQueryBuilder<T: HasRelations, Out = Value> {
    selection: ColumnSelection,
    filter: Option<FilterNode>,
    order_by: Vec<OrderEntry>,
    limit: Option<u64>,
    offset: Option<u64>,
    relations: Vec<ChildRelationSpec>,
    _marker: PhantomData<fn() -> (T, Out)>,
}

impl<T: HasRelations> RelationalQueryBuilder<T, Value> {
    pub fn new() -> Self {
        Self {
            selection: ColumnSelection::All,
            filter: None,
            order_by: Vec::new(),
            limit: None,
            offset: None,
            relations: Vec::new(),
            _marker: PhantomData,
        }
    }
}

impl<T: HasRelations> Default for RelationalQueryBuilder<T, Value> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: HasRelations, Out> RelationalQueryBuilder<T, Out> {
    pub fn deserialize_as<NewOut: DeserializeOwned>(self) -> RelationalQueryBuilder<T, NewOut> {
        RelationalQueryBuilder {
            selection: self.selection,
            filter: self.filter,
            order_by: self.order_by,
            limit: self.limit,
            offset: self.offset,
            relations: self.relations,
            _marker: PhantomData,
        }
    }

    pub fn columns(mut self, sel: ColumnSelection) -> Self {
        self.selection = sel;
        self
    }

    pub fn where_clause<E>(mut self, expr: E) -> Self
    where
        E: IntoExpr<Tables = SingleTable<T>>,
    {
        let node = expr.into_filter_node();
        self.filter = Some(match self.filter {
            Some(existing) => FilterNode::And(vec![existing, node]),
            None => node,
        });
        self
    }

    pub fn order_by<V>(mut self, col: Column<T, V>, direction: Direction) -> Self {
        self.order_by.push(OrderEntry {
            col: col.col_ref(),
            direction,
        });
        self
    }

    pub fn limit(mut self, limit: u64) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn offset(mut self, offset: u64) -> Self {
        self.offset = Some(offset);
        self
    }

    pub fn with<ChildModel, Card, F>(mut self, rel_selector: F) -> Self
    where
        ChildModel: RelationalModel,
        F: FnOnce(T::Relations) -> RelationDef<T::Model, ChildModel, Card>,
    {
        let rel = rel_selector(T::relations());
        self.relations.push(ChildRelationSpec {
            name: rel.name,
            cardinality: rel.cardinality,
            from: rel.from,
            to: rel.to,
            child_table: rel.child_table,
            child_columns: rel.child_columns,
            selection: ColumnSelection::All,
            filter: None,
            order_by: Vec::new(),
            limit: None,
            children: Vec::new(),
        });
        self
    }

    pub fn with_filtered<ChildModel, Card, F, B>(mut self, rel_selector: F, configure: B) -> Self
    where
        ChildModel: RelationalModel,
        F: FnOnce(T::Relations) -> RelationDef<T::Model, ChildModel, Card>,
        B: FnOnce(ChildIncludeBuilder<ChildModel>) -> ChildIncludeBuilder<ChildModel>,
    {
        let rel = rel_selector(T::relations());
        let child_builder = ChildIncludeBuilder::new(
            rel.name,
            rel.cardinality,
            rel.from,
            rel.to,
            rel.child_table,
            rel.child_columns,
        );
        let configured = configure(child_builder);
        self.relations.push(configured.spec);
        self
    }

    pub fn to_sql<D: Dialect>(&self) -> CompiledQuery {
        let mut ctx = BindContext::<D>::new();
        let root_table = T::table_name();
        let root_alias = "_r0";
        let root_cols = self.selection.resolve(T::all_columns());

        let json_obj_expr =
            build_json_object_sql::<D>(&mut ctx, root_alias, &root_cols, &self.relations, 1);

        let mut sql = format!(
            "SELECT {json_obj_expr} AS {} FROM {} AS {}",
            D::quote_ident("__aster_rel_json"),
            D::quote_ident(root_table),
            D::quote_ident(root_alias),
        );

        if let Some(ref filter) = self.filter {
            let cond = render_aliased_filter::<D>(filter, root_table, root_alias, &mut ctx);
            sql.push_str(&format!(" WHERE {cond}"));
        }

        if !self.order_by.is_empty() {
            let orders: Vec<String> = self
                .order_by
                .iter()
                .map(|o| {
                    let dir = match o.direction {
                        Direction::Asc => "ASC",
                        Direction::Desc => "DESC",
                    };
                    format!(
                        "{}.{} {dir}",
                        D::quote_ident(root_alias),
                        D::quote_ident(o.col.name)
                    )
                })
                .collect();
            sql.push_str(&format!(" ORDER BY {}", orders.join(", ")));
        }

        if let Some(limit) = self.limit {
            let ph = ctx.bind(limit as i64);
            sql.push_str(&format!(" LIMIT {ph}"));
        }

        if let Some(offset) = self.offset {
            let ph = ctx.bind(offset as i64);
            sql.push_str(&format!(" OFFSET {ph}"));
        }

        CompiledQuery::new(sql, ctx.into_params())
    }

    pub async fn find_many<E: QueryExecutor>(&self, db: &E) -> Result<Vec<Out>>
    where
        Out: DeserializeOwned,
    {
        let compiled = self.to_sql::<SqliteDialect>();
        let rows = db.fetch_raw_rows(compiled).await?;
        let mut results = Vec::with_capacity(rows.len());
        for row in &rows {
            let raw_json: String = row.try_get(0).map_err(|e| Error::Database(e.to_string()))?;
            let parsed: Out = serde_json::from_str(&raw_json)?;
            results.push(parsed);
        }
        Ok(results)
    }

    pub async fn find_first<E: QueryExecutor>(&self, db: &E) -> Result<Option<Out>>
    where
        Out: DeserializeOwned,
    {
        let mut compiled = self.to_sql::<SqliteDialect>();
        if self.limit.is_none() {
            let ph = SqliteDialect::placeholder(compiled.params.len() + 1);
            compiled.sql.push_str(&format!(" LIMIT {ph}"));
            compiled.params.push(1_i64.into());
        }
        let rows = db.fetch_raw_rows(compiled).await?;
        match rows.first() {
            Some(row) => {
                let raw_json: String =
                    row.try_get(0).map_err(|e| Error::Database(e.to_string()))?;
                let parsed: Out = serde_json::from_str(&raw_json)?;
                Ok(Some(parsed))
            }
            None => Ok(None),
        }
    }
}

fn build_json_object_sql<D: Dialect>(
    ctx: &mut BindContext<D>,
    alias: &str,
    columns: &[&'static str],
    relations: &[ChildRelationSpec],
    depth: usize,
) -> String {
    let is_pg = D::name() == PostgresDialect::name();
    let obj_fn = if is_pg {
        "json_build_object"
    } else {
        "json_object"
    };

    let mut pairs = Vec::with_capacity(columns.len() + relations.len());
    for &col in columns {
        let key_lit = format!("'{}'", col.replace('\'', "''"));
        let val_ref = format!("{}.{}", D::quote_ident(alias), D::quote_ident(col));
        pairs.push(format!("{key_lit}, {val_ref}"));
    }

    for (idx, rel) in relations.iter().enumerate() {
        let key_lit = format!("'{}'", rel.name.replace('\'', "''"));
        let subq = build_correlated_subquery::<D>(ctx, alias, rel, depth, idx);
        let wrapped = if !is_pg {
            format!("json(({subq}))")
        } else {
            format!("({subq})")
        };
        pairs.push(format!("{key_lit}, {wrapped}"));
    }

    format!("{obj_fn}({})", pairs.join(", "))
}

fn build_correlated_subquery<D: Dialect>(
    ctx: &mut BindContext<D>,
    parent_alias: &str,
    rel: &ChildRelationSpec,
    depth: usize,
    sibling_idx: usize,
) -> String {
    let is_pg = D::name() == PostgresDialect::name();
    let child_alias = format!("_r{depth}_{sibling_idx}");
    let inner_alias = format!("_i{depth}_{sibling_idx}");
    let child_cols = rel.selection.resolve(rel.child_columns);

    let inner_obj =
        build_json_object_sql::<D>(ctx, &inner_alias, &child_cols, &rel.children, depth + 1);

    let mut where_parts = vec![format!(
        "{}.{} = {}.{}",
        D::quote_ident(&inner_alias),
        D::quote_ident(rel.to.name),
        D::quote_ident(parent_alias),
        D::quote_ident(rel.from.name),
    )];

    if let Some(ref filter) = rel.filter {
        where_parts.push(render_aliased_filter::<D>(
            filter,
            rel.child_table,
            &inner_alias,
            ctx,
        ));
    }

    let mut inner_sql = format!(
        "SELECT {inner_obj} AS {} FROM {} AS {} WHERE {}",
        D::quote_ident("_item"),
        D::quote_ident(rel.child_table),
        D::quote_ident(&inner_alias),
        where_parts.join(" AND ")
    );

    if !rel.order_by.is_empty() {
        let orders: Vec<String> = rel
            .order_by
            .iter()
            .map(|o| {
                let dir = match o.direction {
                    Direction::Asc => "ASC",
                    Direction::Desc => "DESC",
                };
                format!(
                    "{}.{} {dir}",
                    D::quote_ident(&inner_alias),
                    D::quote_ident(o.col.name)
                )
            })
            .collect();
        inner_sql.push_str(&format!(" ORDER BY {}", orders.join(", ")));
    }

    match rel.cardinality {
        Cardinality::One => {
            inner_sql.push_str(" LIMIT 1");
            inner_sql
        }
        Cardinality::Many => {
            if let Some(limit) = rel.limit {
                let ph = ctx.bind(limit as i64);
                inner_sql.push_str(&format!(" LIMIT {ph}"));
            }
            if is_pg {
                format!(
                    "SELECT COALESCE(json_agg({}.{}), '[]'::json) FROM ({inner_sql}) AS {}",
                    D::quote_ident(&child_alias),
                    D::quote_ident("_item"),
                    D::quote_ident(&child_alias)
                )
            } else {
                format!(
                    "SELECT COALESCE(json_group_array(json({}.{})), json('[]')) FROM ({inner_sql}) AS {}",
                    D::quote_ident(&child_alias),
                    D::quote_ident("_item"),
                    D::quote_ident(&child_alias)
                )
            }
        }
    }
}

fn render_aliased_filter<D: Dialect>(
    filter: &FilterNode,
    target_table: &str,
    alias: &str,
    ctx: &mut BindContext<D>,
) -> String {
    let raw = filter.to_sql::<D>(ctx, true);
    let quoted_tbl = format!("{}.", D::quote_ident(target_table));
    let quoted_alias = format!("{}.", D::quote_ident(alias));
    raw.replace(&quoted_tbl, &quoted_alias)
}

#[macro_export]
macro_rules! include_cols {
    ($($col:expr),+ $(,)?) => {
        $crate::relational::ColumnSelection::Include(vec![$($col.name),+])
    };
}

#[macro_export]
macro_rules! exclude_cols {
    ($($col:expr),+ $(,)?) => {
        $crate::relational::ColumnSelection::Exclude(vec![$($col.name),+])
    };
}
