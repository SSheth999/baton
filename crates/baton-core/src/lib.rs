//! Baton core: the task model and the pure state machine.
//!
//! Everything in this crate is deterministic. It never reads the clock,
//! never does IO, and never uses randomness. Time arrives as a [`MonoTime`]
//! inside each [`Command`], so replaying the same commands always produces
//! the same state. The simulator and the Raft replicas both depend on that.

mod command;
mod error;
pub mod lease;
mod task;
mod types;

pub use command::{ClaimGrant, Command, FencedTask, Response};
pub use error::Error;
pub use task::{Lease, Task, TaskStatus};
pub use types::{AgentId, Fence, MonoTime, TaskId};
