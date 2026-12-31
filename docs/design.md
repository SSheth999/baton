# Design

## Overview

Baton has one source of truth: a state machine that takes commands (claim, heartbeat, checkpoint, complete, add task) and applies them one at a time. In single-node mode the server applies commands directly and persists the result to SQLite. In cluster mode (milestone 4) commands become entries in a Raft log, and every node applies the same entries in the same order.

```
agents ──MCP/HTTP──> baton-server ──Command──> state machine (baton-core)
                                                     │
                              single node: SQLite (baton-store)
                              cluster:     openraft log + snapshots (baton-raft)
```

## Crate layout

| Crate | Role | Status |
| --- | --- | --- |
| `baton-core` | Task model, commands, errors, lease and fence rules. Pure and deterministic. | In progress |
| `baton-store` | SQLite persistence for single-node mode | Placeholder |
| `baton-server` | HTTP (axum) and MCP (rmcp) endpoints | Placeholder |
| `baton-raft` | openraft state machine, log storage, snapshots | Milestone 4 |
| `baton-sim` | Deterministic simulation and fault injection | Milestone 5 |
| `baton-bench` | Benchmark harness and competitor adapters | Milestone 2 |
| `baton-tui` | Live dashboard | Milestone 2 |

The crates are split so the compiler helps enforce the rules. `baton-core` lists only `serde` and `thiserror` as dependencies, so it cannot pull in an async runtime, a database, or a network library by accident.

## Determinism

`baton-core` must give the same output for the same input, every time, on every machine. The simulator replays runs from a seed, and Raft replicas must agree on state, so both depend on this.

Rules for `baton-core`:

- **No clock reads.** Each `Command` carries `now`, a `MonoTime` stamped once by the server (the leader, in cluster mode) before the command is applied. If replicas read their own clocks while applying, they could disagree about which leases had expired and their states would diverge.
- **No randomness, no IO.** No `rand`, no filesystem, no network, no `tokio::time`.
- **Ordered collections.** Tasks are kept in a `BTreeMap` and blockers in a `BTreeSet`, so iteration order is always the same. A `HashMap` iterates in an unpredictable order.
- **Integers, not floats, for ordering.** Task priority is a `u32`. Embedding-based ranking (milestone 3) runs outside the state machine and records its result as an integer, because floating-point results can differ slightly across machines.

## Time

All lease timing uses monotonic clocks, which never jump backwards the way wall-clock time can when NTP corrects it.

Each machine has its own monotonic clock with its own arbitrary zero point, so readings from two machines cannot be compared. Baton never compares them. The server and agents share only durations ("your lease lasts 60 seconds"), and each side measures that duration on its own clock. This is safe as long as clocks tick at roughly the same rate; real drift is tiny and the safety margin covers it. If timing assumptions ever fail anyway, fencing still blocks stale writes. See [leases-and-fencing.md](leases-and-fencing.md).

## Atomic claims

Claiming must be a single atomic compare-and-set: check that the task is free and take it, with nothing able to run in between.

- **Single node:** every command goes through one writer. In Rust, changing the state requires `&mut` (exclusive) access, which the compiler allows only one holder of at a time.
- **Cluster:** the Raft log puts every command in a single total order, so the same guarantee holds on every replica.

## Code conventions

- No `unwrap()` or `expect()` outside tests. Enforced by clippy lints in the workspace `Cargo.toml`.
- No `unsafe` code. Enforced by a workspace lint.
- Errors are returned as values (`Result<T, Error>`), defined with `thiserror`.
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` must pass before any change is considered done.
