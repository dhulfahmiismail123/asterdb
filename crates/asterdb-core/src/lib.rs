#![forbid(unsafe_code)]

pub mod dialect;
pub mod error;
pub mod schema;
pub mod value;

pub use dialect::{BindContext, CompiledQuery, Dialect, PostgresDialect, SqliteDialect};
pub use error::{Error, Result};
pub use schema::{
    CheckConstraintDef, ColumnDef, EnumDef, ForeignKeyDef, IndexDef, SchemaSnapshot, TableDef,
};
pub use value::SqlValue;
