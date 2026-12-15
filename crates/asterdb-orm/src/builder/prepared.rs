use crate::driver::sqlite::QueryExecutor;
use asterdb_core::{CompiledQuery, Error, Result};
use sqlx::sqlite::SqliteRow;
use std::sync::Arc;

type RowDecoder<Out> = Arc<dyn Fn(&SqliteRow) -> Result<Out> + Send + Sync>;

#[derive(Clone)]
pub struct PreparedQuery<Out> {
    pub query: CompiledQuery,
    decoder: RowDecoder<Out>,
}

impl<Out> PreparedQuery<Out> {
    pub fn new<F>(query: CompiledQuery, decoder: F) -> Self
    where
        F: Fn(&SqliteRow) -> Result<Out> + Send + Sync + 'static,
    {
        Self {
            query,
            decoder: Arc::new(decoder),
        }
    }

    pub async fn fetch_all<E: QueryExecutor>(&self, db: &E) -> Result<Vec<Out>> {
        let rows = db.fetch_raw_rows(self.query.clone()).await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            out.push((self.decoder)(row)?);
        }
        Ok(out)
    }

    pub async fn fetch_optional<E: QueryExecutor>(&self, db: &E) -> Result<Option<Out>> {
        let rows = db.fetch_raw_rows(self.query.clone()).await?;
        match rows.first() {
            Some(row) => Ok(Some((self.decoder)(row)?)),
            None => Ok(None),
        }
    }

    pub async fn fetch_one<E: QueryExecutor>(&self, db: &E) -> Result<Out> {
        self.fetch_optional(db).await?.ok_or(Error::RowNotFound)
    }
}
