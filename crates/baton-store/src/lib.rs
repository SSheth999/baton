//! SQLite storage for single-node mode.
//!
//! Persists the state produced by `baton-core`. It stores results; it never
//! decides lease or fence outcomes itself. Filled in by a later step.
