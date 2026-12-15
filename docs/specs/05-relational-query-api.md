# SPEC 05: Relational Query API & Single-Query JSON Compiler (`asterdb-orm` & `asterdb-macros`)

## Requirements
- Define explicit `One<Target>` and `Many<Target>` relations via `relations!` macro without altering physical table schemas.
- Provide `db.query().<table>().find_many()` and `.find_first()` builders.
- Support partial column selection/exclusion (`columns(exclude!(...))` / `columns(include!(...))`) on root and nested relations.
- Support nested filtering, ordering, and limits inside child relations via `.with_filtered(rel, |q| ...)`.

## Invariants & Constraints
- **Strict Single-Query Guarantee (Anti N+1):** Every `find_many()` or `find_first()` call—regardless of nesting depth (up to 3 levels)—**MUST** compile into **exactly 1 SQL statement**. Executing secondary follow-up queries per parent row is **FORBIDDEN**.
- **Null-Safe Empty Collections:** A `Many<Child>` relation with 0 matching rows **MUST** deserialize as an empty `Vec::new()` (never `NULL` deserialization failure).
- **Maximum Nesting Depth:** Compiler **MUST** support nested `.with()` / `.with_filtered()` up to 3 levels deep (`Level1 -> Level2 -> Level3`).

## Specifications

### Dialect JSON Aggregation Compilation
| Relation Cardinality | SQLite Compilation | PostgreSQL Compilation |
| :--- | :--- | :--- |
| `Many<Child>` | `COALESCE((SELECT json_group_array(json_object('col1', c.col1, ...)) FROM (SELECT ... FROM child WHERE child.fk = parent.pk ...)), '[]')` | `COALESCE((SELECT json_agg(json_build_object('col1', c.col1, ...)) FROM (SELECT ... FROM child WHERE child.fk = parent.pk ...)), '[]'::json)` |
| `One<Child>` | `(SELECT json_object('col1', c.col1, ...) FROM child WHERE child.fk = parent.pk LIMIT 1)` | `(SELECT json_build_object('col1', c.col1, ...) FROM child WHERE child.fk = parent.pk LIMIT 1)` |

### Relational Builder Options
| Method | Scope | Behavior |
| :--- | :--- | :--- |
| `.where_clause(expr)` | Root & Child | Filters rows at the respective nesting level |
| `.order_by(col, dir)` | Root & Child | Orders rows inside the correlated subquery |
| `.limit(n)` / `.offset(n)` | Root & Child | Applies pagination per parent row in child subqueries |
| `.columns(exclude!(...))` | Root & Child | Omits specified columns from `json_object` / `SELECT` list |
| `.with(rel)` | Root & Child | Eagerly loads relation with default options |
| `.with_filtered(rel, fn)` | Root & Child | Eagerly loads relation with scoped `where`/`order_by`/`limit`/`columns` |

## Edge Cases & Error Matrix
| Edge Case | Expected Behavior |
| :--- | :--- |
| Parent has 0 child rows (`Many<Child>`) | `COALESCE(..., '[]')` returns empty JSON array -> `vec![]` |
| Nullable foreign key is `NULL` (`One<Option<Parent>>`) | Subquery returns SQL `NULL` -> deserializes to `None` |
| `.find_first()` matches 0 root rows | Returns `Ok(None)` |
| Child `.limit(5)` with multiple parent rows | Wraps child subquery in `FROM (SELECT ... WHERE fk = parent.pk LIMIT 5)` so limit applies **per parent**, not globally |

## Expected Usage
```rust
use asterdb_orm::relations;
use asterdb_orm::prelude::*;

relations! {
    Users => {
        posts: Many<Posts>(Users::id => Posts::author_id),
    },
    Posts => {
        author: One<Users>(Posts::author_id => Users::id),
    }
}

// Single SQL query fetching users (excluding age) + top 5 filtered posts per user
let users_with_posts = db
    .query()
    .users()
    .find_many()
    .columns(exclude!(users.age))
    .where_clause(like(users.email, "%@example.com"))
    .with_filtered(users::posts, |q| {
        q.order_by(posts.id, Direction::Desc).limit(5)
    })
    .fetch_all(&db)
    .await?;
```

## Progress & Verification Checklist
- [x] **1. Relational Macro & Compiler Implementation**
  - [x] Implement `relations!` proc-macro generating `One<T>` and `Many<T>` descriptors and nested result structs.
  - [x] Implement single-query JSON aggregation compiler for SQLite and PostgreSQL (up to 3 nesting levels).
  - [x] Implement `exclude!` / `include!` projection and `.with_filtered(...)`.
- [x] **2. Comprehensive Unit Tests (`tests/unit/core_ast_test.rs`)**
  - [x] **Single-Statement Assertion:** Verify generated SQL for 3-level nested query contains only 1 top-level `SELECT`.
  - [x] **Dialect Functions & Exclusion:** Verify `json_group_array` vs `json_agg` output and verify excluded columns are omitted from `json_object` keys.
- [x] **3. Integration & `trybuild` Compile-Fail Tests (`tests/integration_sqlite/relational_query_test.rs` & `tests/compile_fail/`)**
  - [x] **Integration (Query Counter = 1):** Attach atomic query counter to `QueryExecutor` and assert `query_count == 1` for 3-level nested `find_many`.
  - [x] **Integration (Edge Cases):** Test 0-child `Many` (`vec![]`), `NULL` `One` (`None`), per-parent child `.limit(2)`, and `.find_first()` returning `None`.
  - [x] **Compile-Fail (`trybuild`):** Mismatched PK/FK types in `relations!` or attaching a relation belonging to another table fails compilation.
