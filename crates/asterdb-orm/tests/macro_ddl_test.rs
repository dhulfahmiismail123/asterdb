#![allow(dead_code)]
use asterdb_core::{Error, PostgresDialect, SqliteDialect};
use asterdb_orm::{Column, TableMeta};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::Value;
use sqlx::SqlitePool;
use uuid::Uuid;

mod sqlite_schema {
    use asterdb_orm::sqlite::table;

    #[table("users")]
    #[unique_index(name = "uq_users_email", columns = ["email"])]
    #[index(name = "idx_users_name_age", columns = ["name", "age"])]
    #[check(name = "chk_users_age", expr = "age >= 0")]
    pub struct Users {
        #[column(primary_key, auto_increment)]
        pub id: i64,
        #[column(not_null)]
        pub name: String,
        #[column(not_null)]
        pub email: String,
        #[column(default = 0)]
        pub age: i32,
        #[column(default = "O'Reilly")]
        pub nickname: Option<String>,
        #[column(default_sql = "CURRENT_TIMESTAMP")]
        pub created_at: String,
        pub bio: Option<String>,
        pub avatar: Option<Vec<u8>>,
        pub score: Option<f64>,
        pub active: bool,
    }

    #[table("posts")]
    pub struct Posts {
        #[column(primary_key, auto_increment)]
        pub id: i64,
        #[column(not_null, references = Users::id, on_delete = "cascade")]
        pub author_id: i64,
        #[column(not_null)]
        pub title: String,
    }

    #[table("user_tags")]
    #[composite_pk(user_id, tag)]
    pub struct UserTags {
        pub user_id: i64,
        pub tag: String,
    }
}

mod pg_schema {
    use super::*;
    use asterdb_orm::pg::table;

    #[table("accounts", schema = "auth")]
    #[unique_index(name = "uq_accounts_email", columns = ["email"])]
    #[check(name = "chk_accounts_age", expr = "age >= 18")]
    pub struct Accounts {
        #[column(primary_key, default_sql = "gen_random_uuid()")]
        pub id: Uuid,
        #[column(not_null, varchar = 120)]
        pub name: String,
        #[column(not_null)]
        pub email: String,
        #[column(default = 18)]
        pub age: i32,
        pub metadata: Option<Value>,
        pub created_at: NaiveDateTime,
        pub updated_at: DateTime<Utc>,
        pub raw_bytes: Vec<u8>,
        pub rating: f64,
        pub is_verified: bool,
    }

    #[table("audit_logs", schema = "auth")]
    pub struct AuditLogs {
        #[column(primary_key, auto_increment)]
        pub id: i64,
        #[column(references = Accounts::id, on_delete = "set null")]
        pub account_id: Option<Uuid>,
    }
}

#[test]
fn test_sqlite_ddl_generation_and_new_struct() {
    let stmts = sqlite_schema::UsersTable::schema().to_create_sql::<SqliteDialect>();
    let joined = stmts.join("\n");

    assert!(joined.contains("CREATE TABLE \"users\""));
    assert!(joined.contains("\"id\" INTEGER PRIMARY KEY AUTOINCREMENT"));
    assert!(joined.contains("\"name\" TEXT NOT NULL"));
    assert!(joined.contains("\"age\" INTEGER NOT NULL DEFAULT 0"));
    assert!(joined.contains("\"nickname\" TEXT DEFAULT 'O''Reilly'"));
    assert!(joined.contains("\"created_at\" TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP"));
    assert!(joined.contains("\"bio\" TEXT"));
    assert!(joined.contains("\"avatar\" BLOB"));
    assert!(joined.contains("\"score\" REAL"));
    assert!(joined.contains("\"active\" INTEGER NOT NULL"));
    assert!(joined.contains("CONSTRAINT \"chk_users_age\" CHECK (age >= 0)"));
    assert!(joined.contains("CREATE UNIQUE INDEX \"uq_users_email\" ON \"users\" (\"email\");"));
    assert!(
        joined.contains("CREATE INDEX \"idx_users_name_age\" ON \"users\" (\"name\", \"age\");")
    );

    let post_stmts = sqlite_schema::PostsTable::schema().to_create_sql::<SqliteDialect>();
    let post_sql = post_stmts.join("\n");
    assert!(post_sql.contains(
        "CONSTRAINT \"fk_posts_author_id\" FOREIGN KEY (\"author_id\") REFERENCES \"users\" (\"id\") ON DELETE CASCADE"
    ));

    let tag_stmts = sqlite_schema::UserTagsTable::schema().to_create_sql::<SqliteDialect>();
    assert!(tag_stmts[0].contains("PRIMARY KEY (\"user_id\", \"tag\")"));

    let _new_user = sqlite_schema::NewUsers {
        name: "Alice".to_string(),
        email: "alice@example.com".to_string(),
        age: None,
        nickname: None,
        created_at: None,
        bio: None,
        avatar: None,
        score: Some(9.5),
        active: true,
    };

    let _: Column<sqlite_schema::UsersTable, i64> = sqlite_schema::users.id;
    let _: Column<sqlite_schema::UsersTable, Option<String>> = sqlite_schema::users.nickname;
}

#[test]
fn test_postgres_ddl_generation() {
    let stmts = pg_schema::AccountsTable::schema().to_create_sql::<PostgresDialect>();
    let joined = stmts.join("\n");

    assert!(joined.contains("CREATE SCHEMA IF NOT EXISTS \"auth\";"));
    assert!(joined.contains("CREATE TABLE \"auth\".\"accounts\""));
    assert!(joined.contains("\"id\" UUID PRIMARY KEY DEFAULT gen_random_uuid()"));
    assert!(joined.contains("\"name\" VARCHAR(120) NOT NULL"));
    assert!(joined.contains("\"age\" INTEGER NOT NULL DEFAULT 18"));
    assert!(joined.contains("\"metadata\" JSONB"));
    assert!(joined.contains("\"created_at\" TIMESTAMP NOT NULL"));
    assert!(joined.contains("\"updated_at\" TIMESTAMPTZ NOT NULL"));
    assert!(joined.contains("\"raw_bytes\" BYTEA NOT NULL"));
    assert!(joined.contains("\"rating\" DOUBLE PRECISION NOT NULL"));
    assert!(joined.contains("\"is_verified\" BOOLEAN NOT NULL"));

    let audit_stmts = pg_schema::AuditLogsTable::schema().to_create_sql::<PostgresDialect>();
    let audit_sql = audit_stmts.join("\n");
    assert!(audit_sql.contains("\"id\" BIGSERIAL PRIMARY KEY"));
    assert!(audit_sql.contains("ON DELETE SET NULL"));
}

#[tokio::test]
async fn test_sqlite_live_ddl_execution_and_check_violation() {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    for stmt in sqlite_schema::UsersTable::schema().to_create_sql::<SqliteDialect>() {
        sqlx::query(sqlx::AssertSqlSafe(stmt))
            .execute(&pool)
            .await
            .unwrap();
    }

    sqlx::query("INSERT INTO users (name, email, age, active) VALUES (?1, ?2, ?3, ?4)")
        .bind("Bob")
        .bind("bob@example.com")
        .bind(25)
        .bind(1)
        .execute(&pool)
        .await
        .unwrap();

    let err = sqlx::query("INSERT INTO users (name, email, age, active) VALUES (?1, ?2, ?3, ?4)")
        .bind("Bad")
        .bind("bad@example.com")
        .bind(-5)
        .bind(1)
        .execute(&pool)
        .await
        .unwrap_err();

    let db_err = err.as_database_error().unwrap();
    let mapped = Error::from_sqlite_code(db_err.code().as_deref(), db_err.message());
    assert!(matches!(mapped, Error::CheckViolation(_)));
}
