use crate::{Column, SameColumnBase};
use asterdb_core::{BindContext, Dialect, PostgresDialect, SqlValue};
use std::marker::PhantomData;

pub trait ColumnValue<ColType> {
    fn into_sql_value(self) -> SqlValue;
}

impl<T: Into<SqlValue>> ColumnValue<T> for T {
    fn into_sql_value(self) -> SqlValue {
        self.into()
    }
}

impl ColumnValue<String> for &str {
    fn into_sql_value(self) -> SqlValue {
        SqlValue::Text(self.to_string())
    }
}

impl<T: Into<SqlValue>> ColumnValue<Option<T>> for T {
    fn into_sql_value(self) -> SqlValue {
        self.into()
    }
}

impl ColumnValue<Option<String>> for &str {
    fn into_sql_value(self) -> SqlValue {
        SqlValue::Text(self.to_string())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColumnRef {
    pub table: &'static str,
    pub name: &'static str,
}

impl ColumnRef {
    pub fn render<D: Dialect>(&self, qualified: bool) -> String {
        if qualified {
            format!(
                "{}.{}",
                D::quote_ident(self.table),
                D::quote_ident(self.name)
            )
        } else {
            D::quote_ident(self.name)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FilterNode {
    RawBool(bool),
    Eq(ColumnRef, SqlValue),
    Ne(ColumnRef, SqlValue),
    Gt(ColumnRef, SqlValue),
    Gte(ColumnRef, SqlValue),
    Lt(ColumnRef, SqlValue),
    Lte(ColumnRef, SqlValue),
    EqCol(ColumnRef, ColumnRef),
    Like(ColumnRef, String),
    Ilike(ColumnRef, String),
    InArray(ColumnRef, Vec<SqlValue>),
    NotInArray(ColumnRef, Vec<SqlValue>),
    Between(ColumnRef, SqlValue, SqlValue),
    IsNull(ColumnRef),
    IsNotNull(ColumnRef),
    And(Vec<FilterNode>),
    Or(Vec<FilterNode>),
    Not(Box<FilterNode>),
}

impl FilterNode {
    pub fn to_sql<D: Dialect>(&self, ctx: &mut BindContext<D>, qualified: bool) -> String {
        match self {
            Self::RawBool(true) => "1 = 1".to_string(),
            Self::RawBool(false) => "1 = 0".to_string(),
            Self::Eq(col, val) => {
                let ph = ctx.bind(val.clone());
                format!("{} = {ph}", col.render::<D>(qualified))
            }
            Self::Ne(col, val) => {
                let ph = ctx.bind(val.clone());
                format!("{} <> {ph}", col.render::<D>(qualified))
            }
            Self::Gt(col, val) => {
                let ph = ctx.bind(val.clone());
                format!("{} > {ph}", col.render::<D>(qualified))
            }
            Self::Gte(col, val) => {
                let ph = ctx.bind(val.clone());
                format!("{} >= {ph}", col.render::<D>(qualified))
            }
            Self::Lt(col, val) => {
                let ph = ctx.bind(val.clone());
                format!("{} < {ph}", col.render::<D>(qualified))
            }
            Self::Lte(col, val) => {
                let ph = ctx.bind(val.clone());
                format!("{} <= {ph}", col.render::<D>(qualified))
            }
            Self::EqCol(left, right) => {
                format!(
                    "{} = {}",
                    left.render::<D>(qualified),
                    right.render::<D>(qualified)
                )
            }
            Self::Like(col, pattern) => {
                let ph = ctx.bind(pattern.clone());
                format!("{} LIKE {ph}", col.render::<D>(qualified))
            }
            Self::Ilike(col, pattern) => {
                let ph = ctx.bind(pattern.clone());
                let ident = col.render::<D>(qualified);
                if D::name() == PostgresDialect::name() {
                    format!("{ident} ILIKE {ph}")
                } else {
                    format!("LOWER({ident}) LIKE LOWER({ph})")
                }
            }
            Self::InArray(col, values) => {
                if values.is_empty() {
                    return "1 = 0".to_string();
                }
                let placeholders: Vec<String> =
                    values.iter().cloned().map(|v| ctx.bind(v)).collect();
                format!(
                    "{} IN ({})",
                    col.render::<D>(qualified),
                    placeholders.join(", ")
                )
            }
            Self::NotInArray(col, values) => {
                if values.is_empty() {
                    return "1 = 1".to_string();
                }
                let placeholders: Vec<String> =
                    values.iter().cloned().map(|v| ctx.bind(v)).collect();
                format!(
                    "{} NOT IN ({})",
                    col.render::<D>(qualified),
                    placeholders.join(", ")
                )
            }
            Self::Between(col, low, high) => {
                let ph_low = ctx.bind(low.clone());
                let ph_high = ctx.bind(high.clone());
                format!(
                    "{} BETWEEN {ph_low} AND {ph_high}",
                    col.render::<D>(qualified)
                )
            }
            Self::IsNull(col) => format!("{} IS NULL", col.render::<D>(qualified)),
            Self::IsNotNull(col) => format!("{} IS NOT NULL", col.render::<D>(qualified)),
            Self::And(items) => {
                if items.is_empty() {
                    return "1 = 1".to_string();
                }
                let parts: Vec<String> = items
                    .iter()
                    .map(|node| node.to_sql(ctx, qualified))
                    .collect();
                parts.join(" AND ")
            }
            Self::Or(items) => {
                if items.is_empty() {
                    return "1 = 0".to_string();
                }
                let parts: Vec<String> = items
                    .iter()
                    .map(|node| match node {
                        Self::And(_) => format!("({})", node.to_sql(ctx, qualified)),
                        _ => node.to_sql(ctx, qualified),
                    })
                    .collect();
                format!("({})", parts.join(" OR "))
            }
            Self::Not(inner) => format!("NOT ({})", inner.to_sql(ctx, qualified)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr<T> {
    pub(crate) node: FilterNode,
    _table: PhantomData<fn() -> T>,
}

impl<T> Expr<T> {
    pub fn from_node(node: FilterNode) -> Self {
        Self {
            node,
            _table: PhantomData,
        }
    }

    pub fn into_node(self) -> FilterNode {
        self.node
    }

    pub fn and(self, other: Expr<T>) -> Self {
        Self::from_node(FilterNode::And(vec![self.node, other.node]))
    }

    pub fn or(self, other: Expr<T>) -> Self {
        Self::from_node(FilterNode::Or(vec![self.node, other.node]))
    }

    pub fn to_sql<D: Dialect>(&self, ctx: &mut BindContext<D>, qualified: bool) -> String {
        self.node.to_sql(ctx, qualified)
    }
}

pub fn and<T>(exprs: impl IntoIterator<Item = Expr<T>>) -> Expr<T> {
    let nodes: Vec<FilterNode> = exprs.into_iter().map(Expr::into_node).collect();
    Expr::from_node(FilterNode::And(nodes))
}

pub fn or<T>(exprs: impl IntoIterator<Item = Expr<T>>) -> Expr<T> {
    let nodes: Vec<FilterNode> = exprs.into_iter().map(Expr::into_node).collect();
    Expr::from_node(FilterNode::Or(nodes))
}

pub fn not<T>(expr: Expr<T>) -> Expr<T> {
    Expr::from_node(FilterNode::Not(Box::new(expr.node)))
}

impl<T, V> Column<T, V> {
    fn col_ref(&self) -> ColumnRef {
        ColumnRef {
            table: self.table,
            name: self.name,
        }
    }

    pub fn eq<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        Expr::from_node(FilterNode::Eq(self.col_ref(), val.into_sql_value()))
    }

    pub fn ne<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        Expr::from_node(FilterNode::Ne(self.col_ref(), val.into_sql_value()))
    }

    pub fn gt<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        Expr::from_node(FilterNode::Gt(self.col_ref(), val.into_sql_value()))
    }

    pub fn gte<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        Expr::from_node(FilterNode::Gte(self.col_ref(), val.into_sql_value()))
    }

    pub fn lt<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        Expr::from_node(FilterNode::Lt(self.col_ref(), val.into_sql_value()))
    }

    pub fn lte<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        Expr::from_node(FilterNode::Lte(self.col_ref(), val.into_sql_value()))
    }

    pub fn eq_col<OtherT, OtherV>(&self, other: Column<OtherT, OtherV>) -> Expr<T>
    where
        V: SameColumnBase<OtherV>,
    {
        Expr::from_node(FilterNode::EqCol(self.col_ref(), other.col_ref()))
    }

    pub fn in_array<I, A>(&self, values: I) -> Expr<T>
    where
        I: IntoIterator<Item = A>,
        A: ColumnValue<V>,
    {
        let vals = values
            .into_iter()
            .map(ColumnValue::into_sql_value)
            .collect();
        Expr::from_node(FilterNode::InArray(self.col_ref(), vals))
    }

    pub fn not_in_array<I, A>(&self, values: I) -> Expr<T>
    where
        I: IntoIterator<Item = A>,
        A: ColumnValue<V>,
    {
        let vals = values
            .into_iter()
            .map(ColumnValue::into_sql_value)
            .collect();
        Expr::from_node(FilterNode::NotInArray(self.col_ref(), vals))
    }

    pub fn between<A: ColumnValue<V>, B: ColumnValue<V>>(&self, low: A, high: B) -> Expr<T> {
        Expr::from_node(FilterNode::Between(
            self.col_ref(),
            low.into_sql_value(),
            high.into_sql_value(),
        ))
    }

    pub fn is_null(&self) -> Expr<T> {
        Expr::from_node(FilterNode::IsNull(self.col_ref()))
    }

    pub fn is_not_null(&self) -> Expr<T> {
        Expr::from_node(FilterNode::IsNotNull(self.col_ref()))
    }
}

impl<T> Column<T, String> {
    pub fn like(&self, pattern: impl Into<String>) -> Expr<T> {
        Expr::from_node(FilterNode::Like(self.col_ref(), pattern.into()))
    }

    pub fn ilike(&self, pattern: impl Into<String>) -> Expr<T> {
        Expr::from_node(FilterNode::Ilike(self.col_ref(), pattern.into()))
    }
}

impl<T> Column<T, Option<String>> {
    pub fn like(&self, pattern: impl Into<String>) -> Expr<T> {
        Expr::from_node(FilterNode::Like(self.col_ref(), pattern.into()))
    }

    pub fn ilike(&self, pattern: impl Into<String>) -> Expr<T> {
        Expr::from_node(FilterNode::Ilike(self.col_ref(), pattern.into()))
    }
}
