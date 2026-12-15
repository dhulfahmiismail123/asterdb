use crate::{Column, SameColumnBase};
use asterdb_core::{BindContext, CompiledQuery, Dialect, PostgresDialect, SqlValue};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggregateFunc {
    CountAll,
    Count,
    Sum,
    Avg,
    Min,
    Max,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AggregateExpr<T, Out> {
    pub func: AggregateFunc,
    pub col: Option<ColumnRef>,
    _marker: PhantomData<fn() -> (T, Out)>,
}

impl<T, Out> AggregateExpr<T, Out> {
    pub const fn new(func: AggregateFunc, col: Option<ColumnRef>) -> Self {
        Self {
            func,
            col,
            _marker: PhantomData,
        }
    }

    pub fn render<D: Dialect>(&self, qualified: bool) -> String {
        match (self.func, self.col) {
            (AggregateFunc::CountAll, _) => "COUNT(*)".to_string(),
            (AggregateFunc::Count, Some(c)) => format!("COUNT({})", c.render::<D>(qualified)),
            (AggregateFunc::Sum, Some(c)) => format!("SUM({})", c.render::<D>(qualified)),
            (AggregateFunc::Avg, Some(c)) => format!("AVG({})", c.render::<D>(qualified)),
            (AggregateFunc::Min, Some(c)) => format!("MIN({})", c.render::<D>(qualified)),
            (AggregateFunc::Max, Some(c)) => format!("MAX({})", c.render::<D>(qualified)),
            _ => "COUNT(*)".to_string(),
        }
    }
}

pub const fn count_all<T>() -> AggregateExpr<T, i64> {
    AggregateExpr::new(AggregateFunc::CountAll, None)
}

pub const fn count<T, V>(col: Column<T, V>) -> AggregateExpr<T, i64> {
    AggregateExpr::new(AggregateFunc::Count, Some(col.col_ref()))
}

pub const fn sum<T, V>(col: Column<T, V>) -> AggregateExpr<T, Option<V>> {
    AggregateExpr::new(AggregateFunc::Sum, Some(col.col_ref()))
}

pub const fn avg<T, V>(col: Column<T, V>) -> AggregateExpr<T, Option<f64>> {
    AggregateExpr::new(AggregateFunc::Avg, Some(col.col_ref()))
}

pub const fn min<T, V>(col: Column<T, V>) -> AggregateExpr<T, Option<V>> {
    AggregateExpr::new(AggregateFunc::Min, Some(col.col_ref()))
}

pub const fn max<T, V>(col: Column<T, V>) -> AggregateExpr<T, Option<V>> {
    AggregateExpr::new(AggregateFunc::Max, Some(col.col_ref()))
}

#[derive(Debug, Clone, PartialEq)]
pub enum SqlChunk {
    Raw(String),
    Column(ColumnRef),
    Param(SqlValue),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SqlFragment {
    pub chunks: Vec<SqlChunk>,
}

impl SqlFragment {
    pub fn new() -> Self {
        Self { chunks: Vec::new() }
    }

    pub fn push_literal(&mut self, lit: &str) {
        self.chunks.push(SqlChunk::Raw(lit.to_string()));
    }

    pub fn push_column(&mut self, col: ColumnRef) {
        self.chunks.push(SqlChunk::Column(col));
    }

    pub fn push_param(&mut self, val: SqlValue) {
        self.chunks.push(SqlChunk::Param(val));
    }

    pub fn as_type<Out>(self) -> TypedSqlFragment<Out> {
        TypedSqlFragment {
            fragment: self,
            _marker: PhantomData,
        }
    }

    pub fn render<D: Dialect>(&self, ctx: &mut BindContext<D>, qualified: bool) -> String {
        let mut out = String::new();
        for chunk in &self.chunks {
            match chunk {
                SqlChunk::Raw(s) => out.push_str(s),
                SqlChunk::Column(col) => out.push_str(&col.render::<D>(qualified)),
                SqlChunk::Param(val) => out.push_str(&ctx.bind(val.clone())),
            }
        }
        out
    }

    pub fn to_sql<D: Dialect>(&self) -> CompiledQuery {
        let mut ctx = BindContext::<D>::new();
        let sql = self.render(&mut ctx, false);
        CompiledQuery::new(sql, ctx.into_params())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedSqlFragment<Out> {
    pub fragment: SqlFragment,
    _marker: PhantomData<fn() -> Out>,
}

pub trait SqlArg {
    fn append_to_fragment(self, frag: &mut SqlFragment);
}

impl<T, V> SqlArg for Column<T, V> {
    fn append_to_fragment(self, frag: &mut SqlFragment) {
        frag.push_column(self.col_ref());
    }
}

impl<T, V> SqlArg for &Column<T, V> {
    fn append_to_fragment(self, frag: &mut SqlFragment) {
        frag.push_column(self.col_ref());
    }
}

impl<V: Into<SqlValue>> SqlArg for V {
    fn append_to_fragment(self, frag: &mut SqlFragment) {
        frag.push_param(self.into());
    }
}

pub struct GlobalScope;

impl IntoExpr for SqlFragment {
    type Tables = GlobalScope;
    fn into_filter_node(self) -> FilterNode {
        FilterNode::RawFragment(self)
    }
}

impl<Out> IntoExpr for TypedSqlFragment<Out> {
    type Tables = GlobalScope;
    fn into_filter_node(self) -> FilterNode {
        FilterNode::RawFragment(self.fragment)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Asc,
    Desc,
}

#[derive(Debug, PartialEq)]
pub struct SetAssignment<T> {
    pub column: &'static str,
    pub value: SqlValue,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Clone for SetAssignment<T> {
    fn clone(&self) -> Self {
        Self {
            column: self.column,
            value: self.value.clone(),
            _marker: PhantomData,
        }
    }
}

impl<T> SetAssignment<T> {
    pub fn new<V, A: ColumnValue<V>>(col: Column<T, V>, val: A) -> Self {
        Self {
            column: col.name,
            value: val.into_sql_value(),
            _marker: PhantomData,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoinOn<Left, Right> {
    pub left: ColumnRef,
    pub right: ColumnRef,
    _marker: PhantomData<fn() -> (Left, Right)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubqueryAst {
    pub sql_template: String,
    pub params: Vec<SqlValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FilterNode {
    RawBool(bool),
    RawFragment(SqlFragment),
    Eq(ColumnRef, SqlValue),
    Ne(ColumnRef, SqlValue),
    Gt(ColumnRef, SqlValue),
    Gte(ColumnRef, SqlValue),
    Lt(ColumnRef, SqlValue),
    Lte(ColumnRef, SqlValue),
    AggEq(AggregateFunc, Option<ColumnRef>, SqlValue),
    AggNe(AggregateFunc, Option<ColumnRef>, SqlValue),
    AggGt(AggregateFunc, Option<ColumnRef>, SqlValue),
    AggGte(AggregateFunc, Option<ColumnRef>, SqlValue),
    AggLt(AggregateFunc, Option<ColumnRef>, SqlValue),
    AggLte(AggregateFunc, Option<ColumnRef>, SqlValue),
    EqCol(ColumnRef, ColumnRef),
    Like(ColumnRef, String),
    Ilike(ColumnRef, String),
    InArray(ColumnRef, Vec<SqlValue>),
    NotInArray(ColumnRef, Vec<SqlValue>),
    InSubquery(ColumnRef, Box<SubqueryAst>),
    Exists(Box<SubqueryAst>),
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
            Self::RawFragment(frag) => frag.render(ctx, qualified),
            Self::Eq(col, val) => {
                let ph = ctx.bind(val.clone());
                format!("{} = {ph}", col.render::<D>(qualified))
            }
            Self::Ne(col, val) => {
                let ph = ctx.bind(val.clone());
                format!("{} != {ph}", col.render::<D>(qualified))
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
            Self::AggEq(func, col, val) => {
                let agg = AggregateExpr::<(), ()>::new(*func, *col).render::<D>(qualified);
                let ph = ctx.bind(val.clone());
                format!("{agg} = {ph}")
            }
            Self::AggNe(func, col, val) => {
                let agg = AggregateExpr::<(), ()>::new(*func, *col).render::<D>(qualified);
                let ph = ctx.bind(val.clone());
                format!("{agg} != {ph}")
            }
            Self::AggGt(func, col, val) => {
                let agg = AggregateExpr::<(), ()>::new(*func, *col).render::<D>(qualified);
                let ph = ctx.bind(val.clone());
                format!("{agg} > {ph}")
            }
            Self::AggGte(func, col, val) => {
                let agg = AggregateExpr::<(), ()>::new(*func, *col).render::<D>(qualified);
                let ph = ctx.bind(val.clone());
                format!("{agg} >= {ph}")
            }
            Self::AggLt(func, col, val) => {
                let agg = AggregateExpr::<(), ()>::new(*func, *col).render::<D>(qualified);
                let ph = ctx.bind(val.clone());
                format!("{agg} < {ph}")
            }
            Self::AggLte(func, col, val) => {
                let agg = AggregateExpr::<(), ()>::new(*func, *col).render::<D>(qualified);
                let ph = ctx.bind(val.clone());
                format!("{agg} <= {ph}")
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
            Self::InSubquery(col, sub) => {
                let sub_sql = render_reindexed_subquery::<D>(sub, ctx);
                format!("{} IN ({sub_sql})", col.render::<D>(qualified))
            }
            Self::Exists(sub) => {
                let sub_sql = render_reindexed_subquery::<D>(sub, ctx);
                format!("EXISTS ({sub_sql})")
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
                format!("({})", parts.join(" AND "))
            }
            Self::Or(items) => {
                if items.is_empty() {
                    return "1 = 0".to_string();
                }
                let parts: Vec<String> = items
                    .iter()
                    .map(|node| node.to_sql(ctx, qualified))
                    .collect();
                format!("({})", parts.join(" OR "))
            }
            Self::Not(inner) => format!("NOT ({})", inner.to_sql(ctx, qualified)),
        }
    }
}

pub(crate) fn render_reindexed_subquery<D: Dialect>(
    sub: &SubqueryAst,
    ctx: &mut BindContext<D>,
) -> String {
    let mut rendered = sub.sql_template.clone();
    for (idx, val) in sub.params.iter().cloned().enumerate() {
        let token = format!("__ASTERDB_PARAM_{idx}__");
        let ph = ctx.bind(val);
        rendered = rendered.replace(&token, &ph);
    }
    rendered
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr<T> {
    pub node: FilterNode,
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

    pub fn to_sql<D: Dialect>(&self, ctx: &mut BindContext<D>, qualified: bool) -> String {
        self.node.to_sql(ctx, qualified)
    }
}

pub trait IntoExpr {
    type Tables;
    fn into_filter_node(self) -> FilterNode;
}

pub struct SingleTable<T>(PhantomData<fn() -> T>);

impl<T> IntoExpr for Expr<T> {
    type Tables = SingleTable<T>;
    fn into_filter_node(self) -> FilterNode {
        self.node
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScopedExpr<Tables> {
    pub node: FilterNode,
    _tables: PhantomData<fn() -> Tables>,
}

impl<Tables> ScopedExpr<Tables> {
    pub fn to_sql<D: Dialect>(&self, ctx: &mut BindContext<D>, qualified: bool) -> String {
        self.node.to_sql(ctx, qualified)
    }
}

impl<Tables> IntoExpr for ScopedExpr<Tables> {
    type Tables = Tables;
    fn into_filter_node(self) -> FilterNode {
        self.node
    }
}

pub trait FilterOperand<T, V> {
    fn build_eq(self, val: SqlValue) -> FilterNode;
    fn build_ne(self, val: SqlValue) -> FilterNode;
    fn build_gt(self, val: SqlValue) -> FilterNode;
    fn build_gte(self, val: SqlValue) -> FilterNode;
    fn build_lt(self, val: SqlValue) -> FilterNode;
    fn build_lte(self, val: SqlValue) -> FilterNode;
}

impl<T, V> FilterOperand<T, V> for Column<T, V> {
    fn build_eq(self, val: SqlValue) -> FilterNode {
        FilterNode::Eq(self.col_ref(), val)
    }
    fn build_ne(self, val: SqlValue) -> FilterNode {
        FilterNode::Ne(self.col_ref(), val)
    }
    fn build_gt(self, val: SqlValue) -> FilterNode {
        FilterNode::Gt(self.col_ref(), val)
    }
    fn build_gte(self, val: SqlValue) -> FilterNode {
        FilterNode::Gte(self.col_ref(), val)
    }
    fn build_lt(self, val: SqlValue) -> FilterNode {
        FilterNode::Lt(self.col_ref(), val)
    }
    fn build_lte(self, val: SqlValue) -> FilterNode {
        FilterNode::Lte(self.col_ref(), val)
    }
}

impl<T, V> FilterOperand<T, V> for AggregateExpr<T, V> {
    fn build_eq(self, val: SqlValue) -> FilterNode {
        FilterNode::AggEq(self.func, self.col, val)
    }
    fn build_ne(self, val: SqlValue) -> FilterNode {
        FilterNode::AggNe(self.func, self.col, val)
    }
    fn build_gt(self, val: SqlValue) -> FilterNode {
        FilterNode::AggGt(self.func, self.col, val)
    }
    fn build_gte(self, val: SqlValue) -> FilterNode {
        FilterNode::AggGte(self.func, self.col, val)
    }
    fn build_lt(self, val: SqlValue) -> FilterNode {
        FilterNode::AggLt(self.func, self.col, val)
    }
    fn build_lte(self, val: SqlValue) -> FilterNode {
        FilterNode::AggLte(self.func, self.col, val)
    }
}

pub fn eq<T, V, O: FilterOperand<T, V>, A: ColumnValue<V>>(lhs: O, val: A) -> Expr<T> {
    Expr::from_node(lhs.build_eq(val.into_sql_value()))
}

pub fn ne<T, V, O: FilterOperand<T, V>, A: ColumnValue<V>>(lhs: O, val: A) -> Expr<T> {
    Expr::from_node(lhs.build_ne(val.into_sql_value()))
}

pub fn gt<T, V, O: FilterOperand<T, V>, A: ColumnValue<V>>(lhs: O, val: A) -> Expr<T> {
    Expr::from_node(lhs.build_gt(val.into_sql_value()))
}

pub fn gte<T, V, O: FilterOperand<T, V>, A: ColumnValue<V>>(lhs: O, val: A) -> Expr<T> {
    Expr::from_node(lhs.build_gte(val.into_sql_value()))
}

pub fn lt<T, V, O: FilterOperand<T, V>, A: ColumnValue<V>>(lhs: O, val: A) -> Expr<T> {
    Expr::from_node(lhs.build_lt(val.into_sql_value()))
}

pub fn lte<T, V, O: FilterOperand<T, V>, A: ColumnValue<V>>(lhs: O, val: A) -> Expr<T> {
    Expr::from_node(lhs.build_lte(val.into_sql_value()))
}

pub fn is_null<T, V>(col: Column<T, Option<V>>) -> Expr<T> {
    Expr::from_node(FilterNode::IsNull(col.col_ref()))
}

pub fn is_not_null<T, V>(col: Column<T, Option<V>>) -> Expr<T> {
    Expr::from_node(FilterNode::IsNotNull(col.col_ref()))
}

pub fn in_array<T, V, I, A>(col: Column<T, V>, values: I) -> Expr<T>
where
    I: IntoIterator<Item = A>,
    A: ColumnValue<V>,
{
    let vals = values
        .into_iter()
        .map(ColumnValue::into_sql_value)
        .collect();
    Expr::from_node(FilterNode::InArray(col.col_ref(), vals))
}

pub fn not_in_array<T, V, I, A>(col: Column<T, V>, values: I) -> Expr<T>
where
    I: IntoIterator<Item = A>,
    A: ColumnValue<V>,
{
    let vals = values
        .into_iter()
        .map(ColumnValue::into_sql_value)
        .collect();
    Expr::from_node(FilterNode::NotInArray(col.col_ref(), vals))
}

pub trait TypedSubquery<Out, Idx = ()> {
    fn into_subquery_ast(self) -> SubqueryAst;
}

pub fn in_subquery<T, V, Idx, Q>(col: Column<T, V>, subq: Q) -> Expr<T>
where
    Q: TypedSubquery<(V,), Idx>,
{
    Expr::from_node(FilterNode::InSubquery(
        col.col_ref(),
        Box::new(subq.into_subquery_ast()),
    ))
}

pub fn exists<Out, Idx, Q>(subq: Q) -> ScopedExpr<GlobalScope>
where
    Q: TypedSubquery<Out, Idx>,
{
    ScopedExpr {
        node: FilterNode::Exists(Box::new(subq.into_subquery_ast())),
        _tables: PhantomData,
    }
}

pub fn between<T, V, A: ColumnValue<V>, B: ColumnValue<V>>(
    col: Column<T, V>,
    low: A,
    high: B,
) -> Expr<T> {
    Expr::from_node(FilterNode::Between(
        col.col_ref(),
        low.into_sql_value(),
        high.into_sql_value(),
    ))
}

pub fn like<T>(col: Column<T, String>, pattern: impl Into<String>) -> Expr<T> {
    Expr::from_node(FilterNode::Like(col.col_ref(), pattern.into()))
}

pub fn ilike<T>(col: Column<T, String>, pattern: impl Into<String>) -> Expr<T> {
    Expr::from_node(FilterNode::Ilike(col.col_ref(), pattern.into()))
}

pub fn and<A: IntoExpr, B: IntoExpr>(left: A, right: B) -> ScopedExpr<(A::Tables, B::Tables)> {
    ScopedExpr {
        node: FilterNode::And(vec![left.into_filter_node(), right.into_filter_node()]),
        _tables: PhantomData,
    }
}

pub fn or<A: IntoExpr, B: IntoExpr>(left: A, right: B) -> ScopedExpr<(A::Tables, B::Tables)> {
    ScopedExpr {
        node: FilterNode::Or(vec![left.into_filter_node(), right.into_filter_node()]),
        _tables: PhantomData,
    }
}

pub fn not<A: IntoExpr>(expr: A) -> ScopedExpr<A::Tables> {
    ScopedExpr {
        node: FilterNode::Not(Box::new(expr.into_filter_node())),
        _tables: PhantomData,
    }
}

pub fn on_eq<T1, T2, V1, V2>(c1: Column<T1, V1>, c2: Column<T2, V2>) -> JoinOn<T1, T2>
where
    V1: SameColumnBase<V2>,
{
    JoinOn {
        left: c1.col_ref(),
        right: c2.col_ref(),
        _marker: PhantomData,
    }
}

impl<T, V> Column<T, V> {
    pub fn eq<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        eq(*self, val)
    }

    pub fn ne<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        ne(*self, val)
    }

    pub fn gt<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        gt(*self, val)
    }

    pub fn gte<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        gte(*self, val)
    }

    pub fn lt<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        lt(*self, val)
    }

    pub fn lte<A: ColumnValue<V>>(&self, val: A) -> Expr<T> {
        lte(*self, val)
    }

    pub fn in_array<I, A>(&self, values: I) -> Expr<T>
    where
        I: IntoIterator<Item = A>,
        A: ColumnValue<V>,
    {
        in_array(*self, values)
    }

    pub fn not_in_array<I, A>(&self, values: I) -> Expr<T>
    where
        I: IntoIterator<Item = A>,
        A: ColumnValue<V>,
    {
        not_in_array(*self, values)
    }

    pub fn between<A: ColumnValue<V>, B: ColumnValue<V>>(&self, low: A, high: B) -> Expr<T> {
        between(*self, low, high)
    }
}

impl<T, V> Column<T, Option<V>> {
    pub fn is_null(&self) -> Expr<T> {
        is_null(*self)
    }

    pub fn is_not_null(&self) -> Expr<T> {
        is_not_null(*self)
    }
}

impl<T> Column<T, String> {
    pub fn like(&self, pattern: impl Into<String>) -> Expr<T> {
        like(*self, pattern)
    }

    pub fn ilike(&self, pattern: impl Into<String>) -> Expr<T> {
        ilike(*self, pattern)
    }
}
