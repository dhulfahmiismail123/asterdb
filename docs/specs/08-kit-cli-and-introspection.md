# SPEC 08: CLI Commands, Migration Runner & DB Introspection (`asterdb-kit`)

## Requirements
- Parse project configuration from `asterdb.config.toml` (supporting `"env:VAR_NAME"` resolution for `db_url`).
- Implement 5 core CLI subcommands: `init`, `generate`, `migrate`, `push`, `pull`.
- Track applied migrations in database table `__asterdb_migrations (id INTEGER PRIMARY KEY, hash TEXT NOT NULL, created_at INTEGER NOT NULL)` using SHA-256 checksums.
- Acquire an exclusive migration lock (`BEGIN EXCLUSIVE` on SQLite; `pg_advisory_lock` on PostgreSQL) during `migrate` to prevent concurrent execution races.
- Implement live database introspection (`sqlite_master` / `PRAGMA` for SQLite; `information_schema` / `pg_catalog` for PostgreSQL) to power `push` and `pull`.

## Invariants & Constraints
- **Checksum Integrity:** `migrate` **MUST** compute SHA-256 over every previously applied `.sql` file and abort with `Error::MigrationChecksumMismatch` before running any new migrations if any historical file was modified.
- **Concurrency Safety:** `migrate` **MUST** hold an exclusive database lock across the check-and-apply cycle so parallel container startups cannot double-apply migrations.
- **Transactional Migration Execution:** Each unapplied `.sql` file **MUST** execute inside a database transaction; on SQL error, the failed migration rolls back cleanly without inserting into `__asterdb_migrations`.
- **Non-Destructive `push`:** `asterdb-kit push` **MUST NEVER** create or modify files inside `migrations/`.

## Specifications

### `asterdb.config.toml` Schema
| Key | Type | Required | Default | Example |
| :--- | :--- | :--- | :--- | :--- |
| `dialect` | `String` | Yes | - | `"sqlite"` or `"postgres"` |
| `schema` | `String \| Vec<String>` | Yes | - | `"src/schema.rs"` or `["src/schema"]` |
| `out` | `String` | No | `"./migrations"` | `"./drizzle"` |
| `db_url` | `String` | Yes* | - | `"sqlite:./app.db"` or `"env:DATABASE_URL"` |

### CLI Subcommands State Transitions
| Command | Flags | Execution Pipeline |
| :--- | :--- | :--- |
| `asterdb-kit init` | `--dialect <sqlite\|postgres>` | Verify config does not exist $\rightarrow$ write `asterdb.config.toml` $\rightarrow$ create `migrations/meta/`. |
| `asterdb-kit generate` | `--name <tag>`, `--custom`, `--non-interactive` | Extract AST $\rightarrow$ load latest snapshot $\rightarrow$ compute diff $\rightarrow$ write `000X_<tag>.sql` + `000X_snapshot.json` $\rightarrow$ append to `_journal.json`. |
| `asterdb-kit migrate` | - | Acquire exclusive migration lock $\rightarrow$ `CREATE TABLE IF NOT EXISTS __asterdb_migrations` $\rightarrow$ verify hashes of applied entries $\rightarrow$ execute pending `.sql` files in transaction $\rightarrow$ insert hash records $\rightarrow$ release lock. |
| `asterdb-kit push` | `--force` | Introspect live DB $\rightarrow$ diff against Rust AST schema $\rightarrow$ execute DDL directly against DB. |
| `asterdb-kit pull` | `--out <path>` | Introspect live DB $\rightarrow$ generate valid Rust `#[table]` structs $\rightarrow$ write to target file. |

## Edge Cases & Error Matrix
| Edge Case | Expected Behavior |
| :--- | :--- |
| `init` run when `asterdb.config.toml` already exists | Exit non-zero with `"Config file already exists"` without overwriting |
| `generate` run when `prev == next` (no changes) | Exit `0` with `"No schema changes, nothing to migrate"` and create 0 files |
| `env:MISSING_VAR` in `db_url` when env var is unset | Exit non-zero with descriptive missing environment variable error |
| Previously applied `0000_init.sql` edited on disk | `migrate` aborts immediately with `Error::MigrationChecksumMismatch` |
| SQL syntax error inside `0001_bad.sql` during `migrate` | Transaction rolls back `0001`; `0000` remains applied; `0001` is not recorded |

## Expected Usage
```bash
asterdb-kit init --dialect sqlite
asterdb-kit generate --name initial_schema --non-interactive
asterdb-kit generate --custom --name seed_admin
asterdb-kit migrate
asterdb-kit push
asterdb-kit pull --out src/schema_introspected.rs
```

## Progress & Verification Checklist
- [ ] **1. Config, CLI & Introspection Implementation**
  - [ ] Implement `asterdb.config.toml` parser with `env:VAR_NAME` resolution.
  - [ ] Implement `init`, `generate` (standard + `--custom` + no-op exit), `migrate` (with advisory/exclusive lock), `push`, and `pull`.
  - [ ] Implement SQLite (`sqlite_master`/`PRAGMA`) and PostgreSQL (`information_schema`/`pg_catalog`) introspectors + Rust codegen.
- [ ] **2. Comprehensive End-to-End Integration Tests (`tests/kit_e2e/cli_lifecycle_test.rs` & `migration_safety_test.rs`)**
  - [ ] **`init`:** Verify file/folder creation and duplicate-run protection.
  - [ ] **`generate`:** Verify initial generation, no-op zero-change behavior, and `--custom` empty migration creation.
  - [ ] **`migrate`:** Verify idempotency, SHA-256 tamper detection failure, concurrent lock safety, and transactional rollback on bad SQL.
  - [ ] **`push` & `pull`:** Verify `push` syncs live DB without touching `migrations/`, and `pull` generates valid compilable Rust `#[table]` code matching live DB.
