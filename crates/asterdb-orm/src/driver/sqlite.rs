use crate::TableMeta;
use crate::builder::select::CteDef;
use crate::builder::{DeleteBuilder, InsertBuilder, UnboundSelect, UpdateBuilder};
use crate::expr::TypedSubquery;
use crate::relational::{HasRelations, RelationalQueryBuilder};
use asterdb_core::{CompiledQuery, Error, Result, SqlValue};
use sqlx::sqlite::{SqliteArguments, SqliteConnection, SqliteRow};
use sqlx::{Acquire, FromRow, Sqlite, SqlitePool};
use std::future::Future;
use std::sync::Arc;
use tokio::sync::Mutex;

pub trait QueryExecutor: Send + Sync {
    fn execute_raw(&self, compiled: CompiledQuery) -> impl Future<Output = Result<u64>> + Send;

    fn fetch_raw_rows(
        &self,
        compiled: CompiledQuery,
    ) -> impl Future<Output = Result<Vec<SqliteRow>>> + Send;

    fn fetch_models<T: TableMeta>(
        &self,
        compiled: CompiledQuery,
    ) -> impl Future<Output = Result<Vec<T::Model>>> + Send {
        async move {
            let rows = self.fetch_raw_rows(compiled).await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(T::Model::from_row(row).map_err(map_sqlite_error)?);
            }
            Ok(out)
        }
    }
}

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

    pub fn cte<Out, Idx, Q: TypedSubquery<Out, Idx>>(
        &self,
        name: impl Into<String>,
        subq: Q,
    ) -> CteDef {
        CteDef {
            name: name.into(),
            query: subq.into_subquery_ast(),
        }
    }

    pub fn with_cte(&self, cte: &CteDef) -> CteScope {
        CteScope {
            ctes: vec![cte.clone()],
        }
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

    pub fn query<T: HasRelations>(&self, _table: T) -> RelationalQueryBuilder<T> {
        RelationalQueryBuilder::new()
    }

    pub async fn transaction<F, Fut, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(SqliteTx) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let mut conn = self.pool.acquire().await.map_err(map_sqlite_error)?;
        sqlx::query("BEGIN")
            .execute(&mut *conn)
            .await
            .map_err(map_sqlite_error)?;

        let tx_conn = Arc::new(Mutex::new(conn));
        let tx = SqliteTx {
            conn: Arc::clone(&tx_conn),
        };

        match f(tx).await {
            Ok(val) => {
                let mut guard = tx_conn.lock().await;
                sqlx::query("COMMIT")
                    .execute(&mut **guard)
                    .await
                    .map_err(map_sqlite_error)?;
                Ok(val)
            }
            Err(err) => {
                let mut guard = tx_conn.lock().await;
                let _ = sqlx::query("ROLLBACK").execute(&mut **guard).await;
                Err(err)
            }
        }
    }
}

impl QueryExecutor for SqliteDb {
    async fn execute_raw(&self, compiled: CompiledQuery) -> Result<u64> {
        let q = bind_sqlite_params(
            sqlx::query(sqlx::AssertSqlSafe(compiled.sql)),
            compiled.params,
        );
        let res = q.execute(&self.pool).await.map_err(map_sqlite_error)?;
        Ok(res.rows_affected())
    }

    async fn fetch_raw_rows(&self, compiled: CompiledQuery) -> Result<Vec<SqliteRow>> {
        let q = bind_sqlite_params(
            sqlx::query(sqlx::AssertSqlSafe(compiled.sql)),
            compiled.params,
        );
        q.fetch_all(&self.pool).await.map_err(map_sqlite_error)
    }
}

#[derive(Clone)]
pub struct SqliteTx {
    conn: Arc<Mutex<sqlx::pool::PoolConnection<Sqlite>>>,
}

impl SqliteTx {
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

    pub fn query<T: HasRelations>(&self, _table: T) -> RelationalQueryBuilder<T> {
        RelationalQueryBuilder::new()
    }

    pub async fn with_raw_conn<F, Fut, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&mut SqliteConnection) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let mut guard = self.conn.lock().await;
        let conn = guard.acquire().await.map_err(map_sqlite_error)?;
        f(conn).await
    }
}

impl QueryExecutor for SqliteTx {
    async fn execute_raw(&self, compiled: CompiledQuery) -> Result<u64> {
        let mut guard = self.conn.lock().await;
        let q = bind_sqlite_params(
            sqlx::query(sqlx::AssertSqlSafe(compiled.sql)),
            compiled.params,
        );
        let res = q.execute(&mut **guard).await.map_err(map_sqlite_error)?;
        Ok(res.rows_affected())
    }

    async fn fetch_raw_rows(&self, compiled: CompiledQuery) -> Result<Vec<SqliteRow>> {
        let mut guard = self.conn.lock().await;
        let q = bind_sqlite_params(
            sqlx::query(sqlx::AssertSqlSafe(compiled.sql)),
            compiled.params,
        );
        q.fetch_all(&mut **guard).await.map_err(map_sqlite_error)
    }
}

#[derive(Debug, Clone)]
pub struct CteScope {
    ctes: Vec<CteDef>,
}

impl CteScope {
    pub fn with_cte(mut self, cte: &CteDef) -> Self {
        self.ctes.push(cte.clone());
        self
    }

    pub fn select<P>(&self, projection: P) -> UnboundSelect<P> {
        UnboundSelect::with_ctes(projection, self.ctes.clone())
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
