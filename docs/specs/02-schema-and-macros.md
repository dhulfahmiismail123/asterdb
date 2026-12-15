# SPEC 02: Dialect-Specific Schema DSL & Proc-Macros (`asterdb-macros` & `asterdb-orm`)

## Requirements
- Separate schema macros by dialect (`asterdb_orm::sqlite::table` and `asterdb_orm::pg::table`).
- Generate 4 concrete items per `#[table("table_name")]` struct:
  1. Original row struct (`Users`) deriving `Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow`.
  2. Insert struct (`NewUsers`), omitting `auto_increment` and `generated_as` fields, and wrapping non-optional `default`/`default_sql` fields in `Option<T>` (never producing `Option<Option<T>>`).
  3. Table unit struct (`UsersTable`) and global constant `pub const users: UsersTable`.
  4. Typed column markers `Column<UsersTable, FieldType>` on `UsersTable`.
- Support table-level attributes: `#[index]`, `#[unique_index]`, `#[composite_pk]`, `#[check]`.

## Invariants & Constraints
- **No Trait-Bound Hell:** Macro **MUST** emit concrete structs and typed `Column<Table, ColType>` fields—never `HList` or recursive trait bounds.
- **No Double-Option Wrapping:** If a field is already `Option<T>` and has `#[column(default = ...)]`, its type in `New<Struct>` **MUST** remain `Option<T>`.
- **Dialect Isolation:** PostgreSQL-only types (`Uuid` native, `JSONB`, `VARCHAR(N)`, `SERIAL`) and SQLite-only types (`AUTOINCREMENT`) **MUST** only exist in their respective dialect modules.
- **Foreign Key Type Safety:** `#[column(references = Target::col)]` **MUST** fail compilation if source and target Rust types differ (ignoring outer `Option<T>`).

## Specifications

### Dialect Column Type Mapping
| Rust Type | SQLite Column Type | PostgreSQL Column Type |
| :--- | :--- | :--- |
| `i32` | `INTEGER` | `INTEGER` (`SERIAL` if `auto_increment`) |
| `i64` | `INTEGER` | `BIGINT` (`BIGSERIAL` if `auto_increment`) |
| `String` | `TEXT` | `TEXT` (`VARCHAR(N)` if `varchar = N`) |
| `bool` | `INTEGER` | `BOOLEAN` |
| `f64` | `REAL` | `DOUBLE PRECISION` |
| `Vec<u8>` | `BLOB` | `BYTEA` |
| `chrono::NaiveDateTime` | `TEXT` | `TIMESTAMP` |
| `chrono::DateTime<chrono::Utc>` | `TEXT` | `TIMESTAMPTZ` |
| `uuid::Uuid` | `TEXT` | `UUID` |
| `serde_json::Value` | `TEXT` | `JSONB` |

### Column & Table Attributes
| Attribute | Scope | Syntax | Generated DDL |
| :--- | :--- | :--- | :--- |
| `primary_key` | Column | `#[column(primary_key)]` | `PRIMARY KEY` |
| `auto_increment` | Column | `#[column(primary_key, auto_increment)]` | `AUTOINCREMENT` (SQLite) / `SERIAL` (PG) |
| `not_null` | Column | `#[column(not_null)]` | `NOT NULL` (implicit on non-`Option<T>`) |
| `unique` | Column | `#[column(unique)]` | `UNIQUE` |
| `default` | Column | `#[column(default = "val")]` | `DEFAULT 'val'` |
| `default_sql` | Column | `#[column(default_sql = "CURRENT_TIMESTAMP")]` | `DEFAULT CURRENT_TIMESTAMP` |
| `references` | Column | `#[column(references = Users::id)]` | `REFERENCES users(id)` |
| `on_delete` | Column | `#[column(on_delete = "cascade")]` | `ON DELETE CASCADE` (`cascade`, `set null`, `restrict`, `no action`) |
| `renamed_from` | Column | `#[column(renamed_from = "old_name")]` | Metadata hint for `asterdb-kit` diff engine |
| `#[index]` | Table | `#[index(name = "idx_x", columns = ["a", "b"])]` | `CREATE INDEX idx_x ON tbl (a, b);` |
| `#[unique_index]` | Table | `#[unique_index(name = "uq_x", columns = ["a"])]` | `CREATE UNIQUE INDEX uq_x ON tbl (a);` |
| `#[composite_pk]` | Table | `#[composite_pk(a, b)]` | `PRIMARY KEY (a, b)` |
| `#[check]` | Table | `#[check(name = "chk_x", expr = "age >= 18")]` | `CONSTRAINT chk_x CHECK (age >= 18)` |

## Edge Cases & Error Matrix
| Scenario | Expected Behavior |
| :--- | :--- |
| `Option<String>` field with `#[column(not_null)]` | Compile-time macro error: conflicting nullability |
| `Option<String>` field with `#[column(default = "x")]` | Field in `New<Struct>` remains `Option<String>` (never `Option<Option<String>>`) |
| `default = "O'Reilly"` containing single quote | Escape single quotes in DDL (`DEFAULT 'O''Reilly'`) |
| Table defined with 0 columns | Compile-time macro error: `#[table]` requires at least one column |
| `#[composite_pk(unknown_col)]` | Compile-time macro error pointing to `unknown_col` span |
| Invalid `on_delete = "drop"` value | Compile-time macro error listing valid referential actions |

## Expected Usage
```rust
use asterdb_orm::pg::table;
use uuid::Uuid;
use serde_json::Value;

#[table("users")]
#[unique_index(name = "uq_users_email", columns = ["email"])]
#[check(name = "chk_users_age", expr = "age >= 0")]
pub struct Users {
    #[column(primary_key, default_sql = "gen_random_uuid()")]
    pub id: Uuid,
    #[column(not_null, varchar = 120)]
    pub name: String,
    #[column(not_null)]
    pub email: String,
    #[column(default = 0)]
    pub age: i32,
    #[column(default = "guest")]
    pub nickname: Option<String>,
    pub profile: Option<Value>,
}

#[table("posts")]
pub struct Posts {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null, references = Users::id, on_delete = "cascade")]
    pub author_id: Uuid,
    #[column(not_null)]
    pub title: String,
}
```

## Progress & Verification Checklist
- [x] **1. Proc-Macro Implementation (`asterdb-macros`)**
  - [x] Parse `#[table("...")]` struct and emit `New<Struct>`, `<Struct>Table`, and `pub const <table_name>`.
  - [x] Support all column attributes and table-level constraints (`#[index]`, `#[unique_index]`, `#[composite_pk]`, `#[check]`).
- [x] **2. DDL Generation & Type Checks**
  - [x] Implement `TableSchema::to_create_sql::<D: Dialect>()` for SQLite and PostgreSQL.
  - [x] Emit compile-time type assertion for `references = Target::col`.
- [x] **3. Comprehensive Verification Tests (`tests/unit/macro_ddl_test.rs` & `tests/compile_fail/`)**
  - [x] **Unit Test:** Verify `CREATE TABLE` and `CREATE INDEX` DDL for all Rust types and modifiers in both SQLite and PG.
  - [x] **Unit Test:** Verify `New<Struct>` omits `auto_increment`, wraps `default` non-optional fields in `Option<T>`, and keeps `Option<T>` fields as single `Option<T>`.
  - [x] **Integration Test:** Execute DDL on live SQLite `:memory:` and verify `Error::CheckViolation` triggers on invalid `#[check]` data.
  - [x] **Compile-Fail (`trybuild`):** `references` type mismatch (`String` -> `i64`), conflicting `Option<T>` + `not_null`, empty struct, and invalid `on_delete` fail compilation.
