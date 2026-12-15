#![allow(dead_code)]

use asterdb_orm::sqlite::table;
use asterdb_orm::{BindContext, PostgresDialect, SqlValue, SqliteDialect, and, not, or};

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
    let filter = and([
        users.active.eq(true),
        or([users.age.gte(18), users.name.like("Admin%")]),
        not(users.bio.is_null()),
    ]);

    let mut sqlite_ctx = BindContext::<SqliteDialect>::new();
    let sqlite_sql = filter.to_sql(&mut sqlite_ctx, false);
    assert_eq!(
        sqlite_sql,
        "\"active\" = ?1 AND (\"age\" >= ?2 OR \"name\" LIKE ?3) AND NOT (\"bio\" IS NULL)"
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
    let pg_sql = filter.to_sql(&mut pg_ctx, true);
    assert_eq!(
        pg_sql,
        "\"users\".\"active\" = $1 AND (\"users\".\"age\" >= $2 OR \"users\".\"name\" LIKE $3) AND NOT (\"users\".\"bio\" IS NULL)"
    );
}

#[test]
fn test_in_array_between_ilike_and_edge_cases() {
    let expr = and([
        users.id.in_array([10_i64, 20, 30]),
        users.age.between(20_i32, 40),
        users.name.ilike("%alice%"),
        users.bio.is_not_null(),
        users.age.ne(99_i32),
        users.age.lt(100_i32),
        users.age.lte(50_i32),
        users.age.gt(10_i32),
    ]);

    let mut pg_ctx = BindContext::<PostgresDialect>::new();
    let pg_sql = expr.to_sql(&mut pg_ctx, false);
    assert!(pg_sql.contains("\"id\" IN ($1, $2, $3)"));
    assert!(pg_sql.contains("\"age\" BETWEEN $4 AND $5"));
    assert!(pg_sql.contains("\"name\" ILIKE $6"));
    assert!(pg_sql.contains("\"bio\" IS NOT NULL"));
    assert_eq!(pg_ctx.len(), 10);

    let mut sqlite_ctx = BindContext::<SqliteDialect>::new();
    let sqlite_ilike = users.name.ilike("%alice%").to_sql(&mut sqlite_ctx, false);
    assert_eq!(sqlite_ilike, "LOWER(\"name\") LIKE LOWER(?1)");

    let mut empty_ctx = BindContext::<SqliteDialect>::new();
    let empty_in = users
        .id
        .in_array(Vec::<i64>::new())
        .to_sql(&mut empty_ctx, false);
    assert_eq!(empty_in, "1 = 0");
    assert!(empty_ctx.is_empty());

    let empty_not_in = users
        .id
        .not_in_array(Vec::<i64>::new())
        .to_sql(&mut empty_ctx, false);
    assert_eq!(empty_not_in, "1 = 1");

    let empty_and = and::<UsersTable>([]).to_sql(&mut empty_ctx, false);
    assert_eq!(empty_and, "1 = 1");

    let empty_or = or::<UsersTable>([]).to_sql(&mut empty_ctx, false);
    assert_eq!(empty_or, "1 = 0");
}
