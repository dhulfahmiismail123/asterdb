use crate::TableMeta;
use crate::builder::select::{FromOnly, TablesInScope};
use crate::driver::sqlite::QueryExecutor;
use crate::expr::{FilterNode, IntoExpr};
use asterdb_core::{BindContext, CompiledQuery, Dialect, Error, Result, SqliteDialect};
use std::marker::PhantomData;

pub struct DeleteBuilder<T: TableMeta> {
    pub(crate) filter: Option<FilterNode>,
    pub(crate) returning: bool,
    _marker: PhantomData<fn() -> T>,
}

impl<T: TableMeta> Default for DeleteBuilder<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: TableMeta> DeleteBuilder<T> {
    pub fn new() -> Self {
        Self {
            filter: None,
            returning: false,
            _marker: PhantomData,
        }
    }

    pub fn where_clause<Idx, E: IntoExpr>(mut self, expr: E) -> Self
    where
        E::Tables: TablesInScope<FromOnly<T>, Idx>,
    {
        let node = expr.into_filter_node();
        self.filter = Some(match self.filter {
            Some(existing) => FilterNode::And(vec![existing, node]),
            None => node,
        });
        self
    }

    pub fn returning(mut self) -> Self {
        self.returning = true;
        self
    }

    pub fn to_sql<D: Dialect>(&self) -> CompiledQuery {
        let mut ctx = BindContext::<D>::new();
        let table = D::quote_ident(T::table_name());
        let mut sql = format!("DELETE FROM {table}");

        if let Some(ref filter) = self.filter {
            let where_sql = filter.to_sql(&mut ctx, false);
            sql.push_str(&format!(" WHERE {where_sql}"));
        }

        if self.returning {
            let ret_cols: Vec<String> =
                T::all_columns().iter().map(|c| D::quote_ident(c)).collect();
            sql.push_str(&format!(" RETURNING {}", ret_cols.join(", ")));
        }

        CompiledQuery::new(sql, ctx.into_params())
    }

    pub async fn execute<E: QueryExecutor>(&self, db: &E) -> Result<u64> {
        let compiled = self.to_sql::<SqliteDialect>();
        db.execute_raw(compiled).await
    }

    pub async fn fetch_all<E: QueryExecutor>(&self, db: &E) -> Result<Vec<T::Model>> {
        let q = DeleteBuilder::<T> {
            filter: self.filter.clone(),
            returning: true,
            _marker: PhantomData,
        };
        let compiled = q.to_sql::<SqliteDialect>();
        db.fetch_models::<T>(compiled).await
    }

    pub async fn fetch_one<E: QueryExecutor>(&self, db: &E) -> Result<T::Model> {
        let mut rows = self.fetch_all(db).await?;
        if rows.is_empty() {
            Err(Error::RowNotFound)
        } else {
            Ok(rows.remove(0))
        }
    }
}
