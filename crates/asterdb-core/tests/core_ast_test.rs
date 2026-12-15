use asterdb_core::{
    BindContext, CompiledQuery, Dialect, Error, PostgresDialect, SqlValue, SqliteDialect,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::json;
use std::collections::BTreeMap;
use uuid::Uuid;

#[test]
fn test_placeholder_indexing_and_reset() {
    assert_eq!(SqliteDialect::placeholder(1), "?1");
    assert_eq!(PostgresDialect::placeholder(1), "$1");

    let mut sqlite_ctx = BindContext::<SqliteDialect>::new();
    let mut pg_ctx = BindContext::<PostgresDialect>::new();

    for i in 1..=50 {
        assert_eq!(sqlite_ctx.bind(i as i64), format!("?{i}"));
        assert_eq!(pg_ctx.bind(i as i64), format!("${i}"));
    }

    assert_eq!(sqlite_ctx.len(), 50);
    assert_eq!(pg_ctx.len(), 50);

    let reset_ctx = BindContext::<SqliteDialect>::new();
    assert!(reset_ctx.is_empty());
    let mut next_ctx = reset_ctx;
    assert_eq!(next_ctx.bind("reset"), "?1");
}

#[test]
fn test_sql_value_edge_cases_and_options() {
    assert_eq!(SqlValue::from(i64::MIN), SqlValue::Int64(i64::MIN));
    assert_eq!(SqlValue::from(i64::MAX), SqlValue::Int64(i64::MAX));
    assert_eq!(SqlValue::from(i32::MIN), SqlValue::Int32(i32::MIN));
    assert_eq!(SqlValue::from(true), SqlValue::Bool(true));

    assert_eq!(SqlValue::from(f64::NAN), SqlValue::Null);
    assert_eq!(SqlValue::from(f64::INFINITY), SqlValue::Null);
    assert!(SqlValue::try_from_f64(f64::NAN).is_err());
    assert!(SqlValue::try_from_f64(f64::NEG_INFINITY).is_err());
    assert_eq!(
        SqlValue::try_from_f64(3.25).unwrap(),
        SqlValue::Float64(3.25)
    );

    assert_eq!(SqlValue::from(Vec::<u8>::new()), SqlValue::Bytes(vec![]));

    let nested = json!({"user": {"roles": ["admin", "owner"], "active": true}});
    assert_eq!(SqlValue::from(nested.clone()), SqlValue::Json(nested));

    let naive = NaiveDate::from_ymd_opt(2026, 12, 15)
        .unwrap()
        .and_hms_opt(14, 0, 0)
        .unwrap();
    assert_eq!(SqlValue::from(naive), SqlValue::Timestamp(naive));

    let utc = DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc);
    assert_eq!(SqlValue::from(utc), SqlValue::TimestampUtc(utc));

    let id = Uuid::new_v4();
    assert_eq!(SqlValue::from(id), SqlValue::Uuid(id));

    let mut ctx = BindContext::<PostgresDialect>::new();
    let p1 = ctx.bind(Option::<String>::None);
    let p2 = ctx.bind(Some("active"));
    let p3 = ctx.bind(Option::<i64>::None);
    assert_eq!(p1, "$1");
    assert_eq!(p2, "$2");
    assert_eq!(p3, "$3");
    assert_eq!(
        ctx.into_params(),
        vec![
            SqlValue::Null,
            SqlValue::Text("active".into()),
            SqlValue::Null
        ]
    );
}

#[test]
fn test_driver_error_code_mapping() {
    let uq_sqlite = Error::from_sqlite_code(Some("2067"), "UNIQUE constraint failed: users.email");
    assert!(matches!(uq_sqlite, Error::UniqueViolation(ref c) if c == "users.email"));

    let fk_sqlite = Error::from_sqlite_code(Some("787"), "FOREIGN KEY constraint failed");
    assert!(matches!(fk_sqlite, Error::ForeignKeyViolation(_)));

    let chk_sqlite = Error::from_sqlite_code(Some("275"), "CHECK constraint failed: chk_age");
    assert!(matches!(chk_sqlite, Error::CheckViolation(ref c) if c == "chk_age"));

    let uq_pg = Error::from_postgres_code(
        Some("23505"),
        Some("uq_users_email"),
        "duplicate key value violates unique constraint",
    );
    assert!(matches!(uq_pg, Error::UniqueViolation(ref c) if c == "uq_users_email"));

    let fk_pg = Error::from_postgres_code(
        Some("23503"),
        Some("posts_author_id_fkey"),
        "violates foreign key constraint",
    );
    assert!(matches!(fk_pg, Error::ForeignKeyViolation(ref c) if c == "posts_author_id_fkey"));

    let chk_pg = Error::from_postgres_code(
        Some("23514"),
        Some("chk_users_age"),
        "new row violates check constraint",
    );
    assert!(matches!(chk_pg, Error::CheckViolation(ref c) if c == "chk_users_age"));

    let fallback = Error::from_sqlite_code(Some("9999"), "disk I/O error");
    assert!(matches!(fallback, Error::Database(ref m) if m == "disk I/O error"));
}

#[test]
fn test_deterministic_btreemap_serialization() {
    let mut map_asc = BTreeMap::new();
    map_asc.insert("alpha", CompiledQuery::new("SELECT 1", vec![]));
    map_asc.insert(
        "beta",
        CompiledQuery::new("SELECT ?1", vec![SqlValue::Int32(7)]),
    );
    map_asc.insert(
        "gamma",
        CompiledQuery::new("SELECT $1", vec![SqlValue::Bool(false)]),
    );

    let mut map_desc = BTreeMap::new();
    map_desc.insert(
        "gamma",
        CompiledQuery::new("SELECT $1", vec![SqlValue::Bool(false)]),
    );
    map_desc.insert(
        "beta",
        CompiledQuery::new("SELECT ?1", vec![SqlValue::Int32(7)]),
    );
    map_desc.insert("alpha", CompiledQuery::new("SELECT 1", vec![]));

    let json_asc = serde_json::to_string(&map_asc).unwrap();
    let json_desc = serde_json::to_string(&map_desc).unwrap();
    assert_eq!(json_asc, json_desc);
}
