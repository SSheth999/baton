//! Errors the state machine can return.
//!
//! These are expected outcomes, not crashes: a stale fence is how the system
//! tells a zombie agent to stop. Callers get them as values in a `Result`.

use thiserror::Error;

use crate::types::{Fence, TaskId};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    #[error("{0} not found")]
    TaskNotFound(TaskId),

    /// The caller's fence is not the task's current fence, so someone else
    /// has claimed the task since. The write is rejected (invariant 2).
    #[error("stale fence for {task_id}: sent {sent}, current is {current}")]
    StaleFence {
        task_id: TaskId,
        sent: Fence,
        current: Fence,
    },

    /// The fence still matches but the lease ran out before this call.
    #[error("lease on {0} has expired")]
    LeaseExpired(TaskId),

    #[error("{0} is already done")]
    AlreadyDone(TaskId),

    #[error("duplicate of {existing_id}")]
    Duplicate { existing_id: TaskId },

    #[error("adding this dependency would create a cycle")]
    Cycle,

    /// A fence or timestamp would exceed u64. Never expected in practice,
    /// but returned instead of wrapping, since a wrapped fence could match a
    /// stale one again.
    #[error("counter overflow")]
    Overflow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_fence_message_names_both_fences() {
        let err = Error::StaleFence {
            task_id: TaskId(4),
            sent: Fence(2),
            current: Fence(3),
        };
        assert_eq!(
            err.to_string(),
            "stale fence for task-4: sent 2, current is 3"
        );
    }
}
