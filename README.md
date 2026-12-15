# Aster DB (`asterdb`)

A dialect-first, compile-time type-safe SQL query builder (`asterdb-orm`) and snapshot-based migration toolkit (`asterdb-kit`) for Rust, inspired by **Drizzle ORM & Drizzle Kit**.

## Workspace Crates
- `crates/asterdb-core`: Dialect traits, SQL AST compiler, deterministic snapshot model, diff engine, and error types.
- `crates/asterdb-macros`: Procedural macros (`#[table]`, `#[pg_enum]`, `relations!`, `sql!`).
- `crates/asterdb-orm`: Public ORM library (`sqlite` and `pg` dialects, DML builders, relational query API).
- `crates/asterdb-kit`: CLI migration tool (`init`, `generate`, `migrate`, `push`, `pull`, `check`, `export`, `up`).

## Specification Architecture
- [`AGENTS.md`](./AGENTS.md) — Execution rules, Rust safety invariants, and mandatory test loop for AI Agents.
- [`PLAN.md`](./PLAN.md) — Sequential task roadmap across Phases 1–4.
- [`docs/PRD.md`](./docs/PRD.md) — Product requirements, feature scope, and Definition of Done.
- [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md) — Cargo workspace topology, dependency DAG, and compiler designs.
- `docs/specs/` — Granular behavioral contracts and verification checklists (`01` through `09`).

## Starting Autonomous Execution
Point your AI coding agent (Claude Code, Cursor, Windsurf, or Gemini CLI) to this workspace with:
> *"Read `AGENTS.md`, `docs/PRD.md`, and `docs/ARCHITECTURE.md`, then execute `PLAN.md` sequentially starting from Task 1.1."*
