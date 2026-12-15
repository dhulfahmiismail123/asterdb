use crate::value::SqlValue;
use serde::{Deserialize, Serialize};
use std::marker::PhantomData;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledQuery {
    pub sql: String,
    pub params: Vec<SqlValue>,
}

impl CompiledQuery {
    pub fn new(sql: impl Into<String>, params: Vec<SqlValue>) -> Self {
        Self {
            sql: sql.into(),
            params,
        }
    }
}

pub trait Dialect {
    fn name() -> &'static str;
    fn placeholder(index: usize) -> String;
    fn quote_ident(ident: &str) -> String {
        format!("\"{}\"", ident.replace('"', "\"\""))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SqliteDialect;

impl Dialect for SqliteDialect {
    fn name() -> &'static str {
        "sqlite"
    }

    fn placeholder(index: usize) -> String {
        format!("?{index}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostgresDialect;

impl Dialect for PostgresDialect {
    fn name() -> &'static str {
        "postgres"
    }

    fn placeholder(index: usize) -> String {
        format!("${index}")
    }
}

#[derive(Debug, Clone)]
pub struct BindContext<D: Dialect> {
    params: Vec<SqlValue>,
    _dialect: PhantomData<D>,
}

impl<D: Dialect> Default for BindContext<D> {
    fn default() -> Self {
        Self::new()
    }
}

impl<D: Dialect> BindContext<D> {
    pub fn new() -> Self {
        Self {
            params: Vec::new(),
            _dialect: PhantomData,
        }
    }

    pub fn bind(&mut self, value: impl Into<SqlValue>) -> String {
        self.params.push(value.into());
        D::placeholder(self.params.len())
    }

    pub fn len(&self) -> usize {
        self.params.len()
    }

    pub fn is_empty(&self) -> bool {
        self.params.is_empty()
    }

    pub fn into_params(self) -> Vec<SqlValue> {
        self.params
    }
}
