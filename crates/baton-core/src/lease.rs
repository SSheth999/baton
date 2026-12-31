//! Every lease and fence rule, in one place.
//!
//! This file is human-reviewed. Each function is pure: it reads or changes
//! only the tasks passed in, and takes `now` as an argument instead of reading
//! a clock.
//!
//! How the rules map to the safety invariants:
//! - Invariant 1 (one holder per task): [`claim`] only grants a task that
//!   [`is_claimable`], and it runs as one uninterruptible step.
//! - Invariant 2 (no stale writes): every write goes through
//!   [`check_writable`], which rejects any fence but the current one. Each
//!   grant and each block bumps the fence, making older holders stale.
//! - Invariant 3 (dead agents' tasks come back): leases expire lazily. An
//!   expired lease simply makes [`is_held`] false.
//! - Invariant 5 (blocked tasks wait): [`is_claimable`] requires every
//!   blocker to be done.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::command::ClaimGrant;
use crate::error::Error;
use crate::task::{Lease, Task, TaskStatus};
use crate::types::{AgentId, Fence, MonoTime, TaskId};

/// Lease length when none is configured.
pub const DEFAULT_TTL: Duration = Duration::from_secs(60);

/// How often a holder should heartbeat: a third of the TTL, so two
/// heartbeats can be lost before the lease runs out.
pub fn heartbeat_interval(ttl: Duration) -> Duration {
    ttl / 3
}

/// True if the task has a lease that has not expired yet.
///
/// At exactly `expires_at` the lease counts as expired.
pub fn is_held(task: &Task, now: MonoTime) -> bool {
    task.lease
        .as_ref()
        .is_some_and(|lease| now < lease.expires_at)
}

/// True if an agent may claim this task right now: it is open, nobody holds
/// a valid lease on it, and every task blocking it is done.
///
/// `is_done` looks up other tasks. A blocker it does not know counts as not
/// done, so a task is never released early by a missing record.
pub fn is_claimable(task: &Task, now: MonoTime, is_done: impl Fn(TaskId) -> bool) -> bool {
    task.status == TaskStatus::Open
        && !is_held(task, now)
        && task.blocked_by.iter().all(|&blocker| is_done(blocker))
}

/// The atomic claim: pick the best claimable task and lease it to `agent`.
///
/// Returns `Ok(None)` if nothing is claimable, or if `agent` already holds a
/// valid lease (one task per agent; its subagents share that lease).
///
/// Choice order: highest `priority`, then lowest task id.
///
/// This is atomic because it takes `&mut` on the whole task table: Rust
/// allows only one `&mut` at a time, so no other command can run between the
/// check and the grant.
pub fn claim(
    tasks: &mut BTreeMap<TaskId, Task>,
    agent: AgentId,
    now: MonoTime,
    ttl: Duration,
) -> Result<Option<ClaimGrant>, Error> {
    if holds_valid_lease(tasks, &agent, now) {
        return Ok(None);
    }
    let Some(task_id) = pick_claimable(tasks, now) else {
        return Ok(None);
    };
    let Some(task) = tasks.get_mut(&task_id) else {
        return Ok(None);
    };
    grant(task, agent, now, ttl).map(Some)
}

/// The single gate for every write (heartbeat, checkpoint, complete, block).
///
/// Checks run in this order, and the order matters:
/// 1. Wrong fence: `StaleFence`. Someone claimed the task since; stop.
/// 2. Task done: `AlreadyDone`. A retried completion lands here.
/// 3. Lease expired: `LeaseExpired`. Strict, even if nobody reclaimed it.
///
/// It checks the fence, not the caller's identity, so subagents writing with
/// their parent's fence are accepted.
pub fn check_writable(task: &Task, sent: Fence, now: MonoTime) -> Result<(), Error> {
    if sent != task.fence {
        return Err(Error::StaleFence {
            task_id: task.id,
            sent,
            current: task.fence,
        });
    }
    if task.status == TaskStatus::Done {
        return Err(Error::AlreadyDone(task.id));
    }
    if !is_held(task, now) {
        return Err(Error::LeaseExpired(task.id));
    }
    Ok(())
}

/// Heartbeat: extend the lease to `now + ttl`. Returns the new expiry.
pub fn renew(task: &mut Task, sent: Fence, now: MonoTime) -> Result<MonoTime, Error> {
    check_writable(task, sent, now)?;
    let task_id = task.id;
    let lease = task.lease.as_mut().ok_or(Error::LeaseExpired(task_id))?;
    let expires_at = add_duration(now, lease.ttl)?;
    lease.expires_at = expires_at;
    Ok(expires_at)
}

/// The holder gives the task up because it just became blocked.
///
/// Clears the lease and bumps the fence, so any later write from the old
/// holder fails with `StaleFence` (it cannot finish a blocked task).
pub fn release_for_block(task: &mut Task, sent: Fence, now: MonoTime) -> Result<(), Error> {
    check_writable(task, sent, now)?;
    task.fence = next_fence(task.fence)?;
    task.lease = None;
    Ok(())
}

/// True if `agent` holds a valid lease on any open task.
fn holds_valid_lease(tasks: &BTreeMap<TaskId, Task>, agent: &AgentId, now: MonoTime) -> bool {
    tasks.values().any(|task| {
        task.status == TaskStatus::Open
            && is_held(task, now)
            && task
                .lease
                .as_ref()
                .is_some_and(|lease| &lease.holder == agent)
    })
}

/// The claimable task with the highest priority, ties to the lowest id.
fn pick_claimable(tasks: &BTreeMap<TaskId, Task>, now: MonoTime) -> Option<TaskId> {
    let is_done = |id: TaskId| {
        tasks
            .get(&id)
            .is_some_and(|task| task.status == TaskStatus::Done)
    };
    tasks
        .values()
        .filter(|task| is_claimable(task, now, is_done))
        // Ids are unique, so this comparison never ties.
        .max_by(|a, b| a.priority.cmp(&b.priority).then(b.id.cmp(&a.id)))
        .map(|task| task.id)
}

/// Lease `task` to `agent` and bump its fence. The caller must have checked
/// that the task is claimable.
///
/// Everything that can fail is computed before the task is touched, so an
/// error leaves the task unchanged.
fn grant(
    task: &mut Task,
    agent: AgentId,
    now: MonoTime,
    ttl: Duration,
) -> Result<ClaimGrant, Error> {
    let fence = next_fence(task.fence)?;
    let expires_at = add_duration(now, ttl)?;
    let interval = heartbeat_interval(ttl);

    task.fence = fence;
    task.lease = Some(Lease {
        holder: agent,
        expires_at,
        ttl,
        heartbeat_interval: interval,
    });

    Ok(ClaimGrant {
        task_id: task.id,
        description: task.description.clone(),
        fence,
        ttl,
        heartbeat_interval: interval,
        expires_at,
        last_checkpoint: task.last_checkpoint.clone(),
    })
}

fn next_fence(fence: Fence) -> Result<Fence, Error> {
    fence.0.checked_add(1).map(Fence).ok_or(Error::Overflow)
}

fn add_duration(time: MonoTime, duration: Duration) -> Result<MonoTime, Error> {
    let millis = u64::try_from(duration.as_millis()).map_err(|_| Error::Overflow)?;
    time.0
        .checked_add(millis)
        .map(MonoTime)
        .ok_or(Error::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TTL: Duration = DEFAULT_TTL;
    const TTL_MS: u64 = 60_000;

    fn agent(name: &str) -> AgentId {
        AgentId(name.into())
    }

    fn backlog(count: u64) -> BTreeMap<TaskId, Task> {
        (1..=count)
            .map(|n| (TaskId(n), Task::new(TaskId(n), format!("task {n}"))))
            .collect()
    }

    fn claim_at(tasks: &mut BTreeMap<TaskId, Task>, who: &str, now: u64) -> Option<ClaimGrant> {
        claim(tasks, agent(who), MonoTime(now), TTL).unwrap()
    }

    // ---- claiming ----

    #[test]
    fn empty_backlog_has_nothing_to_claim() {
        let mut tasks = backlog(0);
        assert!(claim_at(&mut tasks, "a", 0).is_none());
    }

    #[test]
    fn first_claim_gets_fence_1_and_a_full_ttl() {
        let mut tasks = backlog(1);
        let grant = claim_at(&mut tasks, "a", 1_000).unwrap();
        assert_eq!(grant.task_id, TaskId(1));
        assert_eq!(grant.fence, Fence(1));
        assert_eq!(grant.expires_at, MonoTime(1_000 + TTL_MS));
        assert_eq!(grant.heartbeat_interval, Duration::from_secs(20));
    }

    #[test]
    fn held_task_cannot_be_claimed_by_another_agent() {
        let mut tasks = backlog(1);
        claim_at(&mut tasks, "a", 0).unwrap();
        assert!(claim_at(&mut tasks, "b", TTL_MS - 1).is_none());
    }

    #[test]
    fn expired_task_can_be_reclaimed_with_a_new_fence() {
        let mut tasks = backlog(1);
        claim_at(&mut tasks, "a", 0).unwrap();
        let grant = claim_at(&mut tasks, "b", TTL_MS).unwrap();
        assert_eq!(grant.fence, Fence(2));
    }

    #[test]
    fn an_agent_holds_at_most_one_task() {
        let mut tasks = backlog(2);
        claim_at(&mut tasks, "a", 0).unwrap();
        assert!(claim_at(&mut tasks, "a", 1).is_none());
        // Another agent still gets the second task.
        assert_eq!(claim_at(&mut tasks, "b", 1).unwrap().task_id, TaskId(2));
    }

    #[test]
    fn an_agent_whose_lease_expired_may_claim_again() {
        let mut tasks = backlog(2);
        claim_at(&mut tasks, "a", 0).unwrap();
        assert!(claim_at(&mut tasks, "a", TTL_MS).is_some());
    }

    #[test]
    fn done_tasks_are_never_claimable() {
        let mut tasks = backlog(1);
        tasks.get_mut(&TaskId(1)).unwrap().status = TaskStatus::Done;
        assert!(claim_at(&mut tasks, "a", 0).is_none());
    }

    #[test]
    fn grant_hands_over_the_last_checkpoint() {
        let mut tasks = backlog(1);
        tasks.get_mut(&TaskId(1)).unwrap().last_checkpoint = Some("halfway".into());
        let grant = claim_at(&mut tasks, "a", 0).unwrap();
        assert_eq!(grant.last_checkpoint.as_deref(), Some("halfway"));
    }

    // ---- selection order ----

    #[test]
    fn lowest_id_wins_when_priorities_tie() {
        let mut tasks = backlog(3);
        assert_eq!(claim_at(&mut tasks, "a", 0).unwrap().task_id, TaskId(1));
    }

    #[test]
    fn highest_priority_wins() {
        let mut tasks = backlog(3);
        tasks.get_mut(&TaskId(3)).unwrap().priority = 5;
        tasks.get_mut(&TaskId(2)).unwrap().priority = 5;
        assert_eq!(claim_at(&mut tasks, "a", 0).unwrap().task_id, TaskId(2));
        assert_eq!(claim_at(&mut tasks, "b", 0).unwrap().task_id, TaskId(3));
        assert_eq!(claim_at(&mut tasks, "c", 0).unwrap().task_id, TaskId(1));
    }

    // ---- blocking ----

    #[test]
    fn blocked_task_waits_until_its_blocker_is_done() {
        let mut tasks = backlog(2);
        tasks
            .get_mut(&TaskId(1))
            .unwrap()
            .blocked_by
            .insert(TaskId(2));

        // Only the blocker is claimable.
        assert_eq!(claim_at(&mut tasks, "a", 0).unwrap().task_id, TaskId(2));
        assert!(claim_at(&mut tasks, "b", 0).is_none());

        tasks.get_mut(&TaskId(2)).unwrap().status = TaskStatus::Done;
        assert_eq!(claim_at(&mut tasks, "b", 0).unwrap().task_id, TaskId(1));
    }

    #[test]
    fn unknown_blocker_keeps_the_task_blocked() {
        let mut tasks = backlog(1);
        tasks
            .get_mut(&TaskId(1))
            .unwrap()
            .blocked_by
            .insert(TaskId(99));
        assert!(claim_at(&mut tasks, "a", 0).is_none());
    }

    #[test]
    fn release_for_block_frees_the_task_and_stales_the_old_fence() {
        let mut tasks = backlog(1);
        let grant = claim_at(&mut tasks, "a", 0).unwrap();
        let task = tasks.get_mut(&TaskId(1)).unwrap();

        release_for_block(task, grant.fence, MonoTime(10)).unwrap();
        assert!(task.lease.is_none());
        assert_eq!(task.fence, Fence(2));
        assert!(matches!(
            check_writable(task, grant.fence, MonoTime(11)),
            Err(Error::StaleFence { .. })
        ));
    }

    // ---- write checks ----

    #[test]
    fn holder_with_current_fence_may_write() {
        let mut tasks = backlog(1);
        let grant = claim_at(&mut tasks, "a", 0).unwrap();
        assert!(check_writable(&tasks[&TaskId(1)], grant.fence, MonoTime(1)).is_ok());
    }

    #[test]
    fn zombie_gets_stale_fence_after_takeover() {
        let mut tasks = backlog(1);
        let old = claim_at(&mut tasks, "a", 0).unwrap();
        claim_at(&mut tasks, "b", TTL_MS).unwrap();
        assert_eq!(
            check_writable(&tasks[&TaskId(1)], old.fence, MonoTime(TTL_MS + 1)),
            Err(Error::StaleFence {
                task_id: TaskId(1),
                sent: Fence(1),
                current: Fence(2),
            })
        );
    }

    #[test]
    fn stale_fence_is_reported_before_done() {
        let mut tasks = backlog(1);
        claim_at(&mut tasks, "a", 0).unwrap();
        tasks.get_mut(&TaskId(1)).unwrap().status = TaskStatus::Done;
        assert!(matches!(
            check_writable(&tasks[&TaskId(1)], Fence(0), MonoTime(1)),
            Err(Error::StaleFence { .. })
        ));
    }

    #[test]
    fn retried_completion_gets_already_done() {
        let mut tasks = backlog(1);
        let grant = claim_at(&mut tasks, "a", 0).unwrap();
        tasks.get_mut(&TaskId(1)).unwrap().status = TaskStatus::Done;
        assert_eq!(
            check_writable(&tasks[&TaskId(1)], grant.fence, MonoTime(1)),
            Err(Error::AlreadyDone(TaskId(1)))
        );
    }

    #[test]
    fn write_after_expiry_is_rejected_even_if_nobody_reclaimed() {
        let mut tasks = backlog(1);
        let grant = claim_at(&mut tasks, "a", 0).unwrap();
        assert_eq!(
            check_writable(&tasks[&TaskId(1)], grant.fence, MonoTime(TTL_MS)),
            Err(Error::LeaseExpired(TaskId(1)))
        );
    }

    // ---- heartbeat ----

    #[test]
    fn lease_is_held_until_just_before_expiry() {
        let mut tasks = backlog(1);
        claim_at(&mut tasks, "a", 0).unwrap();
        let task = &tasks[&TaskId(1)];
        assert!(is_held(task, MonoTime(TTL_MS - 1)));
        assert!(!is_held(task, MonoTime(TTL_MS)));
    }

    #[test]
    fn heartbeat_extends_the_lease_from_now() {
        let mut tasks = backlog(1);
        let grant = claim_at(&mut tasks, "a", 0).unwrap();
        let task = tasks.get_mut(&TaskId(1)).unwrap();
        let expires_at = renew(task, grant.fence, MonoTime(20_000)).unwrap();
        assert_eq!(expires_at, MonoTime(20_000 + TTL_MS));
        assert!(is_held(task, MonoTime(TTL_MS + 1)));
    }

    #[test]
    fn heartbeat_after_expiry_fails() {
        let mut tasks = backlog(1);
        let grant = claim_at(&mut tasks, "a", 0).unwrap();
        let task = tasks.get_mut(&TaskId(1)).unwrap();
        assert_eq!(
            renew(task, grant.fence, MonoTime(TTL_MS)),
            Err(Error::LeaseExpired(TaskId(1)))
        );
    }

    // ---- overflow ----

    #[test]
    fn fence_overflow_is_an_error_and_leaves_the_task_unchanged() {
        let mut tasks = backlog(1);
        tasks.get_mut(&TaskId(1)).unwrap().fence = Fence(u64::MAX);
        let before = tasks[&TaskId(1)].clone();
        assert_eq!(
            claim(&mut tasks, agent("a"), MonoTime(0), TTL),
            Err(Error::Overflow)
        );
        assert_eq!(tasks[&TaskId(1)], before);
    }
}
