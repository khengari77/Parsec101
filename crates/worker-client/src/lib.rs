//! The playground's client for the MicroHs worker.
//!
//! - [`protocol`]: the messages between the main thread and the worker
//!   (protocol v1, `docs/runtime-protocol.md`).
//! - [`supervisor`]: a pure state machine that decides which worker runs
//!   what, and handles cancels, timeouts, crashes and the spare worker.
//!
//! The browser shell that carries out the supervisor's commands comes next;
//! see `docs/phase2-plan.md`.

pub mod protocol;
pub mod supervisor;
