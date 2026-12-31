# Leases and fencing

All of these rules live in one file, `crates/baton-core/src/lease.rs`. Changes to that file are reviewed by hand.

## The two mechanisms

- **Leases are for liveness.** They make sure a dead agent's task comes back. An agent holds a task only as long as it keeps heartbeating.
- **Fences are for safety.** They make sure a confused agent (frozen, partitioned, or simply slow) can never overwrite newer work. Time-based reasoning can be wrong in edge cases; the fence check compares a stored counter and cannot be.

## Lease lifecycle

| Setting | Default | Notes |
| --- | --- | --- |
| TTL | 60s | How long a claim or heartbeat extends the lease |
| Heartbeat interval | TTL / 3 (20s) | Two heartbeats can be lost before the lease runs out |
| Agent write cutoff | 75% of TTL (45s) | Measured by the agent on its own clock, from when it sent its last successful heartbeat |

Example:

1. Agent claims at t=0. Lease expires at 60s.
2. Heartbeat at t=20 moves expiry to 80s. Heartbeat at t=40 moves it to 100s.
3. Agent dies at t=45. No more heartbeats. At 100s the task is claimable again (invariant 3).

The heartbeat interval is advice to the agent, not a rule the server enforces. The server only checks `expires_at`. A late heartbeat is fine as long as it lands before expiry.

**Expiry is lazy.** No background job clears expired leases. An expired lease simply stops counting when the claim condition is evaluated. At exactly `expires_at`, a lease counts as expired.

**Expiry is strict.** Once a lease has expired, every write from its holder is rejected with `LeaseExpired`, even if nobody has reclaimed the task. The agent should have stopped at the 75% cutoff; it can claim again.

## Fencing

Every task has a `fence` counter, starting at 0. It increases by one:

- on every successful claim (the first claim hands out fence 1), and
- when the holder blocks the task (see below).

Every write (`heartbeat`, `checkpoint`, `complete`, `add_task` with `blocks`) carries the fence the agent received. If it does not match the task's current fence, the write is rejected with `StaleFence`. The mismatched fence is never "fixed up".

Example of a zombie agent:

1. Agent A claims task 1 and gets fence 1.
2. A freezes for two minutes. Its lease expires.
3. Agent B claims task 1 and gets fence 2.
4. A wakes up and tries to complete with fence 1. Rejected: `StaleFence { sent: 1, current: 2 }` (invariant 2).

Fence and time arithmetic is checked. If a value would overflow `u64`, the operation returns `Error::Overflow` and leaves the task unchanged, rather than wrapping around to a value that could match an old fence.

## Write checks

Every write goes through `check_writable`, which runs three checks in this order:

1. **Wrong fence:** `StaleFence`. Someone else claimed the task since. This comes first so a zombie always gets the clearest signal to stop.
2. **Task done:** `AlreadyDone`. A completion that succeeded but whose reply was lost, then retried, lands here.
3. **Lease expired:** `LeaseExpired`.

The check uses the fence, not the caller's identity. This lets an agent run subagents (for example through the Claude Agent SDK) that write using the parent's fence. The parent must keep heartbeating while its subagents work; if it stops and the task is reclaimed, the parent and all its subagents become stale together.

## Claiming

`claim` runs as one atomic step:

1. If the agent already holds a valid lease on an open task, return "none available". **One task per agent.**
2. Among claimable tasks, pick the one with the highest `priority`, ties going to the lowest task id.
3. Bump its fence and grant the lease. The grant includes the fence, TTL, heartbeat interval, expiry, and the last checkpoint note.

A task is claimable when all of these hold:

- it is open (not done),
- nobody holds a valid lease on it, and
- every task in its `blocked_by` set is done. A blocker id with no matching task counts as not done, so a task is never released early by a missing record (invariant 5).

## Blocking

`add_task` with `blocks` lets an agent declare that its current task needs a prerequisite first. Example: agent A holds task 7 and adds task 12 with `blocks = task 7`.

1. Task 12 is created and added to task 7's `blocked_by` set.
2. A's lease on task 7 is released and task 7's fence is bumped, so any later write from A on task 7 fails with `StaleFence`. Without the fence bump, A could still complete task 7 while it is blocked.
3. Task 12 is claimable by any agent, including A.
4. Task 7 is not claimable while task 12 is open.
5. Once task 12 is done, task 7 is claimable again, and the next claimer receives the last checkpoint note. Agents should checkpoint before blocking so no progress is lost.

Nothing runs to "unblock" task 7. The claim check sees that all its blockers are done. A task can have several blockers and waits for all of them.

Status: the lease rule for step 2 (`release_for_block`) is implemented. Wiring the whole flow into `add_task` comes with the state machine.

## Not yet implemented

- **New-leader wait (milestone 4).** A newly elected leader treats every existing lease as expiring at its election time plus the TTL, because it cannot compare expiry times measured on the previous leader's monotonic clock.
