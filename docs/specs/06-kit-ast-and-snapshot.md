# SPEC 06: Static AST Schema Extractor & JSON Snapshot Format (`asterdb-core` & `asterdb-kit`)

## Requirements
- Extract schema definitions directly from user Rust source files using `syn::parse_file` without compiling the user crate.
- Support single-file path (`"src/schema.rs"`), file array (`["src/a.rs", "src/b.rs"]`), and directory path (`"src/schema"` scanned recursively for `.rs` files).
- Serialize extracted schemas into deterministic JSON snapshots (`migrations/meta/000X_snapshot.json`) using `BTreeMap`.
- Maintain migration history in `migrations/meta/_journal.json`.

## Invariants & Constraints
- **Zero Compilation Dependency:** `asterdb-kit` **MUST NOT** invoke `cargo build` or `cargo run` on the user's crate to extract schemas; extraction must be pure static AST parsing via `syn`.
- **Byte-Identical Serialization:** Because `SchemaSnapshot` uses `BTreeMap` for tables, columns, indexes, and constraints, two identical schemas defined in different file/struct orders **MUST** produce byte-for-byte identical JSON snapshots.

## Specifications

### `SchemaSnapshot` JSON Structure (`migrations/meta/0000_snapshot.json`)
```json
{
  "version": "1",
  "dialect": "sqlite",
  "tables": {
    "users": {
      "name": "users",
      "schema": null,
      "columns": {
        "id": {
          "name": "id",
          "col_type": "INTEGER",
          "primary_key": true,
          "auto_increment": true,
          "not_null": true,
          "unique": false,
          "default": null,
          "generated_as": null,
          "renamed_from": null
        }
      },
      "indexes": {},
      "foreign_keys": {},
      "composite_pk": [],
      "check_constraints": {}
    }
  },
  "enums": {}
}
```

### `_journal.json` Structure (`migrations/meta/_journal.json`)
```json
{
  "version": "1",
  "dialect": "sqlite",
  "entries": [
    {
      "idx": 0,
      "version": "1",
      "when": 1734160000000,
      "tag": "0000_init",
      "breakpoints": true
    }
  ]
}
```

## Edge Cases & Error Matrix
| Edge Case | Expected Behavior |
| :--- | :--- |
| Schema path points to non-existent file/folder | Return `Err(KitError::SchemaPathNotFound(path))` |
| Folder contains `.rs` files without `#[table]` structs | Ignore non-table structs cleanly without error |
| Duplicate `#[table("users")]` defined across two `.rs` files | Return `Err(KitError::DuplicateTableDefinition("users"))` |
| Rust syntax error in `schema.rs` | Return `Err(KitError::AstParseError { file, line, message })` |

## Expected Usage
```rust
use asterdb_kit::extractor::extract_schema_from_paths;
use asterdb_core::schema::SchemaSnapshot;

let snapshot: SchemaSnapshot = extract_schema_from_paths(&["src/schema".into()], "sqlite")?;
let json_output = serde_json::to_string_pretty(&snapshot)?;
```

## Progress & Verification Checklist
- [ ] **1. Static `syn` AST Extractor**
  - [ ] Resolve single file, list of files, and recursive directory traversal for `.rs` files.
  - [ ] Parse `#[table]`, `#[pg_enum]`, `#[column]`, `#[index]`, `#[unique_index]`, `#[composite_pk]`, `#[check]`, and `renamed_from` attributes into `SchemaSnapshot`.
- [ ] **2. Snapshot & Journal Persistence**
  - [ ] Implement `SchemaSnapshot` and `MigrationJournal` serialization/deserialization with `BTreeMap`.
- [ ] **3. Comprehensive Verification Tests (`tests/unit/snapshot_diff_test.rs`)**
  - [ ] **Unit Test (Multi-File & Determinism):** Extract schemas split across 3 nested `.rs` files, shuffle struct order, and assert byte-identical JSON output.
  - [ ] **Unit Test (Error Cases):** Verify duplicate table detection, missing path error, and syntax error reporting.
