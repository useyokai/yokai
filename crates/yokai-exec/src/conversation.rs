//! The Instance owner coordinates model workers after confirmed durable admission.
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use yokai_store::{AgentRevision, FakeAdmission, Instance, InstanceError, ReadError, StoreHandle, WorkerCompletion, WriteFailure};
use yokai_types::{
    ConversationDecision as Decision, ConversationId, ConversationState,
    CreateConversation, FakeFailure, MAX_ACTIVE_RUNS, MessageId, PROGRESS_CAPACITY,
    ReplayCursor, ReplayPage, RunTicket, SubmitMessage,
};

use crate::fake::FakeModel;
use crate::Cancellation;

pub use yokai_types::FakeOutcome as ModelOutcome;
pub(crate) const DIRECT_INSTRUCTIONS_REVISION: &str = "g2-direct-prompt-v1";

/// A confirmed model failure can reach the writer after the model deadline.
pub(crate) fn failure_settlement_deadline(model_deadline: Instant) -> Instant {
    model_deadline + Duration::from_secs(2)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub index: usize,
    pub text: String,
}

pub(crate) fn send_progress(
    progress: &mpsc::SyncSender<Chunk>, mut chunk: Chunk, deadline: Instant,
    mut on_full: impl FnMut(),
) -> Result<(), FakeFailure> {
    const DRAIN_GRACE: Duration = Duration::from_millis(250);
    let mut retry_before = None;
    loop {
        match progress.try_send(chunk) {
            Ok(()) => return Ok(()),
            Err(mpsc::TrySendError::Disconnected(_)) => return Err(FakeFailure::ProgressDisconnected),
            Err(mpsc::TrySendError::Full(returned)) => chunk = returned,
        }
        let now = Instant::now();
        let end = *retry_before.get_or_insert_with(|| deadline.min(now + DRAIN_GRACE));
        on_full();
        // Keep the ordered chunk in the model worker while the reader drains.
        thread::sleep(end.saturating_duration_since(now).min(Duration::from_millis(1)));
        if Instant::now() >= end {
            return Err(FakeFailure::ProgressFull);
        }
    }
}

/// Runs a model after durable Submit admission, outside the storage writer.
pub trait ConversationModel: Send + Sync {
    fn agent_revision(&self) -> Option<AgentRevision> { None }

    /// Emit ordered, bounded UTF-8 chunks without waiting past the deadline.
    /// Return a terminal outcome when known, or None if interrupted before one is known.
    fn run(
        &self,
        request: &SubmitMessage,
        assistant_id: MessageId,
        progress: &mpsc::SyncSender<Chunk>,
        deadline: Instant,
    ) -> Option<ModelOutcome>;

    fn run_cancellable(
        &self, request: &SubmitMessage, assistant_id: MessageId, progress: &mpsc::SyncSender<Chunk>,
        deadline: Instant, cancellation: &Cancellation,
    ) -> Option<ModelOutcome> {
        if cancellation.is_cancelled() {
            return None;
        }
        self.run(request, assistant_id, progress, deadline)
    }
}

pub struct ConversationRuntime {
    instance: Option<Instance>,
    client: ConversationClient,
    close_failed: bool,
}

#[derive(Default)]
struct Dispatch {
    closing: bool,
    panicked: bool,
    workers: Vec<ModelWorker>,
}

struct ModelWorker {
    handle: JoinHandle<()>,
    #[cfg(windows)]
    ticket: RunTicket,
    #[cfg(windows)]
    cancellation: Arc<Cancellation>,
}

impl Dispatch {
    fn reap(&mut self) {
        let mut index = 0;
        while index < self.workers.len() {
            if self.workers[index].handle.is_finished() {
                self.panicked |= self.workers.swap_remove(index).handle.join().is_err();
            } else {
                index += 1;
            }
        }
    }
}

#[derive(Clone)]
pub struct ConversationClient {
    store: StoreHandle,
    dispatch: Arc<Mutex<Dispatch>>,
    model: Arc<dyn ConversationModel>,
    agent_revision: Option<AgentRevision>,
}

impl ConversationRuntime {
    pub fn new(instance: Instance) -> Self {
        Self::with_model(instance, FakeModel::default())
    }

    #[cfg(feature = "test-api")]
    pub fn with_test_fake(instance: Instance, test: crate::test_api::TestFake) -> Self {
        Self::with_model(instance, FakeModel { test: Some(test) })
    }

    /// Use the selected model for newly admitted submissions.
    pub fn with_model(instance: Instance, model: impl ConversationModel + 'static) -> Self {
        let client = ConversationClient {
            store: instance.store(),
            dispatch: Arc::new(Mutex::new(Dispatch::default())),
            agent_revision: model.agent_revision(),
            model: Arc::new(model),
        };
        Self { instance: Some(instance), client, close_failed: false }
    }

    pub fn handle(&self) -> ConversationClient {
        self.client.clone()
    }

    /// Permanently stop mutation admission while retaining the current owner.
    pub(crate) fn begin_draining(&self) {
        self.client.dispatch().closing = true;
    }

    /// Only a known worker drain can be retried; consuming the Instance or a
    /// worker panic makes this false even if the public error is CloseIncomplete.
    pub(crate) fn drain_retryable(&self) -> bool {
        let dispatch = self.client.dispatch();
        self.instance.is_some() && !self.close_failed && dispatch.closing && !dispatch.panicked
    }

    #[cfg(feature = "test-api")]
    pub(crate) fn test_submit_fault(&self, request: SubmitMessage, deadline: Instant, observation_deadline: Instant, fault: yokai_store::test_api::WriteFault) -> Result<Decision, WriteFailure> {
        yokai_store::test_api::submit_message_fault(self.instance.as_ref().expect("test owner"), request, deadline, fault)?.wait(observation_deadline)
    }

    /// Stop admission and join model workers before closing the store. If a
    /// worker misses the deadline, this owner retains the Instance for a later close.
    pub fn close(&mut self, deadline: Instant) -> Result<(), InstanceError> {
        if self.close_failed {
            return Err(InstanceError::CloseIncomplete);
        }
        if self.instance.is_none() {
            return Ok(());
        }
        loop {
            let mut dispatch = self.client.dispatch();
            dispatch.closing = true;
            dispatch.reap();
            if dispatch.panicked || Instant::now() >= deadline {
                return Err(InstanceError::CloseIncomplete);
            }
            if dispatch.workers.is_empty() {
                break;
            }
            drop(dispatch);
            thread::sleep(Duration::from_millis(1).min(deadline.saturating_duration_since(Instant::now())));
        }
        let result = self.instance.take().expect("owner checked").close_before(deadline);
        self.close_failed = result.is_err();
        result
    }
}

impl Drop for ConversationRuntime {
    fn drop(&mut self) {
        if self.instance.is_some() && self.close(Instant::now() + Duration::from_secs(10)).is_err() {
            // A failed worker join cannot authorize releasing the database lock.
            if let Some(instance) = self.instance.take() {
                std::mem::forget(instance);
            }
        }
    }
}

#[derive(Debug)]
pub enum ClientError {
    Closing,
    Store(WriteFailure),
}
impl From<WriteFailure> for ClientError {
    fn from(error: WriteFailure) -> Self { Self::Store(error) }
}
impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closing => f.write_str("conversation runtime is closing"),
            Self::Store(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for ClientError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchStop {
    Closing,
    Deadline,
    WorkerUnavailable,
}

pub enum Submission {
    Decision(Decision),
    Streaming { ticket: RunTicket, stream: Stream },
    /// Durable acceptance is confirmed. The model did not start; reopening will
    /// hold the run. A repeat of the command does not dispatch it.
    AcceptedWithoutDispatch { ticket: RunTicket, reason: DispatchStop },
}

pub struct Stream {
    pub progress: mpsc::Receiver<Chunk>,
    pub completion: PendingCompletion,
}

pub struct PendingCompletion(mpsc::Receiver<Result<Decision, WriteFailure>>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamError {
    Store(WriteFailure),
    WaitExpired,
    WorkerGone,
}
impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::WaitExpired => f.write_str("completion wait expired; resolve from durable state"),
            Self::WorkerGone => f.write_str("worker ended without a confirmed completion"),
        }
    }
}
impl std::error::Error for StreamError {}

impl PendingCompletion {
    pub fn wait(self, deadline: Instant) -> Result<Decision, StreamError> {
        match self.0.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(result) => result.map_err(StreamError::Store),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(StreamError::WaitExpired),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(StreamError::WorkerGone),
        }
    }
}

impl ConversationClient {
    pub fn store_state(&self) -> yokai_store::StoreState {
        self.store.state()
    }

    fn dispatch(&self) -> MutexGuard<'_, Dispatch> {
        self.dispatch.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn create_conversation(&self, request: CreateConversation, deadline: Instant) -> Result<Decision, ClientError> {
        let gate = self.dispatch();
        if gate.closing || gate.panicked {
            return Err(ClientError::Closing);
        }
        let pending = self.store.create_conversation(request, deadline)?;
        drop(gate);
        Ok(pending.wait(deadline)?)
    }

    /// Use the same command and user message IDs when resolving uncertain
    /// acceptance. The assistant ID is used only for a newly admitted run.
    pub fn submit_message(&self, request: SubmitMessage, assistant_id: MessageId, deadline: Instant) -> Result<Submission, ClientError> {
        let gate = self.dispatch();
        if gate.closing || gate.panicked {
            return Err(ClientError::Closing);
        }
        let pending = self.store.submit_worker_message_with_revision(
            request.clone(), self.agent_revision.clone(), deadline,
        )?;
        drop(gate);
        Ok(match pending.wait(deadline)? {
            FakeAdmission::Accepted(worker) => self.start(worker, request, assistant_id, deadline),
            // Duplicate and refusal decisions carry no authority to start a model.
            FakeAdmission::Decision(decision) => Submission::Decision(decision),
        })
    }

    #[cfg(windows)]
    pub(crate) fn cancel_run(&self, request: yokai_types::CancelRun, deadline: Instant) -> Result<Decision, ClientError> {
        if self.dispatch().closing {
            return Err(ClientError::Closing);
        }
        let (run, epoch) = (request.run_id, request.epoch);
        let decision = self.store.cancel_run(request, deadline)?.wait(deadline)?;
        if decision == (Decision::Cancelled { run_id: run }) {
            let cancellation = self.dispatch().workers.iter()
                .find(|worker| worker.ticket.run_id == run && worker.ticket.epoch == epoch)
                .map(|worker| Arc::clone(&worker.cancellation));
            if let Some(cancellation) = cancellation {
                cancellation.cancel();
            }
        }
        Ok(decision)
    }

    fn start(&self, completion_permit: WorkerCompletion, request: SubmitMessage, assistant_id: MessageId, deadline: Instant) -> Submission {
        let ticket = completion_permit.ticket();
        let mut gate = loop {
            let mut gate = self.dispatch();
            gate.reap();
            if gate.closing || gate.panicked {
                return Submission::AcceptedWithoutDispatch { ticket, reason: DispatchStop::Closing };
            }
            if Instant::now() >= deadline {
                return Submission::AcceptedWithoutDispatch { ticket, reason: DispatchStop::Deadline };
            }
            if gate.workers.len() < MAX_ACTIVE_RUNS {
                break gate;
            }
            // The writer already reserved this run. A prior worker can briefly
            // remain alive after releasing its durable slot; join it before spawn.
            drop(gate);
            thread::sleep(Duration::from_millis(1).min(deadline.saturating_duration_since(Instant::now())));
        };

        let (chunks, progress) = mpsc::sync_channel(PROGRESS_CAPACITY);
        let (terminal, completion) = mpsc::sync_channel(1);
        let model = Arc::clone(&self.model);
        let cancellation = Arc::new(Cancellation::default());
        let control = Arc::clone(&cancellation);
        let worker = thread::Builder::new().name(format!("yokai-model-{}", ticket.run_id)).spawn(move || {
            let outcome = model.run_cancellable(&request, assistant_id, &chunks, deadline, &control);
            drop(chunks);
            let Some(outcome) = outcome else {
                if control.is_cancelled() {
                    let _ = terminal.send(Ok(Decision::Cancelled { run_id: ticket.run_id }));
                }
                return;
            };
            let write_deadline = if matches!(&outcome, ModelOutcome::Failed(_)) {
                failure_settlement_deadline(deadline)
            } else {
                deadline
            };
            let result = completion_permit.submit(outcome, write_deadline)
                .and_then(|pending| pending.wait(write_deadline));
            #[cfg(all(windows, feature = "test-api"))]
            if result.is_ok() { crate::local_runtime::test_api::event("writer-confirmed"); }
            let _ = terminal.send(result);
        });
        match worker {
            Ok(worker) => {
                gate.workers.push(ModelWorker {
                    handle: worker,
                    #[cfg(windows)]
                    ticket,
                    #[cfg(windows)]
                    cancellation,
                });
                Submission::Streaming { ticket, stream: Stream { progress, completion: PendingCompletion(completion) } }
            }
            Err(_) => Submission::AcceptedWithoutDispatch { ticket, reason: DispatchStop::WorkerUnavailable },
        }
    }

    pub fn read_conversation(&self, id: ConversationId, deadline: Instant) -> Result<Option<ConversationState>, ReadError> {
        self.store.read_conversation(id, deadline)?.wait(deadline)
    }

    pub fn replay_events(&self, id: ConversationId, cursor: ReplayCursor, limit: usize, deadline: Instant) -> Result<ReplayPage, ReadError> {
        self.store.replay_events(id, cursor, limit, deadline)?.wait(deadline)
    }
}
