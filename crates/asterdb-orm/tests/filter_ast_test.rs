#![allow(dead_code)]

use asterdb_orm::prelude::*;
use asterdb_orm::sqlite::table;

#[table("users")]
pub struct Users {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null)]
    pub name: String,
    #[column(not_null)]
    pub age: i32,
    pub bio: Option<String>,
    pub active: bool,
}

#[test]
fn test_comparison_and_logical_operators() {
    let filter = and(
        eq(users.active, true),
        and(
            or(gte(users.age, 18), like(users.name, "Admin%")),
            not(is_null(users.bio)),
        ),
    );

    let mut sqlite_ctx = BindContext::<SqliteDialect>::new();
    let sqlite_sql = filter.node.to_sql(&mut sqlite_ctx, false);
    assert_eq!(
        sqlite_sql,
        "(\"active\" = ?1 AND ((\"age\" >= ?2 OR \"name\" LIKE ?3) AND NOT (\"bio\" IS NULL)))"
    );
    assert_eq!(
        sqlite_ctx.into_params(),
        vec![
            SqlValue::Bool(true),
            SqlValue::Int32(18),
            SqlValue::Text("Admin%".to_string()),
        ]
    );

    let mut pg_ctx = BindContext::<PostgresDialect>::new();
    let pg_sql = filter.node.to_sql(&mut pg_ctx, true);
    assert_eq!(
        pg_sql,
        "(\"users\".\"active\" = $1 AND ((\"users\".\"age\" >= $2 OR \"users\".\"name\" LIKE $3) AND NOT (\"users\".\"bio\" IS NULL)))"
    );
}

#[test]
fn test_in_array_between_ilike_and_edge_cases() {
    let expr = and(
        and(
            and(
                in_array(users.id, [10_i64, 20, 30]),
                between(users.age, 20, 40),
            ),
            and(ilike(users.name, "%alice%"), is_not_null(users.bio)),
        ),
        and(
            and(ne(users.age, 99), lt(users.age, 100)),
            and(lte(users.age, 50), gt(users.age, 10)),
        ),
    );

    let mut pg_ctx = BindContext::<PostgresDialect>::new();
    let pg_sql = expr.node.to_sql(&mut pg_ctx, false);
    assert!(pg_sql.contains("\"id\" IN ($1, $2, $3)"));
    assert!(pg_sql.contains("\"age\" BETWEEN $4 AND $5"));
    assert!(pg_sql.contains("\"name\" ILIKE $6"));
    assert!(pg_sql.contains("\"bio\" IS NOT NULL"));
    assert_eq!(pg_ctx.len(), 10);

    let mut sqlite_ctx = BindContext::<SqliteDialect>::new();
    let sqlite_ilike = ilike(users.name, "%alice%").to_sql(&mut sqlite_ctx, false);
    assert_eq!(sqlite_ilike, "LOWER(\"name\") LIKE LOWER(?1)");

    let mut empty_ctx = BindContext::<SqliteDialect>::new();
    let empty_in = in_array(users.id, Vec::<i64>::new()).to_sql(&mut empty_ctx, false);
    assert_eq!(empty_in, "1 = 0");
    assert!(empty_ctx.is_empty());

    let empty_not_in = not_in_array(users.id, Vec::<i64>::new()).to_sql(&mut empty_ctx, false);
    assert_eq!(empty_not_in, "1 = 1");
}
