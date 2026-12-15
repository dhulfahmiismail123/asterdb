# PLAN.md — Aster DB Implementation Roadmap

> **Execution Rule:** Execute items strictly in order from Phase 1 to Phase 4. Mark `[x]` only after `cargo test --workspace && cargo clippy --workspace -- -D warnings` exits with status `0`.

## Phase 1: Workspace Setup & SQLite Core (`SPEC 01`, `SPEC 02`, `SPEC 03`, `SPEC 04`)
- [x] **1.1 Workspace Scaffolding:** Initialize Cargo Workspace with 4 crates (`asterdb-core`, `asterdb-macros`, `asterdb-orm`, `asterdb-kit`), `#![forbid(unsafe_code)]`, directory structure per `docs/ARCHITECTURE.md`, and install crates via `cargo add`.
- [x] **1.2 Core Types, Dialects - [ ] **1.2 Core Types, Dialects & Error Taxonomy (`SPEC 01`):** Error Taxonomy (`SPEC 01`):** Implement `SqlValue`, `CompiledQuery`, `Dialect` trait, `BTreeMap` metadata invariants, and `asterdb_core::Error` mappings.
- [ ] **1.3 Schema Proc-Macro (`SPEC 02`):** Implement `#[table]`, `#[column(...)]`, `#[index]`, `#[unique_index]`, `#[composite_pk]`, `#[check]`, and `New<Struct>` codegen for SQLite.
- [ ] **1.4 SQL Query Builder & DML (`SPEC 03`):** Implement `SELECT` (indexed tuple projections), `INSERT` (`ON CONFLICT`, `RETURNING`), `UPDATE`, `DELETE`, `JOIN`, filter operators, and `trybuild` compile-fail tests.
- [ ] **1.5 Advanced SQL & Transactions (`SPEC 04`):** Implement `sql!` macro, aggregates (`GROUP BY`, `HAVING`), `CTE`, `in_subquery`, `exists`, `.prepare()`, and `db.transaction()`.

## Phase 2: Relational Query API (`SPEC 05`)
- [ ] **2.1 Relations Macro:** Implement `relations!` macro for `One<T>` and `Many<T>` with compile-time PK/FK type checks.
- [ ] **2.2 Single-Query JSON Compiler:** Implement SQLite `json_group_array` + `json_object` correlated subquery compiler up to 3 nesting levels.
- [ ] **2.3 Projection & Scoped Child Filtering:** Implement `exclude!` / `include!` and `.with_filtered(...)` with atomic query-counter integration tests asserting `query_count == 1`.

## Phase 3: Migration Kit Engine SQLite (`SPEC 06`, `SPEC 07`, `SPEC 08`)
- [ ] **3.1 Static AST Extractor & Snapshot (`SPEC 06`):** Implement `syn` parser supporting single-file, multi-file, and recursive folder discovery into deterministic JSON snapshots.
- [ ] **3.2 Diff Engine & SQLite 12-Step DDL (`SPEC 07`):** Implement `diff_schemas`, `RenameResolver`, dependency ordering, and SQLite 12-Step Table Recreation (excluding `generated_as` columns from data copy).
- [ ] **3.3 CLI Commands & Migration Runner (`SPEC 08`):** Implement `asterdb.config.toml`, `init`, `generate` (`--custom` + no-op), `migrate` (advisory/exclusive lock + SHA-256 verification), `push`, and `pull` for SQLite.

## Phase 4: PostgreSQL Parity & Drizzle Extras (`SPEC 01`–`SPEC 09`)
- [ ] **4.1 PostgreSQL Dialect & Parity Features (`SPEC 02`–`05`, `SPEC 09`):** Implement `asterdb_orm::pg::table`, `#[pg_enum]`, custom `schema` namespaces, `$1, $2` placeholders, `json_agg` / `json_build_object` relational compiler, `alias()` self-joins, `.into_dynamic()`, `generated_as`, and `on_update_fn`.
- [ ] **4.2 PostgreSQL Kit & Extra CLI Commands (`SPEC 07`–`SPEC 09`):** Implement PG native `ALTER TABLE` diffing, PG introspection (`push`/`pull`), global `--config` flag, `check` (collision detection), `export`, and `up`.
- [ ] **4.3 Final End-to-End Workspace Verification:** Verify every checklist item across `SPEC 01` through `SPEC 09` passes `cargo test --workspace && cargo clippy --workspace -- -D warnings`.
