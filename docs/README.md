# Baton documentation

Baton is a fault-tolerant task coordination service for AI agent swarms. Agents claim tasks from a shared backlog using time-limited leases, heartbeat while they work, and lose the claim automatically if they die. Fencing tokens stop a stale agent from overwriting newer work.

These docs are a running record. They are updated as each milestone lands.

| Document | What it covers |
| --- | --- |
| [design.md](design.md) | Architecture, crate layout, and how determinism is kept |
| [leases-and-fencing.md](leases-and-fencing.md) | The lease, heartbeat, fence, and blocking rules, and which invariant each protects |
| [decisions.md](decisions.md) | Log of design decisions and the reasoning behind them |
| [progress.md](progress.md) | Milestone status and what has been built so far |

## Safety invariants

Everything in Baton is built to keep these true under every fault:

1. No two agents hold a valid lease on the same task at the same time.
2. No write with a stale fence value is ever applied.
3. Every task held by a dead agent becomes claimable within one lease period after the cluster is healthy.
4. A committed completion is never lost, even across leader changes.
5. No blocked task is claimable while its dependencies are open.
