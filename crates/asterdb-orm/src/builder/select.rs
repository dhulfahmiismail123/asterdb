use crate::driver::sqlite::SqliteDb;
use crate::expr::{ColumnRef, Direction, FilterNode, IntoExpr, JoinOn};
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

pub struct Here;
pub struct There<Idx>(PhantomData<Idx>);

pub trait TableInScope<Tbl, Mode, Idx> {}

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

impl<Scope, T, Idx> TablesInScope<Scope, Idx> for crate::expr::SingleTable<T> where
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

pub trait SingleColumnItem<Scope, Idx> {
    type Output: SqliteDecode;
    fn column_ref(&self) -> ColumnRef;
}

impl<T, V, Scope, Idx> SingleColumnItem<Scope, Idx> for Column<T, V>
where
    Scope: TableInScope<T, RequiredJoin, Idx>,
    V: SqliteDecode,
{
    type Output = V;
    fn column_ref(&self) -> ColumnRef {
        self.col_ref()
    }
}

impl<T, V, Scope, Idx> SingleColumnItem<Scope, Idx> for NullableColumn<T, V>
where
    Scope: TableInScope<T, OptionalJoin, Idx>,
    Option<V>: SqliteDecode,
{
    type Output = Option<V>;
    fn column_ref(&self) -> ColumnRef {
        ColumnRef {
            table: self.table,
            name: self.name,
        }
    }
}

pub trait Selectable<Scope, Idx = ()> {
    type Output;
    fn render_projection<D: Dialect>(&self, from_table: &'static str, has_joins: bool) -> String;
    fn decode_sqlite(&self, row: &SqliteRow) -> Result<Self::Output>;
}

impl<T: TableMeta> Selectable<FromOnly<T>, ()> for AllColumns
where
    T::Model: for<'r> FromRow<'r, SqliteRow>,
{
    type Output = T::Model;

    fn render_projection<D: Dialect>(&self, _from_table: &'static str, _has_joins: bool) -> String {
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

                fn render_projection<D: Dialect>(&self, _from_table: &'static str, has_joins: bool) -> String {
                    let parts = vec![
                        $(
                            format!(
                                "{} AS {}",
                                self.$idx.column_ref().render::<D>(has_joins),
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

pub struct UnboundSelect<P> {
    pub(crate) projection: P,
}

impl<P> UnboundSelect<P> {
    pub fn new(projection: P) -> Self {
        Self { projection }
    }

    pub fn from<T: TableMeta>(self, _table: T) -> SelectBuilder<P, FromOnly<T>> {
        SelectBuilder {
            projection: self.projection,
            from_table: T::table_name(),
            joins: Vec::new(),
            filter: None,
            order_by: Vec::new(),
            limit: None,
            offset: None,
            _scope: PhantomData,
        }
    }
}

pub struct SelectBuilder<P, Scope> {
    pub(crate) projection: P,
    pub(crate) from_table: &'static str,
    pub(crate) joins: Vec<JoinEntry>,
    pub(crate) filter: Option<FilterNode>,
    pub(crate) order_by: Vec<OrderEntry>,
    pub(crate) limit: Option<u64>,
    pub(crate) offset: Option<u64>,
    pub(crate) _scope: PhantomData<fn() -> Scope>,
}

impl<P, Scope> SelectBuilder<P, Scope> {
    pub fn inner_join<R: TableMeta, L, Idx>(
        mut self,
        _table: R,
        on: JoinOn<L, R>,
    ) -> SelectBuilder<P, InnerJoined<Scope, R>>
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
            from_table: self.from_table,
            joins: self.joins,
            filter: self.filter,
            order_by: self.order_by,
            limit: self.limit,
            offset: self.offset,
            _scope: PhantomData,
        }
    }

    pub fn left_join<R: TableMeta, L, Idx>(
        mut self,
        _table: R,
        on: JoinOn<L, R>,
    ) -> SelectBuilder<P, LeftJoined<Scope, R>>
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
            from_table: self.from_table,
            joins: self.joins,
            filter: self.filter,
            order_by: self.order_by,
            limit: self.limit,
            offset: self.offset,
            _scope: PhantomData,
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
        let base_table = D::quote_ident(self.from_table);
        let proj_sql = self
            .projection
            .render_projection::<D>(self.from_table, has_joins);

        let mut sql = format!("SELECT {proj_sql} FROM {base_table}");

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

    pub async fn fetch_all<SelIdx>(&self, db: &SqliteDb) -> Result<Vec<P::Output>>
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

    pub async fn fetch_optional<SelIdx>(&self, db: &SqliteDb) -> Result<Option<P::Output>>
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

    pub async fn fetch_one<SelIdx>(&self, db: &SqliteDb) -> Result<P::Output>
    where
        P: Selectable<Scope, SelIdx>,
    {
        self.fetch_optional(db).await?.ok_or(Error::RowNotFound)
    }
}
