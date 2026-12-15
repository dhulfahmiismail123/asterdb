use crate::dialect::{Dialect, PostgresDialect, SqliteDialect};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaSnapshot {
    pub version: String,
    pub dialect: String,
    pub tables: BTreeMap<String, TableDef>,
    pub enums: BTreeMap<String, EnumDef>,
}

impl SchemaSnapshot {
    pub fn new(dialect: impl Into<String>) -> Self {
        Self {
            version: "1".to_string(),
            dialect: dialect.into(),
            tables: BTreeMap::new(),
            enums: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumDef {
    pub name: String,
    pub schema: Option<String>,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableDef {
    pub name: String,
    pub schema: Option<String>,
    pub columns: BTreeMap<String, ColumnDef>,
    pub column_order: Vec<String>,
    pub indexes: BTreeMap<String, IndexDef>,
    pub foreign_keys: BTreeMap<String, ForeignKeyDef>,
    pub composite_pk: Vec<String>,
    pub check_constraints: BTreeMap<String, CheckConstraintDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnDef {
    pub name: String,
    pub col_type: String,
    pub primary_key: bool,
    pub auto_increment: bool,
    pub not_null: bool,
    pub unique: bool,
    pub default: Option<String>,
    pub generated_as: Option<String>,
    pub generated_stored: bool,
    pub renamed_from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexDef {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignKeyDef {
    pub name: String,
    pub column: String,
    pub ref_table: String,
    pub ref_column: String,
    pub on_delete: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckConstraintDef {
    pub name: String,
    pub expr: String,
}

impl TableDef {
    pub fn to_create_sql<D: Dialect>(&self) -> Vec<String> {
        let mut stmts = Vec::new();
        let is_pg = D::name() == PostgresDialect::name();
        let is_sqlite = D::name() == SqliteDialect::name();

        let qualified_table = match (&self.schema, is_pg) {
            (Some(s), true) => {
                stmts.push(format!(
                    "CREATE SCHEMA IF NOT EXISTS {};",
                    D::quote_ident(s)
                ));
                format!("{}.{}", D::quote_ident(s), D::quote_ident(&self.name))
            }
            _ => D::quote_ident(&self.name),
        };

        let ordered_cols: Vec<&ColumnDef> = if self.column_order.is_empty() {
            self.columns.values().collect()
        } else {
            self.column_order
                .iter()
                .filter_map(|c| self.columns.get(c))
                .collect()
        };

        let has_composite_pk = !self.composite_pk.is_empty();
        let mut lines = Vec::new();

        for col in ordered_cols {
            let mut parts = vec![D::quote_ident(&col.name)];

            if is_pg && col.auto_increment {
                let serial_ty = if col.col_type.eq_ignore_ascii_case("BIGINT") {
                    "BIGSERIAL"
                } else {
                    "SERIAL"
                };
                parts.push(serial_ty.to_string());
            } else {
                parts.push(col.col_type.clone());
            }

            if col.primary_key && !has_composite_pk {
                parts.push("PRIMARY KEY".to_string());
                if is_sqlite && col.auto_increment {
                    parts.push("AUTOINCREMENT".to_string());
                }
            }

            if let Some(gen_expr) = &col.generated_as {
                let storage = if col.generated_stored {
                    "STORED"
                } else {
                    "VIRTUAL"
                };
                parts.push(format!("GENERATED ALWAYS AS ({gen_expr}) {storage}"));
            } else {
                if col.not_null && !col.primary_key {
                    parts.push("NOT NULL".to_string());
                }
                if col.unique {
                    parts.push("UNIQUE".to_string());
                }
                if let Some(def) = &col.default {
                    parts.push(format!("DEFAULT {def}"));
                }
            }

            lines.push(format!("    {}", parts.join(" ")));
        }

        if has_composite_pk {
            let pk_cols: Vec<String> = self
                .composite_pk
                .iter()
                .map(|c| D::quote_ident(c))
                .collect();
            lines.push(format!("    PRIMARY KEY ({})", pk_cols.join(", ")));
        }

        for fk in self.foreign_keys.values() {
            let mut fk_clause = format!(
                "    CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
                D::quote_ident(&fk.name),
                D::quote_ident(&fk.column),
                D::quote_ident(&fk.ref_table),
                D::quote_ident(&fk.ref_column)
            );
            if let Some(action) = &fk.on_delete {
                fk_clause.push_str(&format!(" ON DELETE {}", action.to_uppercase()));
            }
            lines.push(fk_clause);
        }

        for chk in self.check_constraints.values() {
            lines.push(format!(
                "    CONSTRAINT {} CHECK ({})",
                D::quote_ident(&chk.name),
                chk.expr
            ));
        }

        stmts.push(format!(
            "CREATE TABLE {} (\n{}\n);",
            qualified_table,
            lines.join(",\n")
        ));

        for idx in self.indexes.values() {
            let unique_kw = if idx.unique { "UNIQUE " } else { "" };
            let idx_cols: Vec<String> = idx.columns.iter().map(|c| D::quote_ident(c)).collect();
            stmts.push(format!(
                "CREATE {}INDEX {} ON {} ({});",
                unique_kw,
                D::quote_ident(&idx.name),
                qualified_table,
                idx_cols.join(", ")
            ));
        }

        stmts
    }
}
