# ARCHITECTURE: Aster DB (`asterdb`) — Technical Blueprint & Workspace Topology

This document locks the workspace directory structure, crate dependency graph, external dependencies, and internal compiler architecture so the AI Agent maintains strict modularity without circular dependencies or trait complexity.

---

## 1. Strict Crate Dependency Graph (DAG)

Dependencies between internal crates **MUST** form a strict Directed Acyclic Graph (DAG). Circular or sibling cross-dependencies between `asterdb-orm` and `asterdb-kit` are **FORBIDDEN**.

```text
                  ┌──────────────────┐
                  │  asterdb-core    │  (Zero runtime/IO deps: pure AST, Snapshot, Diff, Error)
                  └────────┬─────────┘
                           │
            ┌──────────────┴──────────────┐
            ▼                             ▼
   ┌─────────────────┐           ┌─────────────────┐
   │   asterdb-orm   │           │   asterdb-kit   │  (Strictly decoupled; NEVER depend on each other)
   └────────┬────────┘           └─────────────────┘
            │
            ▼
   ┌─────────────────┐
   │ asterdb-macros  │  (Pure proc-macro crate; emits code targeting asterdb-orm & asterdb-core)
   └─────────────────┘
```

### Isolation Rules
1. **`asterdb-core` (Foundation):** Contains zero `tokio`, `sqlx`, or `clap` dependencies. Pure data models, SQL AST compilers, snapshot serializers, and diff algorithms.
2. **`asterdb-macros` (Compile-Time Codegen):** Depends only on `syn`, `quote`, and `proc-macro2`. Generates Rust tokens referencing `asterdb_orm` and `asterdb_core` paths.
3. **`asterdb-orm` (Runtime Library):** Depends on `asterdb-core` and `asterdb-macros`. **MUST NOT** depend on `asterdb-kit` or `syn`.
4. **`asterdb-kit` (CLI Tool):** Depends only on `asterdb-core` and `syn` (for static AST parsing). **MUST NOT** depend on `asterdb-orm` or `asterdb-macros` so CLI builds remain fast and decoupled from user runtime code.

---

## 2. Locked Workspace Directory Structure

AI Agent **MUST** organize files according to this exact module layout (do not dump all code into `lib.rs`):

```text
asterdb/
├── Cargo.toml                          # Virtual workspace manifest
├── AGENTS.md                           # Autonomous execution rules
├── PLAN.md                             # Sequential implementation checklist
├── README.md                           # Repository guide
├── docs/
│   ├── PRD.md                          # Product requirements & DoD
│   ├── ARCHITECTURE.md                 # This file
│   └── specs/                          # Behavioral specs (01..09)
├── crates/
│   ├── asterdb-core/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs                  # #![forbid(unsafe_code)] + public re-exports
│   │       ├── error.rs                # Unified Error taxonomy
│   │       ├── value.rs                # SqlValue enum & conversions
│   │       ├── dialect.rs              # Dialect trait, SqliteDialect, PostgresDialect
│   │       ├── ast/
│   │       │   ├── mod.rs
│   │       │   ├── expr.rs             # Filter & operator AST nodes
│   │       │   ├── query.rs            # Select, Insert, Update, Delete, Join, CTE AST
│   │       │   └── relational.rs       # Nested relation tree AST & JSON subquery compiler
│   │       ├── schema.rs               # SchemaSnapshot, TableDef, ColumnDef, EnumDef (BTreeMap)
│   │       └── diff/
│   │           ├── mod.rs              # diff_schemas() & RenameResolver
│   │           ├── sqlite.rs           # SQLite native ALTER & 12-Step Table Recreation DDL
│   │           └── postgres.rs         # PostgreSQL native ALTER & ENUM DDL
│   │
│   ├── asterdb-macros/
│   │   ├── Cargo.toml                  # [lib] proc-macro = true
│   │   └── src/
│   │       ├── lib.rs                  # Entry points: #[table], #[pg_enum], relations!, sql!
│   │       ├── table.rs                # Struct & attribute parser -> New<T>, <T>Table, Column markers
│   │       ├── pg_enum.rs              # Enum parser -> CREATE TYPE metadata & Into<SqlValue>
│   │       ├── relations.rs            # relations! parser -> One<T> / Many<T> descriptors
│   │       └── sql_macro.rs            # sql! parser -> safe bind parameter vs column identifier
│   │
│   ├── asterdb-orm/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs                  # #![forbid(unsafe_code)] + prelude
│   │       ├── sqlite/
│   │       │   └── mod.rs              # sqlite::table macro re-export & SQLite column markers
│   │       ├── pg/
│   │       │   └── mod.rs              # pg::table, pg::pg_enum re-exports & PG column markers
│   │       ├── expr.rs                 # Type-safe eq, ne, gt, lt, like, in_array, and, or, on_eq
│   │       ├── alias.rs                # alias(table, "name") for self-joins
│   │       ├── builder/
│   │       │   ├── mod.rs
│   │       │   ├── select.rs           # SelectBuilder + tuple projections + .into_dynamic()
│   │       │   ├── insert.rs           # InsertBuilder + ON CONFLICT + RETURNING
│   │       │   ├── update.rs           # UpdateBuilder + on_update_fn hook injection
│   │       │   ├── delete.rs           # DeleteBuilder
│   │       │   └── prepared.rs         # PreparedQuery<T>
│   │       ├── relational/
│   │       │   └── mod.rs              # db.query().<table>().find_many() / find_first()
│   │       └── driver/
│   │           ├── mod.rs              # QueryExecutor trait & Transaction wrapper
│   │           └── sqlx_adapter.rs     # sqlx::SqlitePool & sqlx::PgPool implementations
│   │
│   └── asterdb-kit/
│       ├── Cargo.toml                  # [[bin]] name = "asterdb-kit"
│       └── src/
│           ├── main.rs                 # #![forbid(unsafe_code)] + clap CLI entrypoint
│           ├── config.rs               # asterdb.config.toml parser + env:VAR expansion
│           ├── extractor.rs            # syn static AST parser (single/multi-file/dir)
│           ├── journal.rs              # _journal.json & SHA-256 checksum verification
│           ├── introspect/
│           │   ├── mod.rs              # Live DB -> SchemaSnapshot trait
│           │   ├── sqlite.rs           # sqlite_master & PRAGMA introspector
│           │   └── postgres.rs         # information_schema & pg_catalog introspector
│           ├── codegen.rs              # SchemaSnapshot -> Rust #[table] file generator (pull)
│           └── commands/
│               ├── mod.rs
│               ├── init.rs
│               ├── generate.rs
│               ├── migrate.rs          # Exclusive/advisory lock + transactional runner
│               ├── push.rs
│               ├── pull.rs
│               ├── check.rs
│               ├── export.rs
│               └── up.rs
│
└── tests/                              # Comprehensive multi-layer test suite
    ├── unit/
    │   ├── core_ast_test.rs            # Placeholders, SqlValue edge cases, Error mapping
    │   ├── macro_ddl_test.rs           # All Rust types, modifiers, New<T> wrapping, indexes
    │   ├── snapshot_diff_test.rs       # BTreeMap determinism, AST extraction, diff ordering
    │   └── dialect_ddl_test.rs         # SQLite 12-Step DDL & Postgres ALTER/ENUM DDL
    ├── integration_sqlite/
    │   ├── crud_and_joins_test.rs      # CRUD, bulk insert, upsert, JOIN column alias safety
    │   ├── advanced_sql_tx_test.rs     # sql! safety, GROUP BY/HAVING, CTE, prepare(), rollback
    │   └── relational_query_test.rs    # 1-query counter assertion, 3-level nesting, sub-filters
    ├── integration_pg/
    │   ├── pg_types_and_enum_test.rs   # PG native UUID, JSONB, #[pg_enum], custom schema namespace
    │   └── pg_relational_test.rs       # PG json_agg / json_build_object single-query verification
    ├── kit_e2e/
    │   ├── cli_lifecycle_test.rs       # init -> generate -> migrate -> push -> pull -> check -> export -> up
    │   ├── migration_safety_test.rs    # SHA-256 tamper abort, concurrent lock, bad SQL rollback
    │   └── sqlite_12step_data_test.rs  # Zero data loss + generated_as exclusion during table recreation
    └── compile_fail/
        ├── runner.rs                   # trybuild test harness
        ├── fk_type_mismatch.rs
        ├── query_type_mismatch.rs
        ├── unjoined_column.rs
        ├── having_without_groupby.rs
        ├── generated_col_mutation.rs
        └── invalid_relation.rs
```

---

## 3. Dependency Installation via `cargo add`

Do not manually guess version numbers. Initialize dependencies using `cargo add` per crate:

- **`crates/asterdb-core`:**
  - `cargo add serde --features derive`
  - `cargo add serde_json thiserror uuid`
  - `cargo add chrono --features serde`
  - `cargo add uuid --features v4,serde`
- **`crates/asterdb-macros`:**
  - `cargo add syn --features full,extra-traits`
  - `cargo add quote proc-macro2`
- **`crates/asterdb-orm`:**
  - `cargo add --path ../asterdb-core`
  - `cargo add --path ../asterdb-macros`
  - `cargo add tokio --features full`
  - `cargo add sqlx --features runtime-tokio,sqlite,postgres,json,chrono,uuid`
  - `cargo add serde --features derive`
  - `cargo add serde_json chrono uuid`
- **`crates/asterdb-kit`:**
  - `cargo add --path ../asterdb-core`
  - `cargo add syn --features full,extra-traits`
  - `cargo add tokio --features full`
  - `cargo add sqlx --features runtime-tokio,sqlite,postgres,json,chrono,uuid`
  - `cargo add clap --features derive`
  - `cargo add serde --features derive`
  - `cargo add serde_json toml sha2 hex walkdir thiserror`
- **Workspace Dev-Dependencies (`tests/`):**
  - `cargo add --dev trybuild tempfile`

---

## 4. Concrete Struct Codegen Pattern (Anti Trait-Bound Hell)
1. `#[table("users")]` generates a concrete unit struct `UsersTable` and constant `pub const users: UsersTable = UsersTable;`.
2. Each field becomes a typed marker `Column<UsersTable, FieldType>` (e.g., `Column<UsersTable, i64>`).
3. Filter functions like `eq<T, V>(col: Column<T, V>, val: V) -> Expr<T>` enforce type equality directly through standard Rust generic parameter unification.
4. Tuple projections (`select((users.id, posts.id))`) emit deterministic positional aliases (`AS __c0, AS __c1`) in SQL and decode rows by numeric index (`row.try_get(0)`), eliminating column name collisions across joins.

## 5. Single-Query Relational SQL Compilation
When `db.query().users().find_many().with(users::posts)` is invoked:
- The compiler builds a single outer `SELECT` statement where each requested relation is injected as a correlated JSON subquery column:
  - **SQLite:** `COALESCE((SELECT json_group_array(json_object(...)) FROM (SELECT ... WHERE child.fk = parent.pk ...)), '[]')`
  - **PostgreSQL:** `COALESCE((SELECT json_agg(json_build_object(...)) FROM (SELECT ... WHERE child.fk = parent.pk ...)), '[]'::json)`
- Wrapping the inner query in `FROM (SELECT ... LIMIT N)` ensures child `.limit(N)` and `.order_by(...)` execute **per parent row** rather than globally across the entire result set.

## 6. Safe SQLite Schema Alterations (12-Step Recreation)
For SQLite schema diffs unsupported by native `ALTER TABLE` (column type change, nullability change, FK/PK modification):
- `asterdb-core` emits the SQLite 12-Step Table Recreation sequence (`PRAGMA foreign_keys=OFF` -> `CREATE TABLE __new_...` -> `INSERT INTO __new_... SELECT writable_common_cols` -> `DROP TABLE` -> `ALTER TABLE RENAME` -> recreate indexes -> `PRAGMA foreign_key_check` -> `PRAGMA foreign_keys=ON`).
- Columns with `generated_as.is_some()` are automatically excluded from the `INSERT ... SELECT` column list so SQLite recomputes them cleanly.
