# Decision log

Newest first. Each entry records what was decided, the alternatives, and why.

## 2026-12-31: Claim order follows user priorities, computed outside the state machine

**Decision.** Each task has an integer `priority`. Claims take the highest priority first, ties to the lowest task id. In milestone 3, priority will come from embedding similarity between task descriptions and the user's stated preferences (for example "small bug fixes before large features").

**Why outside the state machine.** Embedding models need IO and produce floating-point scores that can differ slightly across machines. If each Raft replica ranked tasks itself, replicas could pick different tasks and diverge. Ranking runs once outside `baton-core`, and the result is recorded through a command as an integer that every replica applies identically. Priority never affects safety, only which free task is chosen.

## 2026-12-31: One task per agent; subagents share the parent's lease

**Decision.** An agent may hold at most one valid lease. An agent may run its own subagents, which write using the parent's fence.

**Why.** Prevents hoarding and keeps benchmarks easy to reason about. Fences are checked, not caller identity, so subagents work without extra machinery, and they become stale together with the parent if the task is reclaimed.

## 2026-12-31: Strict lease expiry

**Decision.** After `expires_at`, writes are rejected with `LeaseExpired` even if nobody reclaimed the task.

**Alternative.** Accept the write if no one else has claimed it. Rejected because it blurs who owns the task, which is where subtle bugs start. The agent should have stopped writing at 75% of the TTL anyway.

## 2026-12-31: Blocking releases the lease and bumps the fence

**Decision.** When the holder of task X adds a prerequisite with `blocks = X`, its lease on X is released and X's fence is bumped.

**Alternative.** Keep the lease while waiting. Rejected because the agent would heartbeat while idle and hold the task for the whole time the prerequisite is worked on. Without the fence bump, the old holder could still complete a blocked task.

## 2026-12-31: No clock synchronization between agents and server

**Decision.** Agents and server share only durations, each measured on its own monotonic clock.

**Why.** Clock sync (NTP style) is only accurate to within half a round trip, which varies. Durations work across machines whose clock readings are unrelated, the 75% cutoff absorbs drift and network delay, and fencing catches anything timing misses.

## 2026-12-30: SQLite and openraft instead of MongoDB

**Decision.** SQLite for storage, openraft for replication.

**Alternative.** MongoDB replica sets provide replication and failover out of the box.

**Why not MongoDB.**
- It outsources consensus, which is one of Baton's differentiators.
- A separate database process cannot run under deterministic simulation.
- It offers only wall-clock time, while lease expiry must use a monotonic clock.
- It has no hook for the new-leader lease wait.
- It requires a running replica set, while competitors are local-first tools.

MongoDB may still appear in the benchmark as a comparison adapter.

## 2026-12-30: Workspace split into crates

**Decision.** Separate crates for core logic, storage, server, and later Raft, simulation, benchmark, and dashboard.

**Why.** A crate can only use dependencies listed in its own `Cargo.toml`, so keeping `baton-core` free of IO libraries is checked by the compiler. The simulator and Raft layer can reuse `baton-core` without the server.
