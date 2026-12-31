# Progress

Updated as work lands. A milestone is only marked done when its exit criterion is met.

| # | Milestone | Exit criterion | Status |
| --- | --- | --- | --- |
| 1 | Single-node core | Two real agents work one backlog with zero duplicates | In progress |
| 2 | Benchmark harness | Baseline numbers for every competitor plus single-node Baton | Not started |
| 3 | Agent features | Checkpoint handoff, duplicate detection, dependencies with cycle detection | Not started |
| 4 | Raft cluster | Survives killing a node | Not started |
| 5 | Deterministic simulation | Catches a planted bug | Not started |
| 6 | Launch | Demo, README, results write-up | Not started |

## Milestone 1: Single-node core

| Step | Status |
| --- | --- |
| Workspace and crates | Done |
| Core types: ids, fence, monotonic time, task, commands, errors | Done |
| Lease and fence rules (`lease.rs`) | Done |
| State machine `apply(command)` | Next |
| Property tests for invariants 1 and 2 | Planned |
| SQLite store | Planned |
| Server: single writer, HTTP, MCP tools | Planned |
| Fake agents, then two real agents (exit criterion) | Planned |

### Done so far

**Workspace.** Three crates (`baton-core`, `baton-store`, `baton-server`). Workspace lints deny `unwrap`/`expect` outside tests and forbid `unsafe`.

**Core types** (`baton-core`):
- `TaskId`, `AgentId`, `Fence`, `MonoTime`: single-field wrapper types so the compiler rejects mixing them up.
- `Task`: description, status, priority, fence, lease, last checkpoint, result, blockers.
- `Lease`: holder, expiry, TTL, heartbeat interval.
- `Command`: one variant per MCP tool, each carrying `now`.
- `Response` and `ClaimGrant`.
- `Error`: `TaskNotFound`, `StaleFence`, `LeaseExpired`, `AlreadyDone`, `Duplicate`, `Cycle`, `Overflow`.

**Lease rules** (`lease.rs`): `claim`, `check_writable`, `renew`, `release_for_block`, `is_held`, `is_claimable`. See [leases-and-fencing.md](leases-and-fencing.md).

**Tests:** 27 passing, covering the claim and expiry boundaries, zombie takeover, one task per agent, priority order, blocking, write-check order, heartbeat renewal, and overflow.
