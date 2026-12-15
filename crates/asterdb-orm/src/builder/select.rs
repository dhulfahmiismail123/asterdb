use crate::builder::prepared::PreparedQuery;
use crate::driver::sqlite::QueryExecutor;
use crate::expr::{
    AggregateExpr, ColumnRef, Direction, FilterNode, GlobalScope, IntoExpr, JoinOn, SingleTable,
    SubqueryAst, TypedSqlFragment, TypedSubquery, render_reindexed_subquery,
};
use crate::{Column, TableMeta};
use asterdb_core::{BindContext, CompiledQuery, Dialect, Error, Result, SqliteDialect};
use sqlx::sqlite::SqliteRow;
use sqlx::{FromRow, Row};
use std::marker::PhantomData;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllColumns;

pub const fn all() -> AllColumns {
    AllColumns
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NullableColumn<T, V> {
    pub table: &'static str,
    pub name: &'static str,
    _marker: PhantomData<fn() -> (T, V)>,
}

impl<T, V> Column<T, V> {
    pub const fn nullable(self) -> NullableColumn<T, V> {
        NullableColumn {
            table: self.table,
            name: self.name,
            _marker: PhantomData,
        }
    }
}

pub struct RequiredJoin;
pub struct OptionalJoin;

pub struct FromOnly<T>(PhantomData<fn() -> T>);
pub struct InnerJoined<Prev, R>(PhantomData<fn() -> (Prev, R)>);
pub struct LeftJoined<Prev, R>(PhantomData<fn() -> (Prev, R)>);

pub struct Ungrouped;
pub struct Grouped;

pub struct Here;
pub struct There<Idx>(PhantomData<Idx>);

pub trait TableInScope<Tbl, Mode, Idx> {}

impl<T> TableInScope<T, RequiredJoin, Here> for GlobalScope {}
impl<T> TableInScope<T, OptionalJoin, Here> for GlobalScope {}

impl<T> TableInScope<T, RequiredJoin, Here> for FromOnly<T> {}
impl<T> TableInScope<T, OptionalJoin, Here> for FromOnly<T> {}

impl<Prev, R> TableInScope<R, RequiredJoin, Here> for InnerJoined<Prev, R> {}
impl<Prev, R> TableInScope<R, OptionalJoin, Here> for InnerJoined<Prev, R> {}
impl<Prev, R, T, M, Idx> TableInScope<T, M, There<Idx>> for InnerJoined<Prev, R> where
    Prev: TableInScope<T, M, Idx>
{
}

impl<Prev, R> TableInScope<R, OptionalJoin, Here> for LeftJoined<Prev, R> {}
impl<Prev, R, T, M, Idx> TableInScope<T, M, There<Idx>> for LeftJoined<Prev, R> where
    Prev: TableInScope<T, M, Idx>
{
}

pub trait TablesInScope<Scope, Idx> {}

impl<Scope> TablesInScope<Scope, ()> for GlobalScope {}

impl<Scope, T, Idx> TablesInScope<Scope, Idx> for SingleTable<T> where
    Scope: TableInScope<T, OptionalJoin, Idx>
{
}

impl<Scope, A, B, IdxA, IdxB> TablesInScope<Scope, (IdxA, IdxB)> for (A, B)
where
    A: TablesInScope<Scope, IdxA>,
    B: TablesInScope<Scope, IdxB>,
{
}

pub trait SqliteDecode: Sized {
    fn decode_sqlite(row: &SqliteRow, index: usize) -> Result<Self>;
}

macro_rules! impl_sqlite_decode {
    ($($ty:ty),*) => {
        $(
            impl SqliteDecode for $ty {
                fn decode_sqlite(row: &SqliteRow, index: usize) -> Result<Self> {
                    row.try_get(index).map_err(|e| Error::Database(e.to_string()))
                }
            }

            impl SqliteDecode for Option<$ty> {
                fn decode_sqlite(row: &SqliteRow, index: usize) -> Result<Self> {
                    row.try_get(index).map_err(|e| Error::Database(e.to_string()))
                }
            }
        )*
    };
}

impl_sqlite_decode!(i32, i64, f64, bool, String, Vec<u8>);

pub enum ProjectionExpr {
    Col(ColumnRef),
    Agg(AggregateExpr<(), ()>),
    Raw(crate::expr::SqlFragment),
}

impl ProjectionExpr {
    pub fn render<D: Dialect>(&self, ctx: &mut BindContext<D>, has_joins: bool) -> String {
        match self {
            Self::Col(c) => c.render::<D>(has_joins),
            Self::Agg(a) => a.render::<D>(has_joins),
            Self::Raw(f) => f.render(ctx, has_joins),
        }
    }
}

pub trait SingleColumnItem<Scope, Idx> {
    type Output: SqliteDecode;
    fn projection_expr(&self) -> ProjectionExpr;
}

impl<T, V, Scope, Idx> SingleColumnItem<Scope, Idx> for Column<T, V>
where
    Scope: TableInScope<T, RequiredJoin, Idx>,
    V: SqliteDecode,
{
    type Output = V;
    fn projection_expr(&self) -> ProjectionExpr {
        ProjectionExpr::Col(self.col_ref())
    }
}

impl<T, V, Scope, Idx> SingleColumnItem<Scope, Idx> for NullableColumn<T, V>
where
    Scope: TableInScope<T, OptionalJoin, Idx>,
    Option<V>: SqliteDecode,
{
    type Output = Option<V>;
    fn projection_expr(&self) -> ProjectionExpr {
        ProjectionExpr::Col(ColumnRef {
            table: self.table,
            name: self.name,
        })
    }
}

impl<T, Out, Scope, Idx> SingleColumnItem<Scope, Idx> for AggregateExpr<T, Out>
where
    Scope: TableInScope<T, OptionalJoin, Idx>,
    Out: SqliteDecode,
{
    type Output = Out;
    fn projection_expr(&self) -> ProjectionExpr {
        ProjectionExpr::Agg(AggregateExpr::new(self.func, self.col))
    }
}

impl<Out, Scope> SingleColumnItem<Scope, ()> for TypedSqlFragment<Out>
where
    Out: SqliteDecode,
{
    type Output = Out;
    fn projection_expr(&self) -> ProjectionExpr {
        ProjectionExpr::Raw(self.fragment.clone())
    }
}

pub trait Selectable<Scope, Idx = ()> {
    type Output;
    fn render_projection<D: Dialect>(
        &self,
        ctx: &mut BindContext<D>,
        from_table: &'static str,
        has_joins: bool,
    ) -> String;
    fn decode_sqlite(&self, row: &SqliteRow) -> Result<Self::Output>;
}

impl<T: TableMeta> Selectable<FromOnly<T>, ()> for AllColumns
where
    T::Model: for<'r> FromRow<'r, SqliteRow>,
{
    type Output = T::Model;

    fn render_projection<D: Dialect>(
        &self,
        _ctx: &mut BindContext<D>,
        _from_table: &'static str,
        _has_joins: bool,
    ) -> String {
        T::all_columns()
            .iter()
            .map(|c| D::quote_ident(c))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn decode_sqlite(&self, row: &SqliteRow) -> Result<Self::Output> {
        T::Model::from_row(row).map_err(|e| Error::Database(e.to_string()))
    }
}

macro_rules! impl_tuple_selectable {
    ($(($($idx:tt : $param:ident : $iparam:ident),+)),+ $(,)?) => {
        $(
            impl<Scope, $($param, $iparam),+> Selectable<Scope, ($($iparam,)+)> for ($($param,)+)
            where
                $($param: SingleColumnItem<Scope, $iparam>,)+
            {
                type Output = ($($param::Output,)+);

                fn render_projection<D: Dialect>(
                    &self,
                    ctx: &mut BindContext<D>,
                    _from_table: &'static str,
                    has_joins: bool,
                ) -> String {
                    let parts = vec![
                        $(
                            format!(
                                "{} AS {}",
                                self.$idx.projection_expr().render::<D>(ctx, has_joins),
                                D::quote_ident(&format!("__c{}", $idx))
                            )
                        ),+
                    ];
                    parts.join(", ")
                }

                fn decode_sqlite(&self, row: &SqliteRow) -> Result<Self::Output> {
                    Ok((
                        $(
                            <$param::Output as SqliteDecode>::decode_sqlite(row, $idx)?,
                        )+
                    ))
                }
            }
        )+
    };
}

impl_tuple_selectable!(
    (0: C0: I0),
    (0: C0: I0, 1: C1: I1),
    (0: C0: I0, 1: C1: I1, 2: C2: I2),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7, 8: C8: I8),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7, 8: C8: I8, 9: C9: I9),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7, 8: C8: I8, 9: C9: I9, 10: C10: I10),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7, 8: C8: I8, 9: C9: I9, 10: C10: I10, 11: C11: I11),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7, 8: C8: I8, 9: C9: I9, 10: C10: I10, 11: C11: I11, 12: C12: I12),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7, 8: C8: I8, 9: C9: I9, 10: C10: I10, 11: C11: I11, 12: C12: I12, 13: C13: I13),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7, 8: C8: I8, 9: C9: I9, 10: C10: I10, 11: C11: I11, 12: C12: I12, 13: C13: I13, 14: C14: I14),
    (0: C0: I0, 1: C1: I1, 2: C2: I2, 3: C3: I3, 4: C4: I4, 5: C5: I5, 6: C6: I6, 7: C7: I7, 8: C8: I8, 9: C9: I9, 10: C10: I10, 11: C11: I11, 12: C12: I12, 13: C13: I13, 14: C14: I14, 15: C15: I15),
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    Left,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinEntry {
    pub kind: JoinKind,
    pub table: &'static str,
    pub left: ColumnRef,
    pub right: ColumnRef,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderEntry {
    pub col: ColumnRef,
    pub direction: Direction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CteDef {
    pub name: String,
    pub query: SubqueryAst,
}

pub struct UnboundSelect<P> {
    pub(crate) projection: P,
    pub(crate) ctes: Vec<CteDef>,
}

impl<P> UnboundSelect<P> {
    pub fn new(projection: P) -> Self {
        Self {
            projection,
            ctes: Vec::new(),
        }
    }

    pub fn with_ctes(projection: P, ctes: Vec<CteDef>) -> Self {
        Self { projection, ctes }
    }

    pub fn from<T: TableMeta>(self, _table: T) -> SelectBuilder<P, FromOnly<T>, Ungrouped> {
        SelectBuilder {
            projection: self.projection,
            ctes: self.ctes,
            from_table: T::table_name(),
            joins: Vec::new(),
            filter: None,
            group_by: Vec::new(),
            having: None,
            order_by: Vec::new(),
            limit: None,
            offset: None,
            _scope: PhantomData,
            _group_state: PhantomData,
        }
    }

    pub fn from_cte(self, cte: &CteDef) -> SelectBuilder<P, GlobalScope, Ungrouped> {
        SelectBuilder {
            projection: self.projection,
            ctes: self.ctes,
            from_table: Box::leak(cte.name.clone().into_boxed_str()),
            joins: Vec::new(),
            filter: None,
            group_by: Vec::new(),
            having: None,
            order_by: Vec::new(),
            limit: None,
            offset: None,
            _scope: PhantomData,
            _group_state: PhantomData,
        }
    }
}

pub struct SelectBuilder<P, Scope, GroupState = Ungrouped> {
    pub(crate) projection: P,
    pub(crate) ctes: Vec<CteDef>,
    pub(crate) from_table: &'static str,
    pub(crate) joins: Vec<JoinEntry>,
    pub(crate) filter: Option<FilterNode>,
    pub(crate) group_by: Vec<ColumnRef>,
    pub(crate) having: Option<FilterNode>,
    pub(crate) order_by: Vec<OrderEntry>,
    pub(crate) limit: Option<u64>,
    pub(crate) offset: Option<u64>,
    pub(crate) _scope: PhantomData<fn() -> Scope>,
    pub(crate) _group_state: PhantomData<fn() -> GroupState>,
}

struct PlaceholderDialect;

impl Dialect for PlaceholderDialect {
    fn name() -> &'static str {
        "placeholder"
    }

    fn placeholder(index: usize) -> String {
        format!("__ASTERDB_PARAM_{}__", index - 1)
    }
}

impl<P, Scope, GroupState, SelIdx> TypedSubquery<P::Output, SelIdx>
    for SelectBuilder<P, Scope, GroupState>
where
    P: Selectable<Scope, SelIdx>,
{
    fn into_subquery_ast(self) -> SubqueryAst {
        let compiled = self.to_sql::<PlaceholderDialect, SelIdx>();
        SubqueryAst {
            sql_template: compiled.sql,
            params: compiled.params,
        }
    }
}

impl<P, Scope, GroupState> SelectBuilder<P, Scope, GroupState> {
    pub fn with_cte(mut self, cte: &CteDef) -> Self {
        self.ctes.push(cte.clone());
        self
    }

    pub fn inner_join<R: TableMeta, L, Idx>(
        mut self,
        _table: R,
        on: JoinOn<L, R>,
    ) -> SelectBuilder<P, InnerJoined<Scope, R>, GroupState>
    where
        Scope: TableInScope<L, OptionalJoin, Idx>,
    {
        self.joins.push(JoinEntry {
            kind: JoinKind::Inner,
            table: R::table_name(),
            left: on.left,
            right: on.right,
        });
        SelectBuilder {
            projection: self.projection,
            ctes: self.ctes,
            from_table: self.from_table,
            joins: self.joins,
            filter: self.filter,
            group_by: self.group_by,
            having: self.having,
            order_by: self.order_by,
            limit: self.limit,
            offset: self.offset,
            _scope: PhantomData,
            _group_state: PhantomData,
        }
    }

    pub fn left_join<R: TableMeta, L, Idx>(
        mut self,
        _table: R,
        on: JoinOn<L, R>,
    ) -> SelectBuilder<P, LeftJoined<Scope, R>, GroupState>
    where
        Scope: TableInScope<L, OptionalJoin, Idx>,
    {
        self.joins.push(JoinEntry {
            kind: JoinKind::Left,
            table: R::table_name(),
            left: on.left,
            right: on.right,
        });
        SelectBuilder {
            projection: self.projection,
            ctes: self.ctes,
            from_table: self.from_table,
            joins: self.joins,
            filter: self.filter,
            group_by: self.group_by,
            having: self.having,
            order_by: self.order_by,
            limit: self.limit,
            offset: self.offset,
            _scope: PhantomData,
            _group_state: PhantomData,
        }
    }

    pub fn where_clause<Idx, E: IntoExpr>(mut self, expr: E) -> Self
    where
        E::Tables: TablesInScope<Scope, Idx>,
    {
        let node = expr.into_filter_node();
        self.filter = Some(match self.filter {
            Some(existing) => FilterNode::And(vec![existing, node]),
            None => node,
        });
        self
    }

    pub fn group_by<T, V, Idx>(mut self, col: Column<T, V>) -> SelectBuilder<P, Scope, Grouped>
    where
        Scope: TableInScope<T, OptionalJoin, Idx>,
    {
        self.group_by.push(col.col_ref());
        SelectBuilder {
            projection: self.projection,
            ctes: self.ctes,
            from_table: self.from_table,
            joins: self.joins,
            filter: self.filter,
            group_by: self.group_by,
            having: self.having,
            order_by: self.order_by,
            limit: self.limit,
            offset: self.offset,
            _scope: PhantomData,
            _group_state: PhantomData,
        }
    }

    pub fn order_by<T, V, Idx>(mut self, col: Column<T, V>, direction: Direction) -> Self
    where
        Scope: TableInScope<T, OptionalJoin, Idx>,
    {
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

    pub fn to_sql<D: Dialect, SelIdx>(&self) -> CompiledQuery
    where
        P: Selectable<Scope, SelIdx>,
    {
        let mut ctx = BindContext::<D>::new();
        let has_joins = !self.joins.is_empty();
        let mut sql = String::new();

        if !self.ctes.is_empty() {
            let cte_parts: Vec<String> = self
                .ctes
                .iter()
                .map(|cte| {
                    let body = render_reindexed_subquery::<D>(&cte.query, &mut ctx);
                    format!("{} AS ({body})", D::quote_ident(&cte.name))
                })
                .collect();
            sql.push_str(&format!("WITH {} ", cte_parts.join(", ")));
        }

        let base_table = D::quote_ident(self.from_table);
        let proj_sql = self
            .projection
            .render_projection::<D>(&mut ctx, self.from_table, has_joins);

        sql.push_str(&format!("SELECT {proj_sql} FROM {base_table}"));

        for join in &self.joins {
            let kw = match join.kind {
                JoinKind::Inner => "INNER JOIN",
                JoinKind::Left => "LEFT JOIN",
            };
            sql.push_str(&format!(
                " {kw} {} ON {} = {}",
                D::quote_ident(join.table),
                join.left.render::<D>(true),
                join.right.render::<D>(true)
            ));
        }

        if let Some(ref filter) = self.filter {
            let where_sql = filter.to_sql(&mut ctx, has_joins);
            sql.push_str(&format!(" WHERE {where_sql}"));
        }

        if !self.group_by.is_empty() {
            let gb_cols: Vec<String> = self
                .group_by
                .iter()
                .map(|c| c.render::<D>(has_joins))
                .collect();
            sql.push_str(&format!(" GROUP BY {}", gb_cols.join(", ")));
        }

        if let Some(ref having) = self.having {
            let having_sql = having.to_sql(&mut ctx, has_joins);
            sql.push_str(&format!(" HAVING {having_sql}"));
        }

        if !self.order_by.is_empty() {
            let items: Vec<String> = self
                .order_by
                .iter()
                .map(|o| {
                    let dir = match o.direction {
                        Direction::Asc => "ASC",
                        Direction::Desc => "DESC",
                    };
                    format!("{} {dir}", o.col.render::<D>(has_joins))
                })
                .collect();
            sql.push_str(&format!(" ORDER BY {}", items.join(", ")));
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

    pub fn prepare<SelIdx>(&self) -> PreparedQuery<P::Output>
    where
        P: Selectable<Scope, SelIdx> + Clone + Send + Sync + 'static,
    {
        let compiled = self.to_sql::<SqliteDialect, SelIdx>();
        let proj = self.projection.clone();
        PreparedQuery::new(compiled, move |row| proj.decode_sqlite(row))
    }

    pub async fn fetch_all<SelIdx, E: QueryExecutor>(&self, db: &E) -> Result<Vec<P::Output>>
    where
        P: Selectable<Scope, SelIdx>,
    {
        let compiled = self.to_sql::<SqliteDialect, SelIdx>();
        let rows = db.fetch_raw_rows(compiled).await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            out.push(self.projection.decode_sqlite(row)?);
        }
        Ok(out)
    }

    pub async fn fetch_optional<SelIdx, E: QueryExecutor>(
        &self,
        db: &E,
    ) -> Result<Option<P::Output>>
    where
        P: Selectable<Scope, SelIdx>,
    {
        let mut compiled = self.to_sql::<SqliteDialect, SelIdx>();
        if self.limit.is_none() {
            let ph = SqliteDialect::placeholder(compiled.params.len() + 1);
            compiled.sql.push_str(&format!(" LIMIT {ph}"));
            compiled.params.push(1_i64.into());
        }
        let rows = db.fetch_raw_rows(compiled).await?;
        match rows.first() {
            Some(row) => Ok(Some(self.projection.decode_sqlite(row)?)),
            None => Ok(None),
        }
    }

    pub async fn fetch_one<SelIdx, E: QueryExecutor>(&self, db: &E) -> Result<P::Output>
    where
        P: Selectable<Scope, SelIdx>,
    {
        self.fetch_optional(db).await?.ok_or(Error::RowNotFound)
    }
}

impl<P, Scope> SelectBuilder<P, Scope, Grouped> {
    pub fn having<Idx, E: IntoExpr>(mut self, expr: E) -> Self
    where
        E::Tables: TablesInScope<Scope, Idx>,
    {
        let node = expr.into_filter_node();
        self.having = Some(match self.having {
            Some(existing) => FilterNode::And(vec![existing, node]),
            None => node,
        });
        self
    }
}
