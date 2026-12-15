# SPEC 09: Full Drizzle Parity — PG Enums, Self-Join Aliases, Dynamic Queries, Hooks & Extra Kit Commands

## Requirements
- Support PostgreSQL native `ENUM` types (`#[pg_enum("name")]`) automatically implementing `Into<SqlValue>` and `sqlx::Type`.
- Support custom PostgreSQL schema namespaces (`#[table("users", schema = "auth")]`).
- Support table aliasing (`alias(users, "inviter")`) for type-safe self-joins.
- Support `.into_dynamic()` query builder mode to allow conditional `if` chaining of `.where_clause()`, `.order_by()`, and `.limit()`.
- Support SQL `GENERATED ALWAYS AS (...)` columns and Rust-side `#[column(on_update_fn = ...)]` hooks automatically injected during `.update()`.
- Extend `asterdb-kit` CLI with `--config <path>` global flag and 3 additional Drizzle Kit commands: `check`, `export`, and `up`.

## Invariants & Constraints
- **Generated Column Read-Only Invariant:** Columns marked `#[column(generated_as = ...)]` **MUST** be excluded from `New<Struct>` and **MUST** fail compilation if passed to `.set(...)` in `UpdateBuilder`.
- **Enum Type Ergonomics:** `#[pg_enum("...")]` **MUST** generate `From<EnumType> for SqlValue` so enum variants pass directly into `eq()`, `.set()`, and `New<Struct>` without manual conversions.
- **Dynamic Query Type Safety:** Calling `.into_dynamic()` erases builder type-state transitions while preserving strict column-value type checking inside `.where_clause(eq(col, val))`.
- **Non-Destructive `export` & `check`:** `asterdb-kit export` and `asterdb-kit check` **MUST** be strictly read-only against disk and database.

## Specifications

### 1. ORM Extensions (`asterdb-orm` & `asterdb-macros`)
| Feature | Rust Syntax | Compiled SQL / Behavior |
| :--- | :--- | :--- |
| **PG Enum** | `#[pg_enum("user_role")] pub enum UserRole { Admin, Member }` | `CREATE TYPE user_role AS ENUM ('admin', 'member');` + `Into<SqlValue>` |
| **PG Schema Namespace** | `#[table("users", schema = "auth")]` | `CREATE SCHEMA IF NOT EXISTS auth; CREATE TABLE auth.users (...);` |
| **Table Alias (Self-Join)** | `let inviter = alias(users, "inviter");` | `LEFT JOIN users AS inviter ON users.invited_by = inviter.id` |
| **Dynamic Query Mode** | `let mut q = db.select(all()).from(users).into_dynamic(); if cond { q = q.limit(10); }` | Type-erased AST builder allowing runtime conditional chaining |
| **Generated Column** | `#[column(generated_as = "first_name || ' ' || last_name", stored = true)]` | `full_name TEXT GENERATED ALWAYS AS (...) STORED` |
| **On-Update Hook** | `#[column(on_update_fn = chrono::Utc::now)]` | Automatically appends `.set(col, hook())` on every `db.update(table)` call (matching exact Rust column type) |

### 2. Additional `asterdb-kit` CLI Commands
| Command | Flags | Execution Behavior |
| :--- | :--- | :--- |
| `asterdb-kit --config <file>` | Global flag on all commands | Overrides default `asterdb.config.toml` (supports multi-environment configs). |
| `asterdb-kit check` | - | Walks `migrations/meta/_journal.json` and snapshots to detect duplicate migration indices, missing `.sql` files, or Git branch collisions; exits non-zero on collision. |
| `asterdb-kit export` | `--dialect <sqlite\|postgres>` | Extracts Rust schema via AST and prints full raw DDL directly to `stdout` without touching disk or DB. |
| `asterdb-kit up` | - | Upgrades legacy `migrations/meta/*_snapshot.json` files to the current snapshot schema version format. |

## Edge Cases & Error Matrix
| Edge Case | Expected Behavior |
| :--- | :--- |
| Git merge leaves two `0002_*.sql` entries in `_journal.json` | `asterdb-kit check` exits non-zero reporting `"Migration collision detected at index 0002"` |
| `#[pg_enum]` used inside SQLite dialect module | Compile-time error (`pg_enum` is restricted to `asterdb_orm::pg`) |
| `on_update_fn` return type differs from field's inner Rust type | Compile-time error enforcing exact type match |
| `db.update(users)` called without setting `on_update_fn` column | Hook automatically populates column; explicit `.set(updated_at, custom)` overrides hook |

## Expected Usage
```rust
use asterdb_orm::pg::{pg_enum, table};
use asterdb_orm::prelude::*;
use chrono::{DateTime, Utc};

#[pg_enum("user_role")]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::Type)]
pub enum UserRole {
    Admin,
    Member,
}

#[table("users", schema = "auth")]
pub struct Users {
    #[column(primary_key, auto_increment)]
    pub id: i64,
    #[column(not_null)]
    pub role: UserRole,
    pub invited_by: Option<i64>,
    #[column(generated_as = "'user_' || id::text", stored = true)]
    pub handle: String,
    #[column(on_update_fn = Utc::now)]
    pub updated_at: Option<DateTime<Utc>>,
}

// Self-join using alias()
let inviter = alias(users, "inviter");
let referrals = db
    .select((users.id, inviter.id))
    .from(users)
    .left_join(inviter, on_eq(users.invited_by, inviter.id))
    .fetch_all(&db)
    .await?;

// Dynamic conditional query building
let mut query = db.select(all()).from(users).into_dynamic();
if only_admins {
    query = query.where_clause(eq(users.role, UserRole::Admin));
}
let filtered = query.limit(25).fetch_all(&db).await?;
```

```bash
asterdb-kit --config asterdb-prod.config.toml check
asterdb-kit export > schema_dump.sql
asterdb-kit up
```

## Progress & Verification Checklist
- [ ] **1. ORM Parity Features**
  - [ ] Implement `#[pg_enum]` macro generating `Into<SqlValue>`, `CREATE TYPE ... AS ENUM` DDL, and `ALTER TYPE ... ADD VALUE` diff support.
  - [ ] Implement `schema = "..."` namespace support in `#[table]` and `asterdb-kit` diff/introspection engines.
  - [ ] Implement `alias(table, "alias_name")` producing aliased `Column` handles for self-joins.
  - [ ] Implement `.into_dynamic()` type-erased builder preserving parameter type safety.
  - [ ] Implement `generated_as` DDL generation (excluded from `New<Struct>`) and `on_update_fn` auto-injection in `UpdateBuilder`.
- [ ] **2. CLI Parity Commands (`asterdb-kit`)**
  - [ ] Implement global `--config <path>` flag across all subcommands.
  - [ ] Implement `asterdb-kit check`, `asterdb-kit export`, and `asterdb-kit up`.
- [ ] **3. Comprehensive Verification Tests (`tests/integration_pg/`, `tests/kit_e2e/`, `tests/compile_fail/`)**
  - [ ] **Unit Test (`pg_enum` & `schema`):** Assert `CREATE SCHEMA`, `CREATE TYPE ... AS ENUM`, and `ALTER TYPE ... ADD VALUE` DDL output.
  - [ ] **Unit Test (`export` & `check`):** Simulate duplicate `0002_*.sql` entries in `_journal.json` and assert `asterdb-kit check` fails with collision error.
  - [ ] **Integration Test (`alias` & `into_dynamic`):** Execute self-join and conditional `.into_dynamic()` filter chain against SQLite `:memory:`.
  - [ ] **Integration Test (`generated_as` & `on_update_fn`):** Verify DB computes `handle` on insert and `UpdateBuilder` auto-populates `updated_at` (`DateTime<Utc>`).
  - [ ] **Compile-Fail Test (`trybuild`):** Setting a `generated_as` column inside `New<Struct>` or `.set()`, or providing an `on_update_fn` with mismatched return type, fails compilation.
