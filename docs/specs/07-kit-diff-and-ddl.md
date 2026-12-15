# SPEC 07: Schema Diff Engine & Dialect DDL Generator (`asterdb-core` & `asterdb-kit`)

## Requirements
- Compute structural differences between `prev: SchemaSnapshot` and `next: SchemaSnapshot` into ordered `Vec<MigrationStep>`.
- Order DDL operations safely to satisfy dependency graphs.
- Detect column/table renames via explicit `renamed_from` attribute or interactive CLI confirmation (`[y/N]`) when 1 column is removed and 1 type-compatible column is added.
- Implement **SQLite 12-Step Table Recreation** whenever SQLite schema alterations exceed native `ALTER TABLE` capabilities.

## Invariants & Constraints
- **Dependency-Safe DDL Ordering:** Steps **MUST** always execute in this exact order:
  1. `DropIndex` / `DropForeignKey`
  2. `DropTable`
  3. `CreateEnum` / `AlterEnum` (PostgreSQL)
  4. `CreateTable` / `RenameTable`
  5. `AddColumn` / `DropColumn` / `RenameColumn` / `AlterColumn` (or 12-Step Recreation)
  6. `CreateIndex` / `AddForeignKey`
- **Zero Data Loss & Generated Column Exclusion on SQLite Table Recreation:** Any SQLite 12-Step recreation **MUST** copy all surviving non-generated common columns (`generated_as.is_none()`) into `__new_<table>` and verify `PRAGMA foreign_key_check` before committing. Attempting to `INSERT` into a `GENERATED ALWAYS AS` column is a SQLite syntax error and is **FORBIDDEN**.

## Specifications

### Diff Operations & Dialect SQL Output
| `MigrationStep` | SQLite DDL Output | PostgreSQL DDL Output |
| :--- | :--- | :--- |
| `CreateTable(t)` | `CREATE TABLE t (...);` | `CREATE TABLE t (...);` |
| `DropTable(t)` | `DROP TABLE t;` | `DROP TABLE t;` |
| `RenameTable { from, to }` | `ALTER TABLE from RENAME TO to;` | `ALTER TABLE from RENAME TO to;` |
| `AddColumn { t, col }` | `ALTER TABLE t ADD COLUMN ...;` | `ALTER TABLE t ADD COLUMN ...;` |
| `DropColumn { t, col }` | `ALTER TABLE t DROP COLUMN col;` | `ALTER TABLE t DROP COLUMN col;` |
| `RenameColumn { t, from, to }` | `ALTER TABLE t RENAME COLUMN from TO to;` | `ALTER TABLE t RENAME COLUMN from TO to;` |
| `AlterColumn { t, col }` | **12-Step Table Recreation** (`__new_t`) | `ALTER TABLE t ALTER COLUMN ...;` |
| `CreateIndex(idx)` | `CREATE [UNIQUE] INDEX ...;` | `CREATE [UNIQUE] INDEX ...;` |
| `DropIndex(name)` | `DROP INDEX name;` | `DROP INDEX name;` |

### SQLite 12-Step Table Recreation State Sequence
1. `PRAGMA foreign_keys=OFF;`
2. `BEGIN TRANSACTION;`
3. `CREATE TABLE __new_<table> (...new schema...);`
4. `INSERT INTO __new_<table> (writable_common_cols) SELECT writable_common_cols FROM <table>;` *(excludes `generated_as` columns)*
5. `DROP TABLE <table>;`
6. `ALTER TABLE __new_<table> RENAME TO <table>;`
7. Recreate all indexes on `<table>`.
8. `PRAGMA foreign_key_check;`
9. `COMMIT;`
10. `PRAGMA foreign_keys=ON;`

## Edge Cases & Error Matrix
| Edge Case | Expected Behavior |
| :--- | :--- |
| `prev == next` (zero schema changes) | Returns empty `Vec::new()` |
| Column has `#[column(renamed_from = "old_col")]` | Emits `RenameColumn` directly without interactive prompt |
| `--non-interactive` mode without `renamed_from` | Defaults to `DropColumn` + `AddColumn` (never hangs waiting for stdin) |
| SQLite `ADD COLUMN` with `NOT NULL` and no `DEFAULT` | Triggers 12-Step Table Recreation (SQLite rejects native `ADD COLUMN NOT NULL` without default) |
| Table contains `GENERATED ALWAYS AS` column during 12-Step Recreation | Excluded from `INSERT INTO __new_table` column list so SQLite recomputes it automatically |

## Expected Usage
```rust
use asterdb_core::diff::{diff_schemas, RenameResolver};

let steps = diff_schemas(&prev_snapshot, &next_snapshot, RenameResolver::NonInteractive)?;
let sql_statements: Vec<String> = steps.iter().map(|s| s.to_sql("sqlite")).collect();
```

## Progress & Verification Checklist
- [ ] **1. Diff Engine & Dialect DDL Implementation**
  - [ ] Implement `diff_schemas` with strict dependency ordering.
  - [ ] Implement `RenameResolver` (`renamed_from` attribute, interactive terminal prompt, and `--non-interactive`).
  - [ ] Implement PostgreSQL native `ALTER` generator and SQLite 12-Step Table Recreation generator (excluding `generated_as` columns from data copy).
- [ ] **2. Comprehensive Unit Tests (`tests/unit/dialect_ddl_test.rs`)**
  - [ ] **All Diff Operations:** Test `CreateTable`, `DropTable`, `RenameTable`, `AddColumn`, `DropColumn`, `RenameColumn`, `AlterColumn`, `CreateIndex`, and `DropIndex` in both dialects.
  - [ ] **Rename & Edge Cases:** Verify `renamed_from` emits `RENAME COLUMN`, `--non-interactive` emits `DROP` + `ADD`, and dependency ordering places `DropIndex` before `DropTable`.
- [ ] **3. Integration Tests (`tests/kit_e2e/sqlite_12step_data_test.rs`)**
  - [ ] **Zero Data Loss & Generated Columns:** Populate a SQLite table (including a `generated_as` column) with 50 rows and child foreign keys -> alter column type (`INTEGER` -> `TEXT`) -> execute 12-Step SQL -> assert all 50 rows, recomputed generated values, indexes, and `PRAGMA foreign_key_check` succeed.
