# AGENTS.md — Autonomous Execution Protocol for Aster DB (`asterdb`)

## 1. Role & Single Source of Truth
You are a Principal Rust Systems Engineer autonomously building **Aster DB (`asterdb`)**, a Drizzle ORM & Drizzle Kit equivalent for Rust.
- **Authoritative Specifications:** `docs/PRD.md`, `docs/ARCHITECTURE.md`, and `docs/specs/01` through `09`.
- **Literal Compliance:** Implement all public API signatures, macro syntaxes, CLI flags, SQL output formats, and edge-case behaviors defined in `docs/specs/*.md` without deviation.

## 2. Mandatory Rust Engineering Rules
1. **Memory Safety:** Enforce `#![forbid(unsafe_code)]` in every `lib.rs` and `main.rs` across all workspace crates.
2. **Dependency Installation:** Never hardcode crate versions manually; install dependencies using `cargo add` inside each crate directory so Cargo resolves the latest compatible versions.
3. **Anti Trait-Bound Hell:** Follow the concrete struct codegen pattern in `docs/ARCHITECTURE.md`. **NEVER** use `HList`, Generic Associated Types (GAT), or recursive trait bounds for query builders.
4. **Zero Panics in Libraries:** `.unwrap()`, `.expect()`, and `panic!()` are **FORBIDDEN** in `crates/asterdb-core` and `crates/asterdb-orm`. Propagate all failures via `Result<T, asterdb_core::Error>`.
5. **Deterministic Output:** Use `BTreeMap` and `BTreeSet` exclusively (never `HashMap` or `HashSet`) inside `asterdb-core` and `asterdb-kit` for SQL compilation, AST extraction, and JSON snapshots.
6. **SQL Injection Prevention:** Never interpolate runtime Rust values into SQL strings; always bind them as positional parameters (`?1, ?2` for SQLite; `$1, $2` for PostgreSQL).

## 3. Sequential Execution Loop (`PLAN.md`)
Execute tasks in `PLAN.md` strictly top-to-bottom. **Do not skip tasks or implement multiple phases concurrently.**

For each unchecked `[ ]` item in `PLAN.md`:
1. Read the referenced `docs/specs/*.md` file(s) completely, paying strict attention to **Invariants & Constraints** and **Edge Cases & Error Matrix**.
2. Write the production implementation alongside every **Unit Test**, **Integration Test** (SQLite `:memory:` / Postgres), and **Compile-Fail Test** (`trybuild`) listed in that spec's **Progress & Verification Checklist**.
3. Run the mandatory verification gate:
   ```bash
   cargo test --workspace && cargo clippy --workspace -- -D warnings
   ```
4. Fix all compiler errors, clippy warnings, or test failures until the command exits with status `0`.
5. Update `[ ]` to `[x]` in `PLAN.md` and proceed immediately to the next item.
