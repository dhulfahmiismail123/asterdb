# SPEC 01: Core Types, Dialect Traits & Error Taxonomy (`asterdb-core`)

## Requirements
- Define dialect-agnostic SQL AST structures (`SelectAst`, `InsertAst`, `UpdateAst`, `DeleteAst`, `ExprNode`).
- Compile AST into deterministic `CompiledQuery { sql: String, params: Vec<SqlValue> }`.
- Enforce positional parameter placeholders per dialect (`?1, ?2` for SQLite; `$1, $2` for PostgreSQL).
- Map all driver, migration, and serialization failures into a unified `asterdb_core::Error` enum.

## Invariants & Constraints
- **Zero Non-Determinism:** `std::collections::HashMap` and `HashSet` are **FORBIDDEN** in `asterdb-core`. Use `BTreeMap` and `BTreeSet` exclusively.
- **Zero Runtime Dependencies:** `asterdb-core` **MUST NOT** depend on `tokio` or `sqlx` runtime features; keep it pure data structures and compiler logic.
- **No Panics:** Library functions **MUST** return `Result<T, Error>` instead of `.unwrap()` or `.expect()`.

## Specifications

### `SqlValue` Variants
| Variant | Rust Type | SQLite Binding | Postgres Binding |
| :--- | :--- | :--- | :--- |
| `Null` | `Option<T>::None` | `NULL` | `NULL` |
| `Bool(bool)` | `bool` | `INTEGER (0/1)` | `BOOLEAN` |
| `Int32(i32)` | `i32` | `INTEGER` | `INT4` |
| `Int64(i64)` | `i64` | `INTEGER` | `INT8` |
| `Float64(f64)` | `f64` | `REAL` | `FLOAT8` |
| `Text(String)` | `String` | `TEXT` | `TEXT` |
| `Bytes(Vec<u8>)` | `Vec<u8>` | `BLOB` | `BYTEA` |
| `Json(serde_json::Value)` | `serde_json::Value` | `TEXT` | `JSONB` |
| `Timestamp(chrono::NaiveDateTime)` | `NaiveDateTime` | `TEXT (ISO-8601)` | `TIMESTAMP` |
| `TimestampUtc(chrono::DateTime<chrono::Utc>)` | `DateTime<Utc>` | `TEXT (RFC-3339)` | `TIMESTAMPTZ` |
| `Uuid(uuid::Uuid)` | `uuid::Uuid` | `TEXT` | `UUID` |

## Edge Cases & Error Matrix
| Input / Failure Scenario | Expected Behavior / Error Variant |
| :--- | :--- |
| `f64::NAN` or `f64::INFINITY` passed to `SqlValue` | Convert to `SqlValue::Null` (SQLite) or reject with `Error::InvalidParameter` |
| `Option::<T>::None` bound to parameter | Map to `SqlValue::Null` while preserving positional placeholder index (`?N` / `$N`) |
| `.fetch_one()` returns 0 rows | `Error::RowNotFound` |
| SQLite `2067` / Postgres `23505` | `Error::UniqueViolation(constraint_name)` |
| SQLite `787` / Postgres `23503` | `Error::ForeignKeyViolation(constraint_name)` |
| SQLite `275` / Postgres `23514` | `Error::CheckViolation(constraint_name)` |
| Applied `.sql` file hash differs from DB journal | `Error::MigrationChecksumMismatch { tag }` |
| JSON deserialization failure on row/relation | `Error::Serialization(serde_json::Error)` |
| Underlying driver/network failure | `Error::Database(String)` |

## Expected Usage
```rust
use asterdb_core::{CompiledQuery, Dialect, SqlValue, SqliteDialect, PostgresDialect};

let query = CompiledQuery {
    sql: "SELECT id FROM users WHERE role = ?1 AND deleted_at IS NULL".to_string(),
    params: vec![SqlValue::Text("admin".into())],
};

assert_eq!(SqliteDialect::placeholder(1), "?1");
assert_eq!(PostgresDialect::placeholder(1), "$1");
```

## Progress & Verification Checklist
- [x] **1. Core Structures Implementation**
  - [x] Implement `SqlValue` enum with `From<T>` for all supported Rust primitives and `Option<T>`.
  - [x] Implement `CompiledQuery` struct and `Dialect` trait (`SqliteDialect`, `PostgresDialect`).
  - [x] Implement `Error` enum with `thiserror::Error` and driver error code mappers.
- [x] **2. Comprehensive Unit Tests (`tests/unit/core_ast_test.rs`)**
  - [x] **Placeholder Indexing:** Verify sequential placeholder generation (`?1..=?50` for SQLite; `$1..=$50` for Postgres) and index reset between queries.
  - [x] **Edge Values:** Test `i64::MIN`, `i64::MAX`, `f64::NAN`, empty `Vec<u8>`, nested JSON, and `Option::None` conversions.
  - [x] **Error Mapping:** Test SQLite (`2067`, `787`, `275`) and Postgres (`23505`, `23503`, `23514`) error code mapping.
  - [x] **Determinism:** Insert keys into metadata `BTreeMap` in reverse order and assert serialized JSON is byte-identical.
