use crate::builder::select::{FromOnly, TablesInScope};
use crate::driver::sqlite::QueryExecutor;
use crate::expr::{ColumnValue, FilterNode, IntoExpr};
use crate::{Column, TableMeta};
use asterdb_core::{BindContext, CompiledQuery, Dialect, Error, Result, SqlValue, SqliteDialect};
use std::marker::PhantomData;

pub struct UpdateBuilder<T: TableMeta> {
    pub(crate) assignments: Vec<(&'static str, SqlValue)>,
    pub(crate) filter: Option<FilterNode>,
    pub(crate) returning: bool,
    pub(crate) _marker: PhantomData<fn() -> T>,
}

impl<T: TableMeta> Default for UpdateBuilder<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: TableMeta> UpdateBuilder<T> {
    pub fn new() -> Self {
        Self {
            assignments: Vec::new(),
            filter: None,
            returning: false,
            _marker: PhantomData,
        }
    }

    pub fn set<V, A: ColumnValue<V>>(mut self, col: Column<T, V>, val: A) -> Self {
        self.assignments.push((col.name, val.into_sql_value()));
        self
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

        let set_parts: Vec<String> = self
            .assignments
            .iter()
            .map(|(col, val)| {
                let ph = ctx.bind(val.clone());
                format!("{} = {ph}", D::quote_ident(col))
            })
            .collect();

        let mut sql = format!("UPDATE {table} SET {}", set_parts.join(", "));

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
        if self.assignments.is_empty() {
            return Err(Error::InvalidParameter(
                "UPDATE requires at least one `.set(...)` clause".to_string(),
            ));
        }
        let compiled = self.to_sql::<SqliteDialect>();
        db.execute_raw(compiled).await
    }

    pub async fn fetch_all<E: QueryExecutor>(&self, db: &E) -> Result<Vec<T::Model>> {
        if self.assignments.is_empty() {
            return Err(Error::InvalidParameter(
                "UPDATE requires at least one `.set(...)` clause".to_string(),
            ));
        }
        let q = UpdateBuilder::<T> {
            assignments: self.assignments.clone(),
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
