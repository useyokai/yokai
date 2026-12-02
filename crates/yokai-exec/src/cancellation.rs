use std::sync::atomic::{AtomicBool, Ordering};

/// Signals cancellation only after the store confirms it for this run.
#[derive(Default)]
pub struct Cancellation {
    cancelled: AtomicBool,
    #[cfg(feature = "ollama")]
    agent: std::sync::OnceLock<ureq::Agent>,
}

impl Cancellation {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        #[cfg(feature = "ollama")]
        if let Some(agent) = self.agent.get() {
            agent.clone().shutdown();
        }
    }

    #[cfg(feature = "ollama")]
    pub(crate) fn register(&self, agent: &ureq::Agent) -> bool {
        if self.agent.set(agent.clone()).is_err() {
            return false;
        }
        if self.is_cancelled() {
            agent.clone().shutdown();
            return false;
        }
        true
    }
}
