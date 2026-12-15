use crate::TableMeta;
use crate::builder::{DeleteBuilder, InsertBuilder, UnboundSelect, UpdateBuilder};
use asterdb_core::{CompiledQuery, Error, Result, SqlValue};
use sqlx::sqlite::{SqliteArguments, SqliteRow};
use sqlx::{FromRow, Sqlite, SqlitePool};

#[derive(Debug, Clone)]
pub struct SqliteDb {
    pool: SqlitePool,
}

impl SqliteDb {
    pub async fn connect(url: &str) -> Result<Self> {
        let pool = SqlitePool::connect(url)
            .await
            .map_err(|e| Error::Database(e.to_string()))?;
        Ok(Self { pool })
    }

    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn execute_ddl(&self, ddl: &[String]) -> Result<()> {
        for stmt in ddl {
            sqlx::query(sqlx::AssertSqlSafe(stmt.as_str()))
                .execute(&self.pool)
                .await
                .map_err(map_sqlite_error)?;
        }
        Ok(())
    }

    pub fn select<P>(&self, projection: P) -> UnboundSelect<P> {
        UnboundSelect::new(projection)
    }

    pub fn insert<T: TableMeta>(&self, _table: T) -> InsertBuilder<T> {
        InsertBuilder::new()
    }

    pub fn update<T: TableMeta>(&self, _table: T) -> UpdateBuilder<T> {
        UpdateBuilder::new()
    }

    pub fn delete<T: TableMeta>(&self, _table: T) -> DeleteBuilder<T> {
        DeleteBuilder::new()
    }

    pub(crate) async fn execute_raw(&self, compiled: CompiledQuery) -> Result<u64> {
        let q = bind_sqlite_params(
            sqlx::query(sqlx::AssertSqlSafe(compiled.sql)),
            compiled.params,
        );
        let res = q.execute(&self.pool).await.map_err(map_sqlite_error)?;
        Ok(res.rows_affected())
    }

    pub(crate) async fn fetch_raw_rows(&self, compiled: CompiledQuery) -> Result<Vec<SqliteRow>> {
        let q = bind_sqlite_params(
            sqlx::query(sqlx::AssertSqlSafe(compiled.sql)),
            compiled.params,
        );
        q.fetch_all(&self.pool).await.map_err(map_sqlite_error)
    }

    pub(crate) async fn fetch_models<T: TableMeta>(
        &self,
        compiled: CompiledQuery,
    ) -> Result<Vec<T::Model>> {
        let rows = self.fetch_raw_rows(compiled).await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            out.push(T::Model::from_row(row).map_err(map_sqlite_error)?);
        }
        Ok(out)
    }
}

pub fn map_sqlite_error(err: sqlx::Error) -> Error {
    match err {
        sqlx::Error::RowNotFound => Error::RowNotFound,
        sqlx::Error::Database(db_err) => {
            Error::from_sqlite_code(db_err.code().as_deref(), db_err.message())
        }
        other => Error::Database(other.to_string()),
    }
}

fn bind_sqlite_params<'q>(
    mut q: sqlx::query::Query<'q, Sqlite, SqliteArguments>,
    params: Vec<SqlValue>,
) -> sqlx::query::Query<'q, Sqlite, SqliteArguments> {
    for val in params {
        q = match val {
            SqlValue::Null => q.bind(Option::<String>::None),
            SqlValue::Bool(b) => q.bind(b),
            SqlValue::Int32(i) => q.bind(i),
            SqlValue::Int64(i) => q.bind(i),
            SqlValue::Float64(f) => q.bind(f),
            SqlValue::Text(s) => q.bind(s),
            SqlValue::Bytes(b) => q.bind(b),
            SqlValue::Json(j) => q.bind(j.to_string()),
            SqlValue::Timestamp(ts) => q.bind(ts.to_string()),
            SqlValue::TimestampUtc(ts) => q.bind(ts.to_rfc3339()),
            SqlValue::Uuid(u) => q.bind(u.to_string()),
        };
    }
    q
}
