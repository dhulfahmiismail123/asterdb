#![forbid(unsafe_code)]

pub mod builder;
pub mod driver;
pub mod expr;
pub mod pg;
pub mod prelude;
pub mod relational;
pub mod sqlite;

pub use asterdb_core::{
    BindContext, CompiledQuery, Dialect, Error, PostgresDialect, Result, SqlValue, SqliteDialect,
    TableDef,
};
pub use asterdb_macros::{relations, sql};
pub use builder::{
    AllColumns, CteDef, DeleteBuilder, InsertBuilder, NullableColumn, PreparedQuery, SelectBuilder,
    Selectable, UnboundSelect, UpdateBuilder, all,
};
pub use driver::{CteScope, QueryExecutor, SqliteDb, SqliteTx};
pub use expr::{
    AggregateExpr, AggregateFunc, ColumnRef, ColumnValue, Direction, Expr, FilterNode, IntoExpr,
    JoinOn, ScopedExpr, SetAssignment, SqlArg, SqlChunk, SqlFragment, TypedSqlFragment,
    TypedSubquery, and, avg, between, count, count_all, eq, exists, gt, gte, ilike, in_array,
    in_subquery, is_not_null, is_null, like, lt, lte, max, min, ne, not, not_in_array, on_eq, or,
    sum,
};
pub use relational::{
    Cardinality, ChildIncludeBuilder, ColumnSelection, HasRelations, ManyRel, OneRel, RelationDef,
    RelationalModel, RelationalQueryBuilder,
};
use sqlx::FromRow;
use sqlx::sqlite::SqliteRow;
use std::marker::PhantomData;

#[derive(Debug)]
pub struct Column<T, V> {
    pub table: &'static str,
    pub name: &'static str,
    _marker: PhantomData<fn() -> (T, V)>,
}

impl<T, V> Clone for Column<T, V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T, V> Copy for Column<T, V> {}

impl<T, V> PartialEq for Column<T, V> {
    fn eq(&self, other: &Self) -> bool {
        self.table == other.table && self.name == other.name
    }
}

impl<T, V> Eq for Column<T, V> {}

impl<T, V> Column<T, V> {
    pub const fn new(table: &'static str, name: &'static str) -> Self {
        Self {
            table,
            name,
            _marker: PhantomData,
        }
    }

    pub const fn col_ref(&self) -> ColumnRef {
        ColumnRef {
            table: self.table,
            name: self.name,
        }
    }
}

pub trait TableMeta {
    type Model: for<'r> FromRow<'r, SqliteRow> + Send + Unpin;

    fn table_name() -> &'static str;
    fn schema() -> TableDef;
    fn all_columns() -> &'static [&'static str];
}

pub trait Insertable<T> {
    fn into_insert_parts(self) -> (Vec<&'static str>, Vec<SqlValue>);
}

pub trait SameColumnBase<Other> {}
impl<T> SameColumnBase<T> for T {}
impl<T> SameColumnBase<Option<T>> for T {}
impl<T> SameColumnBase<T> for Option<T> {}
