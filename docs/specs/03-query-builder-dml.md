# SPEC 03: Type-Safe SQL Query Builder (`asterdb-orm`)

## Requirements
- Provide 1:1 SQL builder APIs: `select`, `insert`, `update`, `delete`, `inner_join`, `left_join`.
- Enforce compile-time column/value type equality on all filter expressions and `SET` clauses.
- Support full row selection (`select(all())`) and tuple column projection (`select((t.col1, t.col2))`).
- Support `INSERT` conflict handling (`on_conflict_do_nothing`, `on_conflict_do_update`) and `RETURNING`.
- Execute compiled queries via `sqlx` driver adapters (`fetch_all`, `fetch_one`, `fetch_optional`, `execute`).

## Invariants & Constraints
- **Zero SQL Injection:** Every user-provided value **MUST** be compiled into `CompiledQuery.params` and referenced via positional placeholders—never interpolated into SQL strings.
- **Collision-Free Join Projection:** Tuple projections (`select((users.id, posts.id))`) **MUST** assign deterministic positional column aliases (`AS __c0, AS __c1, ...`) in generated SQL and decode by column index (`row.try_get(0)`, `row.try_get(1)`) to prevent duplicate column name collisions across joined tables.
- **Table Scope Safety:** Columns used in `.where_clause()`, `.order_by()`, or `.select()` **MUST** belong to the `FROM` table or an explicitly joined table.
- **Type-Safe `LEFT JOIN`:** Columns projected from a `left_join` right-hand table **MUST** deserialize as `Option<T>` to prevent runtime null-deserialization panics.

## Specifications

### Filter & Join Expressions (`asterdb_orm::expr::*`)
| Function | Type Signature | Compiled SQL |
| :--- | :--- | :--- |
| `eq(col, val)` | `(Column<T, V>, V) -> Expr<T>` | `t.col = ?1` |
| `ne(col, val)` | `(Column<T, V>, V) -> Expr<T>` | `t.col != ?1` |
| `gt(col, val)` / `gte` | `(Column<T, V>, V) -> Expr<T>` | `t.col > ?1` / `>= ?1` |
| `lt(col, val)` / `lte` | `(Column<T, V>, V) -> Expr<T>` | `t.col < ?1` / `<= ?1` |
| `is_null(col)` / `is_not_null` | `(Column<T, Option<V>>) -> Expr<T>` | `t.col IS NULL` / `IS NOT NULL` |
| `in_array(col, vals)` | `(Column<T, V>, Vec<V>) -> Expr<T>` | `t.col IN (?1, ?2, ...)` |
| `like(col, pat)` | `(Column<T, String>, &str) -> Expr<T>` | `t.col LIKE ?1` |
| `and(a, b)` / `or(a, b)` | `(Expr<T>, Expr<T>) -> Expr<T>` | `(a AND b)` / `(a OR b)` |
| `not(a)` | `(Expr<T>) -> Expr<T>` | `NOT (a)` |
| `on_eq(c1, c2)` | `(Column<T1, V>, Column<T2, V>) -> JoinOn` | `t1.c1 = t2.c2` |

### DML Builder State Transitions
| Builder | Entry | Allowed Transitions | Terminal Execution |
| :--- | :--- | :--- | :--- |
| **Select** | `db.select(proj).from(t)` | `.inner_join()`, `.left_join()`, `.where_clause()`, `.order_by()`, `.limit()`, `.offset()` | `.fetch_all()`, `.fetch_one()`, `.fetch_optional()` |
| **Insert** | `db.insert(t).values(v)` | `.values_many()`, `.on_conflict_do_nothing()`, `.on_conflict_do_update()`, `.returning()` | `.execute()`, `.fetch_one()`, `.fetch_all()` |
| **Update** | `db.update(t).set(c, v)` | `.set()`, `.where_clause()`, `.returning()` | `.execute()`, `.fetch_one()`, `.fetch_all()` |
| **Delete** | `db.delete(t)` | `.where_clause()`, `.returning()` | `.execute()`, `.fetch_one()`, `.fetch_all()` |

## Edge Cases & Error Matrix
| Edge Case | Expected Behavior |
| :--- | :--- |
| `in_array(col, vec![])` (empty vector) | Compile to `1 = 0` (always-false predicate) instead of invalid SQL `col IN ()` |
| `.values_many(vec![])` (empty batch insert) | No-op returning `Ok(0)` / `Ok(vec![])` without executing invalid `INSERT ... VALUES` |
| `select((users.id, posts.id))` with duplicate column names | Aliased as `users.id AS __c0, posts.id AS __c1` and decoded by index without collision |
| `.fetch_one()` matches 0 rows | Return `Err(Error::RowNotFound)` |
| `.fetch_optional()` matches 0 rows | Return `Ok(None)` |

## Expected Usage
```rust
use asterdb_orm::prelude::*;

// 1. Insert with upsert and returning
let user: Users = db
    .insert(users)
    .values(NewUsers {
        name: "Alice".into(),
        email: "alice@example.com".into(),
        age: Some(28),
        nickname: None,
        profile: None,
    })
    .on_conflict_do_update(users.email, set!(users.name => "Alice B.".into()))
    .returning()
    .fetch_one(&db)
    .await?;

// 2. Projection + Join + Compound Filter
let rows: Vec<(Uuid, i64, String)> = db
    .select((users.id, posts.id, posts.title))
    .from(users)
    .inner_join(posts, on_eq(users.id, posts.author_id))
    .where_clause(and(gte(users.age, 18), like(posts.title, "%Rust%")))
    .order_by(posts.id, Direction::Desc)
    .limit(10)
    .offset(0)
    .fetch_all(&db)
    .await?;
```

## Progress & Verification Checklist
- [ ] **1. Expression & DML Builder Implementation**
  - [ ] Implement `Expr<T>` and all comparison, logical, null, array, and pattern operators.
  - [ ] Implement `SelectBuilder` (indexed positional tuple projections up to 16 columns), `InsertBuilder`, `UpdateBuilder`, and `DeleteBuilder`.
- [ ] **2. Comprehensive Unit Tests (`tests/unit/core_ast_test.rs`)**
  - [ ] **Operator Matrix:** Test all filter operators and nested `and`/`or`/`not` combinations asserting SQL and parameter ordering.
  - [ ] **Empty Collection Edge Cases:** Verify `in_array(col, vec![])` compiles to `1 = 0` and `values_many(vec![])` safely no-ops.
  - [ ] **Joins & Upserts:** Test `inner_join`, `left_join`, `on_conflict_do_nothing`, `on_conflict_do_update`, and `.returning()` in SQLite and PG.
- [ ] **3. Integration & `trybuild` Compile-Fail Tests (`tests/integration_sqlite/crud_and_joins_test.rs` & `tests/compile_fail/`)**
  - [ ] **Integration (SQLite `:memory:`):** Full CRUD, bulk insert (100 rows), upsert conflict resolution, `JOIN` with identical column names (`users.id` + `posts.id`), `LEFT JOIN` null handling, `fetch_one` vs `fetch_optional`.
  - [ ] **Compile-Fail (`trybuild`):** Type mismatch in `eq`/`gt`/`.set()`, `is_null` on non-`Option<T>`, `on_eq` type mismatch, and referencing unjoined table columns fail compilation.
