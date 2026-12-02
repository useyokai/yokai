//! Boundary between Yokai's durable execution records and the engine that runs agent steps.
//!
//! This crate must not depend on a specific engine; execution records stay owned by
//! `yokai-store`.
#![forbid(unsafe_code)]

mod cancellation;
pub use cancellation::Cancellation;
mod conversation;
mod fake;
pub use conversation::{
    Chunk, ClientError, ConversationClient, ConversationModel, ConversationRuntime, DispatchStop,
    ModelOutcome, PendingCompletion, Stream, StreamError, Submission,
};
#[cfg(windows)]
pub mod local_runtime;
#[cfg(feature = "ollama")]
pub mod ollama;

#[cfg(feature = "test-api")]
pub mod test_api {
    pub use crate::fake::{FakePause, TestFake};
}
