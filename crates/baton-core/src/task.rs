//! The task record and its lease.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::types::{AgentId, Fence, MonoTime, TaskId};

/// Whether a task still needs doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskStatus {
    /// Not finished. May or may not be leased right now; see [`Task::lease`].
    Open,
    /// A completion was committed. Final: a done task is never reopened.
    Done,
}

/// Who holds a task and until when.
///
/// The holder keeps the lease alive by heartbeating. Each accepted heartbeat
/// pushes `expires_at` to `now + ttl`. If heartbeats stop (the agent crashed,
/// froze, or lost its connection), `expires_at` passes and the task becomes
/// claimable again.
///
/// A lease past `expires_at` is simply ignored when deciding whether the task
/// can be claimed. Nothing deletes it in the background ("lazy expiry").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub holder: AgentId,
    pub expires_at: MonoTime,
    /// How long each grant or heartbeat extends the lease. Default 60s.
    pub ttl: Duration,
    /// How often the holder should heartbeat. Default `ttl / 3`, so two
    /// heartbeats can be lost or delayed before the lease runs out.
    ///
    /// Advice to the agent, not a rule the server enforces: the server only
    /// checks `expires_at`. Heartbeating late is fine as long as it lands
    /// before expiry.
    pub heartbeat_interval: Duration,
}

/// One unit of work in the backlog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    pub description: String,
    pub status: TaskStatus,
    /// Higher is claimed first; ties go to the lowest id. Set from outside
    /// the state machine (later: from embedding similarity to the user's
    /// stated preferences), and stored as an integer so every replica orders
    /// tasks identically.
    pub priority: u32,
    /// Current fencing token. Starts at 0, so the first claim hands out 1.
    pub fence: Fence,
    /// The most recent lease, possibly expired. `None` if never claimed.
    pub lease: Option<Lease>,
    /// Latest checkpoint note, handed to the next claimer.
    pub last_checkpoint: Option<String>,
    /// Set once the task is done.
    pub result: Option<String>,
    /// Tasks that must be done before this one can be claimed.
    /// A `BTreeSet` keeps iteration order fixed, which determinism requires.
    pub blocked_by: BTreeSet<TaskId>,
}

impl Task {
    /// A fresh, unclaimed, unblocked task.
    pub fn new(id: TaskId, description: String) -> Self {
        Self {
            id,
            description,
            status: TaskStatus::Open,
            priority: 0,
            fence: Fence(0),
            lease: None,
            last_checkpoint: None,
            result: None,
            blocked_by: BTreeSet::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_task_is_open_unleased_and_unblocked() {
        let task = Task::new(TaskId(1), "write docs".into());
        assert_eq!(task.status, TaskStatus::Open);
        assert_eq!(task.priority, 0);
        assert_eq!(task.fence, Fence(0));
        assert!(task.lease.is_none());
        assert!(task.last_checkpoint.is_none());
        assert!(task.result.is_none());
        assert!(task.blocked_by.is_empty());
    }
}
