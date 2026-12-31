//! Small value types used everywhere.
//!
//! Each one wraps a primitive (a "newtype") so the compiler stops us from
//! mixing them up, for example passing a fence where a task id was expected.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Identifies a task. Assigned by the state machine in creation order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TaskId(pub u64);

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "task-{}", self.0)
    }
}

/// Identifies an agent. Chosen by the agent itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AgentId(pub String);

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A task's fencing token.
///
/// It goes up by one on every successful claim. An agent must send back the
/// fence it was given, and any write carrying an older fence is rejected.
/// That is what stops a frozen agent that wakes up late from overwriting the
/// work of whoever claimed the task after it (invariant 2).
///
/// The increment and the comparison live in `lease.rs`, not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Fence(pub u64);

impl fmt::Display for Fence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A point on the leader's monotonic clock, in milliseconds.
///
/// Monotonic means it never goes backwards, unlike wall-clock time, which can
/// jump when NTP corrects it. Lease expiry compares only `MonoTime` values,
/// never wall-clock time.
///
/// The server reads its clock once and stamps the value into each command,
/// so every replica applying that command sees the same `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MonoTime(pub u64);

impl fmt::Display for MonoTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}ms", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        // Fence and MonoTime comparisons must match their raw numbers exactly,
        // because lease and fence checks will rely on `<` and `==`.
        #[test]
        fn fence_order_matches_inner(a: u64, b: u64) {
            prop_assert_eq!(Fence(a).cmp(&Fence(b)), a.cmp(&b));
        }

        #[test]
        fn monotime_order_matches_inner(a: u64, b: u64) {
            prop_assert_eq!(MonoTime(a).cmp(&MonoTime(b)), a.cmp(&b));
        }
    }

    #[test]
    fn display_formats() {
        assert_eq!(TaskId(7).to_string(), "task-7");
        assert_eq!(AgentId("agent-a".into()).to_string(), "agent-a");
        assert_eq!(Fence(3).to_string(), "3");
        assert_eq!(MonoTime(1500).to_string(), "1500ms");
    }
}
