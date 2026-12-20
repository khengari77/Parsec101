//! The playground's client for the MicroHs worker.
//!
//! - [`protocol`]: the messages between the main thread and the worker
//!   (protocol v1, `docs/runtime-protocol.md`).
//!
//! The supervisor (queue, timeouts, cancel, the spare worker) and the
//! browser shell come next; see `docs/phase2-plan.md`.

pub mod protocol;
