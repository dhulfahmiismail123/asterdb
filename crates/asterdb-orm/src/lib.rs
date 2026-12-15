#![forbid(unsafe_code)]

pub mod expr;
pub mod pg;
pub mod sqlite;

pub use asterdb_core::{
    BindContext, CompiledQuery, Dialect, Error, PostgresDialect, Result, SqlValue, SqliteDialect,
    TableDef,
};
pub use expr::{ColumnRef, ColumnValue, Expr, FilterNode, and, not, or};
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
}

pub trait TableMeta {
    fn table_name() -> &'static str;
    fn schema() -> TableDef;
}

pub trait SameColumnBase<Other> {}
impl<T> SameColumnBase<T> for T {}
impl<T> SameColumnBase<Option<T>> for T {}
impl<T> SameColumnBase<T> for Option<T> {}
