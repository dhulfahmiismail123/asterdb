# PRD: Aster DB (`asterdb`) — Product Requirements Document

## 1. Product Overview
**Aster DB (`asterdb`)** is a Rust monorepo providing a dialect-first, compile-time type-safe SQL query builder (`asterdb-orm`) and snapshot-based schema migration toolkit (`asterdb-kit`), modeling the architecture and developer experience of **Drizzle ORM & Drizzle Kit**: *"If you know SQL, you know Aster DB."*

## 2. Monorepo Components
1. **`asterdb-core` (Library):** Dialect traits, SQL AST compiler, deterministic schema snapshot model, diff engine, and unified error taxonomy.
2. **`asterdb-macros` (Proc-Macros):** Procedural macros for dialect-specific tables (`#[table]`), PostgreSQL enums (`#[pg_enum]`), relations (`relations!`), and parameterized raw SQL (`sql!`).
3. **`asterdb-orm` (Public Library):** Dialect schema modules (`sqlite`, `pg`), type-safe DML query builders, single-query relational API, dynamic query mode, and `sqlx` driver adapters.
4. **`asterdb-kit` (CLI Binary):** Static AST schema extractor (`syn`), snapshot differ, DDL generator, transactional migration runner, and live DB introspector.

## 3. Functional Requirements Summary

### A. `asterdb-orm` (`SPEC 01` – `SPEC 05`, `SPEC 09`)
- **Dialect-Specific Schemas:** Explicit modules (`asterdb_orm::sqlite`, `asterdb_orm::pg`) exposing native column types, `#[pg_enum]`, custom `schema` namespaces, `GENERATED ALWAYS AS` columns, `on_update_fn` hooks, and table constraints (`#[index]`, `#[unique_index]`, `#[composite_pk]`, `#[check]`).
- **SQL-Like Query Builder:** Type-safe `SELECT`, `INSERT` (`ON CONFLICT`, `RETURNING`), `UPDATE`, `DELETE`, `INNER JOIN`, `LEFT JOIN`, self-join `alias()`, `.into_dynamic()` conditional chaining, aggregates (`GROUP BY`, `HAVING`), `CTE` (`WITH`), `sql!` raw escape hatch, `.prepare()`, and ACID transactions.
- **Single-Query Relational API:** Explicit `One<T>` and `Many<T>` relations via `relations!` compiled into **exactly 1 SQL statement** (anti N+1) using database-native JSON aggregation (`json_group_array` / `json_agg`), supporting `exclude!`/`include!` projections and `.with_filtered(...)` up to 3 nesting levels.

### B. `asterdb-kit` (`SPEC 06` – `SPEC 09`)
- **Static AST Schema Extraction:** Extracts schemas directly from single-file, multi-file, or directory Rust sources using `syn` without compiling the user crate.
- **CLI Commands:**
  - `init`: Scaffolds `asterdb.config.toml` and `migrations/meta/`.
  - `generate`: Diffs Rust AST against latest JSON snapshot (supporting `renamed_from` hints, `--custom` empty migrations, and `--non-interactive`) to emit sequential `.sql` migrations.
  - `migrate`: Acquires exclusive/advisory DB lock, verifies SHA-256 checksums in `__asterdb_migrations`, and executes pending `.sql` migrations transactionally.
  - `push`: Introspects live DB and applies schema diff DDL directly without writing migration files.
  - `pull`: Introspects live DB and generates compilable Rust `#[table]` code.
  - `check`: Validates `_journal.json` and snapshot chain for Git merge collisions.
  - `export`: Prints full raw SQL DDL to `stdout` without touching disk or DB.
  - `up`: Upgrades legacy snapshot JSON files to the latest schema format.

## 4. Scope Boundaries
- **In-Scope:** SQLite (Phase 1–3) and PostgreSQL (Phase 4).
- **Out-of-Scope:** Web GUI Studio, MySQL/NoSQL dialects, and lazy-loading ActiveRecord patterns.

## 5. Definition of Done
- [ ] All `trybuild` compile-fail tests pass across `SPEC 02`, `03`, `04`, `05`, and `09`.
- [ ] Relational queries with 3 nested relation levels execute in exactly **1 SQL statement** verified by query counter tests.
- [ ] Complete CLI lifecycle (`init` -> `generate` -> `migrate` -> `push` -> `pull` -> `check` -> `export` -> `up`) passes end-to-end on both SQLite and PostgreSQL.
- [ ] `cargo test --workspace` and `cargo clippy --workspace -- -D warnings` pass with exit code `0`.
