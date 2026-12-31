//! Commands (every change to state) and their responses.
//!
//! All mutations go through a [`Command`]. In single-node mode the server
//! applies them one at a time; in Raft mode they become log entries that every
//! replica applies in the same order. Because each command carries its own
//! `now`, applying it gives the same result on every replica.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::types::{AgentId, Fence, MonoTime, TaskId};

/// A task reference plus the fence the caller holds for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FencedTask {
    pub task_id: TaskId,
    pub fence: Fence,
}

/// A request to change state. One variant per MCP tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Take any claimable task.
    Claim { agent_id: AgentId, now: MonoTime },
    /// Extend the caller's lease.
    Heartbeat { task: FencedTask, now: MonoTime },
    /// Save a progress note for whoever picks the task up next.
    Checkpoint {
        task: FencedTask,
        note: String,
        now: MonoTime,
    },
    /// Mark the task done.
    Complete {
        task: FencedTask,
        result: String,
        now: MonoTime,
    },
    /// Add a task to the backlog.
    ///
    /// With `blocks`, the new task becomes a prerequisite of the referenced
    /// task, which the caller must hold (the fence proves it). Example: agent
    /// A holds task 7 and adds task 12 with `blocks = task 7`. Then:
    ///
    /// 1. Task 12 is created and added to task 7's `blocked_by`.
    /// 2. A's lease on task 7 is released and task 7's fence is incremented,
    ///    so any later write from A on task 7 fails with `StaleFence`.
    /// 3. Task 12 is claimable by any agent. Task 7 is not, while task 12
    ///    is open (invariant 5).
    /// 4. Once task 12 is done, task 7 is claimable again, and the next
    ///    claimer receives A's last checkpoint note.
    ///
    /// Agents should checkpoint before blocking so no progress is lost.
    AddTask {
        description: String,
        blocks: Option<FencedTask>,
        now: MonoTime,
    },
}

/// What a successful claim hands the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimGrant {
    pub task_id: TaskId,
    pub description: String,
    /// Must be sent back on every later write for this task.
    pub fence: Fence,
    pub ttl: Duration,
    /// How often to heartbeat to keep the lease (default `ttl / 3`).
    pub heartbeat_interval: Duration,
    pub expires_at: MonoTime,
    /// The previous holder's last note, if any (checkpoint handoff).
    pub last_checkpoint: Option<String>,
}

/// The successful result of applying a [`Command`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Response {
    /// `None` means nothing is claimable right now.
    Claimed(Option<ClaimGrant>),
    HeartbeatOk {
        expires_at: MonoTime,
    },
    CheckpointOk,
    Completed,
    TaskAdded {
        task_id: TaskId,
    },
}
