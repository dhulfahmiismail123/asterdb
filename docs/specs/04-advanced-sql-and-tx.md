# SPEC 04: Raw SQL Escape Hatch, Aggregations, CTEs & Transactions (`asterdb-orm`)

## Requirements
- Provide `sql!(...)` macro for embedding custom SQL fragments while binding interpolated Rust values as safe parameters.
- Support SQL aggregate functions (`count`, `sum`, `avg`, `min`, `max`), `GROUP BY`, and `HAVING`.
- Support Common Table Expressions (`WITH` / CTE) and `IN (SELECT ...)` / `EXISTS (SELECT ...)` subqueries.
- Support query pre-compilation via `.prepare()` to reuse compiled SQL strings across repeated executions.
- Provide ACID database transactions (`db.transaction(...)`) with automatic commit on `Ok` and rollback on `Err`.

## Invariants & Constraints
- **`sql!` Parameterization:** Any `{expr}` inside `sql!(...)` that is not a `Column<T, V>` identifier **MUST** be compiled into a positional bind parameter (`?N` / `$N`)—never concatenated as raw SQL text.
- **Transaction Atomicity:** If a `db.transaction(|tx| ...)` closure returns `Err(e)` or panics, all queries executed on `tx` **MUST** be rolled back before returning `Err(e)`.
- **Clause Ordering:** `.having()` **MUST** only be callable after `.group_by()` is invoked on `SelectBuilder`.

## Specifications

### Advanced Query APIs
| Feature | Rust Syntax | Compiled SQL Output |
| :--- | :--- | :--- |
| **Raw Fragment** | `sql!(lower({users.email})).as_type::<String>()` | `lower(users.email)` |
| **Parameterized Raw** | `sql!({users.age} + {offset_val})` | `users.age + ?1` |
| **Aggregates** | `count(users.id)`, `count_all()`, `sum(col)`, `avg(col)`, `min(col)`, `max(col)` | `COUNT(users.id)`, `COUNT(*)`, etc. |
| **Grouping** | `.group_by(users.age).having(gt(count_all(), 5))` | `GROUP BY users.age HAVING COUNT(*) > ?1` |
| **CTE (`WITH`)** | `let cte = db.cte("adults", subq); db.with_cte(&cte).select(...)` | `WITH adults AS (SELECT ...) SELECT ...` |
| **Subquery Filter** | `in_subquery(users.id, subq)` / `exists(subq)` | `users.id IN (SELECT ...)` / `EXISTS (...)` |
| **Prepared Query** | `let stmt = db.select(...).prepare(); stmt.fetch_all(&db).await` | Caches `CompiledQuery` SQL template |
| **Transaction** | `db.transaction(\|tx\| async move { ... }).await` | `BEGIN` ... `COMMIT` / `ROLLBACK` |

## Edge Cases & Error Matrix
| Edge Case | Expected Behavior |
| :--- | :--- |
| Malicious string `"'; DROP TABLE users; --"` inside `sql!({val})` | Safely bound as `SqlValue::Text` parameter; zero SQL injection |
| `sum()` / `avg()` on 0 matching rows | Returns `Option<T>::None` (handles SQL `NULL` aggregate result safely) |
| Multiple CTEs chained (`.with_cte(&c1).with_cte(&c2)`) | Emits `WITH c1 AS (...), c2 AS (...)` with sequential parameter indices across all CTEs and outer query |
| Error returned inside `db.transaction(...)` | Executes `ROLLBACK` and propagates original `asterdb_orm::Error` |

## Expected Usage
```rust
use asterdb_orm::prelude::*;

// 1. Raw sql! escape hatch + Aggregations + GROUP BY / HAVING
let min_posts = 2_i64;
let active_authors: Vec<(Uuid, i64)> = db
    .select((posts.author_id, count_all()))
    .from(posts)
    .group_by(posts.author_id)
    .having(sql!(count(*) >= {min_posts}))
    .fetch_all(&db)
    .await?;

// 2. CTE (WITH clause)
let adult_users = db.cte(
    "adult_users",
    db.select(all()).from(users).where_clause(gte(users.age, 18)),
);
let adult_names: Vec<(String,)> = db
    .with_cte(&adult_users)
    .select((users.name,))
    .from(users)
    .fetch_all(&db)
    .await?;

// 3. ACID Transaction
db.transaction(|tx| async move {
    tx.update(users)
        .set(users.age, 30)
        .where_clause(eq(users.email, "alice@example.com".into()))
        .execute(&tx)
        .await?;
    Ok::<_, asterdb_orm::Error>(())
})
.await?;
```

## Progress & Verification Checklist
- [x] **1. Advanced SQL & Transaction Implementation**
  - [x] Implement `sql!` proc-macro, aggregate helpers, `.group_by()`, `.having()`, `db.cte()`, `in_subquery`, `exists`, `.prepare()`, and `db.transaction()`.
- [x] **2. Comprehensive Unit Tests (`tests/unit/core_ast_test.rs`)**
  - [x] **`sql!` Safety:** Assert malicious string interpolation compiles to positional bind parameter.
  - [x] **Aggregates & CTEs:** Test `count`, `count_all`, `sum`, `avg`, `min`, `max`, `.group_by()`, `.having()`, chained CTEs, and parameter numbering continuity.
- [x] **3. Integration & `trybuild` Compile-Fail Tests (`tests/integration_sqlite/advanced_sql_tx_test.rs` & `tests/compile_fail/`)**
  - [x] **Integration (Prepared & Aggregates):** Execute `.prepare()` 10 times; verify `sum()` on empty table returns `None`.
  - [x] **Integration (Transactions):** Verify commit persistence and rollback upon `Err` across multi-table writes.
  - [x] **Compile-Fail (`trybuild`):** Calling `.having()` without `.group_by()` or type mismatch in `in_subquery(users.id, text_subquery)` fails compilation.
