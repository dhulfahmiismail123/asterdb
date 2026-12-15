use crate::driver::sqlite::QueryExecutor;
use crate::expr::SetAssignment;
use crate::{Column, Insertable, TableMeta};
use asterdb_core::{BindContext, CompiledQuery, Dialect, Error, Result, SqlValue, SqliteDialect};
use std::marker::PhantomData;

pub trait ConflictTarget<T> {
    fn conflict_columns(&self) -> Vec<&'static str>;
}

impl<T, V> ConflictTarget<T> for Column<T, V> {
    fn conflict_columns(&self) -> Vec<&'static str> {
        vec![self.name]
    }
}

impl<T, V1, V2> ConflictTarget<T> for (Column<T, V1>, Column<T, V2>) {
    fn conflict_columns(&self) -> Vec<&'static str> {
        vec![self.0.name, self.1.name]
    }
}

pub trait SetAssignments<T> {
    fn into_assignments(self) -> Vec<SetAssignment<T>>;
}

impl<T> SetAssignments<T> for SetAssignment<T> {
    fn into_assignments(self) -> Vec<SetAssignment<T>> {
        vec![self]
    }
}

impl<T> SetAssignments<T> for Vec<SetAssignment<T>> {
    fn into_assignments(self) -> Vec<SetAssignment<T>> {
        self
    }
}

#[macro_export]
macro_rules! set {
    ($($col:expr => $val:expr),+ $(,)?) => {
        vec![
            $(
                $crate::expr::SetAssignment::new($col, $val)
            ),+
        ]
    };
}

#[derive(Debug)]
pub enum ConflictClause<T> {
    DoNothing {
        target: Vec<&'static str>,
    },
    DoUpdate {
        target: Vec<&'static str>,
        assignments: Vec<SetAssignment<T>>,
    },
}

impl<T> Clone for ConflictClause<T> {
    fn clone(&self) -> Self {
        match self {
            Self::DoNothing { target } => Self::DoNothing {
                target: target.clone(),
            },
            Self::DoUpdate {
                target,
                assignments,
            } => Self::DoUpdate {
                target: target.clone(),
                assignments: assignments.clone(),
            },
        }
    }
}

pub struct InsertBuilder<T: TableMeta> {
    pub(crate) rows: Vec<(Vec<&'static str>, Vec<SqlValue>)>,
    pub(crate) conflict: Option<ConflictClause<T>>,
    pub(crate) returning: bool,
    pub(crate) _marker: PhantomData<fn() -> T>,
}

impl<T: TableMeta> Default for InsertBuilder<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: TableMeta> InsertBuilder<T> {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            conflict: None,
            returning: false,
            _marker: PhantomData,
        }
    }

    pub fn values<V: Insertable<T>>(mut self, row: V) -> Self {
        self.rows.push(row.into_insert_parts());
        self
    }

    pub fn values_many<I, V>(mut self, rows: I) -> Self
    where
        I: IntoIterator<Item = V>,
        V: Insertable<T>,
    {
        for row in rows {
            self.rows.push(row.into_insert_parts());
        }
        self
    }

    pub fn on_conflict_do_nothing<C: ConflictTarget<T>>(mut self, target: C) -> Self {
        self.conflict = Some(ConflictClause::DoNothing {
            target: target.conflict_columns(),
        });
        self
    }

    pub fn on_conflict_do_update<C: ConflictTarget<T>, S: SetAssignments<T>>(
        mut self,
        target: C,
        assignments: S,
    ) -> Self {
        self.conflict = Some(ConflictClause::DoUpdate {
            target: target.conflict_columns(),
            assignments: assignments.into_assignments(),
        });
        self
    }

    pub fn returning(mut self) -> Self {
        self.returning = true;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn to_sql<D: Dialect>(&self) -> CompiledQuery {
        let mut ctx = BindContext::<D>::new();
        let table = D::quote_ident(T::table_name());

        let mut all_cols: Vec<&'static str> = Vec::new();
        for (row_cols, _) in &self.rows {
            for &col in row_cols {
                if !all_cols.contains(&col) {
                    all_cols.push(col);
                }
            }
        }

        let mut sql = if self.rows.is_empty() || all_cols.is_empty() {
            format!("INSERT INTO {table} DEFAULT VALUES")
        } else {
            let quoted_cols: Vec<String> = all_cols.iter().map(|c| D::quote_ident(c)).collect();
            let mut value_groups = Vec::with_capacity(self.rows.len());
            for (row_cols, row_vals) in &self.rows {
                let mut phs = Vec::with_capacity(all_cols.len());
                for &col in &all_cols {
                    let val = row_cols
                        .iter()
                        .position(|&c| c == col)
                        .and_then(|idx| row_vals.get(idx).cloned())
                        .unwrap_or(SqlValue::Null);
                    phs.push(ctx.bind(val));
                }
                value_groups.push(format!("({})", phs.join(", ")));
            }
            format!(
                "INSERT INTO {table} ({}) VALUES {}",
                quoted_cols.join(", "),
                value_groups.join(", ")
            )
        };

        if let Some(ref conflict) = self.conflict {
            match conflict {
                ConflictClause::DoNothing { target } => {
                    let t_cols: Vec<String> = target.iter().map(|c| D::quote_ident(c)).collect();
                    sql.push_str(&format!(" ON CONFLICT ({}) DO NOTHING", t_cols.join(", ")));
                }
                ConflictClause::DoUpdate {
                    target,
                    assignments,
                } => {
                    let t_cols: Vec<String> = target.iter().map(|c| D::quote_ident(c)).collect();
                    let set_parts: Vec<String> = assignments
                        .iter()
                        .map(|a| {
                            let ph = ctx.bind(a.value.clone());
                            format!("{} = {ph}", D::quote_ident(a.column))
                        })
                        .collect();
                    sql.push_str(&format!(
                        " ON CONFLICT ({}) DO UPDATE SET {}",
                        t_cols.join(", "),
                        set_parts.join(", ")
                    ));
                }
            }
        }

        if self.returning {
            let ret_cols: Vec<String> =
                T::all_columns().iter().map(|c| D::quote_ident(c)).collect();
            sql.push_str(&format!(" RETURNING {}", ret_cols.join(", ")));
        }

        CompiledQuery::new(sql, ctx.into_params())
    }

    pub async fn execute<E: QueryExecutor>(&self, db: &E) -> Result<u64> {
        if self.rows.is_empty() {
            return Ok(0);
        }
        let compiled = self.to_sql::<SqliteDialect>();
        db.execute_raw(compiled).await
    }

    pub async fn fetch_all<E: QueryExecutor>(&self, db: &E) -> Result<Vec<T::Model>> {
        if self.rows.is_empty() {
            return Ok(Vec::new());
        }
        let mut q = InsertBuilder::<T> {
            rows: self.rows.clone(),
            conflict: self.conflict.clone(),
            returning: true,
            _marker: PhantomData,
        };
        q.returning = true;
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
