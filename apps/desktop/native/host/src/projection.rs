use std::collections::{BTreeMap, BTreeSet};
use yokai_desktop_contract::*;
use yokai_types::{MAX_REPLAY_BYTES, MAX_RESPONSE_BYTES};
#[cfg(any(windows, test))]
use yokai_ipc::RunStatus;
use crate::{commands::Action, intent::{id, Intent, Phase, Record}};

pub const VIEW_MAX: usize = 64 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket { pub generation: u64, pub revision: u64 }

pub struct Response {
    pub ready: Option<Result<ViewSnapshot, String>>,
    pub waker: Option<std::task::Waker>,
}

#[derive(Default)]
pub struct OperationFacts {
    pub send_entered: bool,
    pub accepted_run: Option<i64>,
    pub committed: bool,
}

impl OperationFacts {
    pub fn certainty(&self, intent: Option<&Intent>) -> WriteCertainty {
        if self.committed || self.accepted_run.is_some() || intent.is_some_and(|i| i.accepted_run.is_some()) {
            WriteCertainty::DurablyAccepted
        } else if self.send_entered || intent.is_some_and(|i| !matches!(i.phase, Phase::Prepared)) {
            WriteCertainty::Unknown
        } else if intent.is_some() { WriteCertainty::DefinitelyNotWritten } else { WriteCertainty::NoMutation }
    }
}

pub fn reconciled(view: &ViewSnapshot, record: &Record, history: ConversationView) -> Result<ViewSnapshot, String> {
    let mut next = view.clone();
    next.draft = record.draft.clone();
    next.pending = record.intent.as_ref().map(|i| pending(&record.instance, i));
    next.conversation = Some(history);
    next.failure = None;
    fit_history(&mut next)?;
    Ok(next)
}

pub(crate) fn fit_history(view: &mut ViewSnapshot) -> Result<(), String> {
    const LIMIT: usize = VIEW_MAX - 1024;
    if yokai_ipc::encode(view, LIMIT).is_ok() {
        return Ok(());
    }
    let history = view.conversation.as_mut().ok_or("Missing replay history.")?;
    let mut turns = std::mem::take(&mut history.committed);
    let fixed = yokai_ipc::encode(view, LIMIT).map_err(|_| "Combined replay view exceeds bound.")?.len();
    let mut budget = LIMIT - fixed;
    let mut kept = 0;
    for turn in turns.iter_mut().rev() {
        let size = turn_size(turn)? + usize::from(kept != 0);
        if size > budget {
            if kept == 0 && preview_turn(turn, budget)? {
                kept = 1;
            }
            break;
        }
        kept += 1;
        budget -= size;
    }
    let omitted = turns.len() - kept;
    let history = view.conversation.as_mut().ok_or("Missing replay history.")?;
    history.history_trimmed |= omitted != 0;
    history.committed = turns.into_iter().skip(omitted).collect();
    yokai_ipc::encode(view, LIMIT).map(|_| ()).map_err(|_| "Combined replay view exceeds bound.".into())
}

fn turn_size(turn: &CommittedTurn) -> Result<usize, String> {
    serde_json::to_vec(turn).map(|bytes| bytes.len()).map_err(|_| "Invalid projected turn.".into())
}

fn preview_turn(turn: &mut CommittedTurn, budget: usize) -> Result<bool, String> {
    let prompt = std::mem::take(&mut turn.prompt);
    let reply = turn.reply.as_mut().map(std::mem::take);
    turn.truncated = true;
    let Some(mut room) = budget.checked_sub(turn_size(turn)?) else { return Ok(false); };
    turn.prompt = json_prefix(prompt, &mut room);
    turn.reply = reply.map(|text| json_prefix(text, &mut room));
    Ok(true)
}

fn json_prefix(mut text: String, room: &mut usize) -> String {
    let mut length = 0;
    for character in text.chars() {
        let cost = match character {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            '\u{0}'..='\u{1f}' => 6,
            _ => character.len_utf8(),
        };
        let Some(rest) = room.checked_sub(cost) else { break; };
        *room = rest;
        length += character.len_utf8();
    }
    text.truncate(length);
    text
}

pub struct BridgeState {
    pub view: ViewSnapshot,
    pub queued: Option<Action>,
    pub busy: bool,
    pub closing: bool,
    pub fatal: bool,
    pub native_ready: bool,
    pub has_runtime: bool,
    pub(crate) auto_connect: bool,
    pub connected: bool,
    pub generation: u64,
    pub revision: u64,
    pub response: Option<Response>,
    pub io_inflight: bool,
    quit_pending: bool,
    reconnecting: bool,
    pub(crate) restart_waiting: bool,
    independent_stop_required: bool,
    tray_refresh_pending: bool,
    cancel: CancelSlot,
}

#[derive(Default, PartialEq, Eq)]
enum CancelSlot {
    #[default]
    Closed,
    Ready,
    Requested,
    Completed { submit: String, clicked: bool },
}

impl BridgeState {
    pub fn new(has_runtime: bool, draft: String, pending: Option<PendingIntent>) -> Self {
        Self { view: ViewSnapshot { setup: None, generation: "0".into(), epoch: None, revision: "0".into(), connection: ConnectionState::Disconnected,
            availability: Availability { connect: false, submit: false, cancel: false, reconcile: false, save_draft: false,
                create_instance: false, check_setup: false }, draft, conversation: None, pending, failure: None, cancel_already_completed: false },
            queued: None, busy: false, closing: false, fatal: false, native_ready: false, has_runtime, auto_connect: false, connected: false, generation: 0, revision: 0, response:None, io_inflight:false, quit_pending: false, reconnecting: false, restart_waiting: false, independent_stop_required: false, tray_refresh_pending: false, cancel: CancelSlot::Closed }
    }

    pub fn mark_native_ready(&mut self) -> Result<bool, String> {
        if self.fatal || self.closing {
            return Err("Desktop admission closed.".into());
        }
        if self.native_ready {
            return Ok(false);
        }
        self.native_ready = true;
        if (self.auto_connect || self.view.conversation.is_some()) && self.availability().connect {
            self.reserve(Action::Connect)?;
            return Ok(true);
        }
        self.bump()?;
        Ok(false)
    }

    pub fn bump(&mut self) -> Result<Ticket, String> {
        self.revision = self.revision.checked_add(1).ok_or("Revision exhausted.")?;
        self.view.revision = self.revision.to_string();
        self.view.generation = self.generation.to_string();
        Ok(Ticket { generation: self.generation, revision: self.revision })
    }
    pub fn matches(&self, t: Ticket) -> bool { !self.closing && !self.fatal && t.generation == self.generation && t.revision == self.revision }

    pub(crate) fn idle(&self) -> bool {
        self.native_ready && !self.busy && self.response.is_none() && !self.closing
            && !self.fatal && !self.quit_pending
    }

    pub(crate) fn request_tray_refresh(&mut self) -> bool {
        if !self.native_ready || !self.has_runtime || self.closing || self.fatal || self.quit_pending
            || self.restart_waiting || matches!(self.view.connection, ConnectionState::RuntimeStopped)
        {
            return false;
        }
        // A current command keeps its ticket. Block new Send reservations immediately.
        self.tray_refresh_pending = true;
        true
    }

    pub(crate) fn tray_refresh_ready(&self) -> bool {
        self.tray_refresh_pending && self.idle() && !self.io_inflight && self.queued.is_none()
    }

    pub fn availability(&self) -> Availability {
        let idle = self.idle();
        let runtime_idle = idle && self.has_runtime && !self.restart_waiting && !self.independent_stop_required
            && !self.tray_refresh_pending;
        Availability {
            create_instance: idle && self.view.setup == Some(SetupState::Ready),
            check_setup: idle && self.view.setup == Some(SetupState::Interrupted),
            connect: runtime_idle && !self.connected,
            submit: runtime_idle && self.connected && self.view.pending.is_none() && self.view.failure.is_none() && self.view.conversation.as_ref().is_none_or(|c| c.at_history_end),
            cancel: self.cancel == CancelSlot::Ready && self.busy && self.can_receive_cancel(),
            reconcile: runtime_idle && self.connected && self.view.conversation.is_some(),
            save_draft: runtime_idle,
        }
    }

    fn can_receive_cancel(&self) -> bool {
        self.native_ready && self.connected && !self.closing && !self.fatal && !self.quit_pending
    }

    #[cfg(any(windows, test))]
    pub(crate) fn arm_cancel(&mut self) {
        self.cancel = CancelSlot::Ready;
    }

    pub(crate) fn request_cancel(&mut self, submit: &str) -> Result<(), String> {
        if self.can_receive_cancel()
            && let CancelSlot::Completed { submit: completed, clicked } = &mut self.cancel
            && completed.as_str() == submit
        {
            *clicked = true;
            // If replay is still publishing this completion, show the notice after it resolves the intent.
            self.view.cancel_already_completed |= self.view.pending.is_none();
            return Ok(());
        }
        if !self.availability().cancel || self.view.pending.as_ref().is_none_or(|p| p.submit_command_id != submit) {
            return Err("Cancel is no longer available for this turn.".into());
        }
        self.cancel = CancelSlot::Requested;
        Ok(())
    }

    #[cfg(any(windows, test))]
    pub(crate) fn take_cancel(&mut self, terminal: Option<RunStatus>) -> bool {
        if self.cancel == CancelSlot::Requested {
            self.cancel = CancelSlot::Closed;
            return true;
        }
        if terminal.is_some() && !matches!(self.cancel, CancelSlot::Completed { .. }) {
            self.cancel = match (terminal, self.view.pending.as_ref()) {
                (Some(RunStatus::Completed), Some(pending)) => CancelSlot::Completed {
                    submit: pending.submit_command_id.clone(),
                    clicked: false,
                },
                _ => CancelSlot::Closed,
            };
        }
        false
    }

    #[cfg(any(windows, test))]
    pub(crate) fn finish_cancel(&mut self, already_completed: bool) {
        self.view.cancel_already_completed = self.view.pending.is_none()
            && (already_completed || matches!(self.cancel, CancelSlot::Completed { clicked: true, .. }));
    }

    pub fn snapshot(&self) -> Result<ViewSnapshot, String> {
        let mut view = self.view.clone();
        view.availability = self.availability();
        if self.tray_refresh_pending {
            view.connection = ConnectionState::Connecting;
        }
        yokai_ipc::encode(&view, VIEW_MAX).map_err(|_| "View exceeds 64 KiB.")?;
        Ok(view)
    }

    pub fn reserve(&mut self, action: Action) -> Result<Ticket, String> {
        let allowed = self.availability();
        let eligible = match &action {
            Action::Connect => allowed.connect, Action::Submit(_) => allowed.submit,
            Action::TrayRefresh => self.tray_refresh_ready(),
            Action::Reconcile => allowed.reconcile, Action::SaveDraft(_) => allowed.save_draft,
            Action::CreateInstance => allowed.create_instance,
            Action::CheckSetup => allowed.check_setup,
            Action::Shutdown => (self.connected || self.restart_waiting || self.independent_stop_required)
                && self.can_shutdown(),
            Action::Snapshot | Action::Cancel(_) => false,
        };
        if !eligible || self.queued.is_some() { return Err("Action is not currently available.".into()); }
        if matches!(action, Action::Connect | Action::TrayRefresh | Action::Shutdown | Action::CreateInstance | Action::CheckSetup) {
            self.generation = self.generation.checked_add(1).ok_or("Generation exhausted.")?;
        }
        self.reconnecting = matches!(action, Action::Connect | Action::TrayRefresh);
        match action {
            Action::Submit(_) => {
                self.cancel = CancelSlot::Closed;
                self.view.cancel_already_completed = false;
            }
            Action::Connect => self.view.connection = ConnectionState::Connecting,
            Action::TrayRefresh => {
                self.tray_refresh_pending = false;
                self.view.connection = ConnectionState::Connecting;
            }
            Action::CreateInstance => self.view.setup = Some(SetupState::Creating),
            Action::CheckSetup => self.view.setup = Some(SetupState::Checking),
            _ => (),
        }
        self.busy = true; self.queued = Some(action); self.bump()
    }

    fn can_shutdown(&self) -> bool {
        // A held turn is durable and its restoration record survives shutdown.
        self.native_ready && !self.busy && self.response.is_none() && !self.closing
            && !self.fatal && !self.quit_pending
            && self.view.pending.as_ref().is_none_or(|intent| matches!(intent.phase, IntentPhase::Held))
    }

    /// Returns whether the existing worker needs to be woken for Shutdown.
    pub fn request_quit(&mut self) -> Result<bool, String> {
        if self.quit_pending {
            return Ok(false);
        }
        if self.reconnecting && !self.closing && !self.fatal && self.view.pending.is_none() {
            // Let the active reconnect keep its ticket. The worker will schedule Shutdown.
            self.quit_pending = true;
            return Ok(false);
        }
        let already_stopped = matches!(self.view.connection, ConnectionState::RuntimeStopped)
            && !self.independent_stop_required;
        if (already_stopped || self.view.setup == Some(SetupState::Ready)) && self.can_shutdown() {
            self.quit_pending = true;
            return Ok(false);
        }
        self.reserve(Action::Shutdown)?;
        self.quit_pending = true;
        Ok(true)
    }

    pub(crate) fn complete_action(&mut self, ticket: Ticket) {
        if !self.matches(ticket) {
            return;
        }
        self.busy = false;
        if !matches!(self.cancel, CancelSlot::Completed { .. }) {
            self.cancel = CancelSlot::Closed;
        }
        if std::mem::take(&mut self.reconnecting) && std::mem::take(&mut self.quit_pending) {
            if self.request_quit().is_err() {
                self.fail(FailureKind::ShutdownUnconfirmed, WriteCertainty::Unknown, false);
            }
        } else {
            let _ = self.bump();
        }
    }

    pub fn begin_window_close(&mut self, confirmed_quit_only: bool) -> bool {
        if self.busy && self.view.setup.is_some() {
            return false;
        }
        let confirmed_quit = self.quit_pending && !self.busy
            && !self.independent_stop_required
            && (matches!(self.view.connection, ConnectionState::RuntimeStopped)
                || self.view.setup == Some(SetupState::Ready));
        // A concurrent window close must let an admitted shutdown settle.
        if self.closing || ((self.quit_pending || confirmed_quit_only) && !confirmed_quit) {
            return false;
        }
        self.close();
        true
    }

    pub(crate) fn confirm_independent_stopped(&mut self) {
        self.confirm_runtime_stopped();
        self.independent_stop_required = true;
    }

    pub fn confirm_runtime_stopped(&mut self) {
        self.restart_waiting = false;
        self.independent_stop_required = false;
        self.tray_refresh_pending = false;
        self.connected = false;
        self.view.connection = ConnectionState::RuntimeStopped;
        self.view.failure = None;
    }

    pub fn claim_io(&mut self) -> Result<(), String> {
        if self.closing || self.fatal || self.io_inflight { return Err("I/O admission closed.".into()); }
        self.io_inflight = true; Ok(())
    }
    pub fn finish_io(&mut self, retained: bool) {
        if retained { self.fatal = true; } else { self.io_inflight = false; }
    }
    pub fn response_ready(&mut self, value: Result<ViewSnapshot, String>) -> Option<std::task::Waker> {
        if let Some(response) = &mut self.response {
            if response.ready.is_none() { response.ready=Some(value); return response.waker.take(); }
        }
        None
    }
    pub fn close(&mut self) {
        self.cancel = CancelSlot::Closed;
        self.quit_pending = false;
        self.reconnecting = false;
        self.tray_refresh_pending = false;
        self.closing = true; self.queued = None; let _ = self.bump();
        if let Some(waker)=self.response_ready(Err("Desktop is closing; preserve original intent.".into())) { waker.wake(); }
    }
    pub fn fail(&mut self, kind: FailureKind, certainty: WriteCertainty, fatal: bool) {
        self.cancel = CancelSlot::Closed;
        self.quit_pending = false;
        self.reconnecting = false;
        let certainty=if self.view.pending.as_ref().is_some_and(|p|matches!(p.phase,IntentPhase::Accepted|IntentPhase::Held|IntentPhase::CompletionUnknown|IntentPhase::CancellationUnconfirmed))
            || self.view.failure.as_ref().is_some_and(|f|matches!(f.write_certainty,WriteCertainty::DurablyAccepted)) {
            WriteCertainty::DurablyAccepted
        } else { certainty };
        if fatal { self.tray_refresh_pending = false; }
        self.fatal |= fatal; self.connected = false;
        self.view.connection = ConnectionState::Blocked;
        self.view.failure = Some(ViewFailure { kind, write_certainty: certainty });
        self.queued = None; self.busy = false; let _ = self.bump();
    }
}

pub fn pending(instance: &str, i: &Intent) -> PendingIntent {
    let phase = match i.phase {
        Phase::Prepared | Phase::Creating => IntentPhase::CreatingConversation,
        Phase::Created | Phase::Submitting => IntentPhase::SubmittingMessage,
        Phase::Accepted if i.cancel.is_some() => IntentPhase::CancellationUnconfirmed,
        Phase::Accepted => IntentPhase::Accepted, Phase::Unknown => IntentPhase::AcceptanceUnknown,
        Phase::Held => IntentPhase::Held, Phase::Rejected => IntentPhase::DefinitelyRejected,
    };
    PendingIntent { phase, create_command_id: i.create_command.clone(), submit_command_id: i.submit_command.clone(),
        instance_id: instance.into(), conversation_id: i.conversation.clone(), message_id: i.message.clone(), prompt: i.text.clone(), provisional_reply: None }
}

pub struct Replay {
    pub view: ConversationView,
    pub after: i64,
    pub runs: BTreeMap<i64, (String, String)>,
    pub completed_runs: BTreeSet<i64>,
    pub cancelled_runs: BTreeSet<i64>,
    pub held_runs: BTreeSet<i64>,
    pub failed_runs: BTreeSet<i64>,
    pages: usize,
    events: usize,
    bytes: usize,
    created: bool,
    message_ids: BTreeSet<String>,
}

impl Replay {
    pub fn new(conversation: String) -> Self {
        Self { view: ConversationView { conversation_id: conversation, committed: Vec::new(), history_cursor: None, at_history_end: false, history_trimmed: false }, after: 0,
            runs: BTreeMap::new(), completed_runs: BTreeSet::new(), cancelled_runs: BTreeSet::new(), held_runs: BTreeSet::new(), failed_runs: BTreeSet::new(), pages: 0, events: 0, bytes: 0, created: false, message_ids: BTreeSet::new() }
    }

    pub fn page(&mut self, events: Vec<yokai_ipc::Event>, after: i64, has_more: bool) -> Result<(), String> {
        if self.pages >= 8 || events.len() > 32 || self.events + events.len() > 256 || (has_more && events.is_empty()) { return Err("Replay limit or nonprogress.".into()); }
        self.pages += 1;
        for event in events {
            if event.sequence <= self.after || event.run <= 0 { return Err("Invalid replay order.".into()); }
            self.events += 1; self.after = event.sequence;
            self.bytes += event.text.as_ref().map_or(0, String::len);
            // Replay validation uses the existing page and store bounds. The
            // smaller renderer budget is applied to the display projection.
            if self.bytes > 8 * MAX_REPLAY_BYTES { return Err("Replay text exceeds replay budget.".into()); }
            match event.kind.as_str() {
                "created" if !self.created && self.events == 1 && event.message.is_none() && event.text.is_none() => { self.created = true; },
                "submitted" if self.created => {
                    let m = event.message.ok_or("Missing user message identity.")?; id(&m)?;
                    let text = event.text.ok_or("Missing user text.")?;
                    if text.trim().is_empty() || text.len() > MAX_TEXT_BYTES || !self.message_ids.insert(m.clone()) || self.runs.contains_key(&event.run) { return Err("Invalid submitted replay.".into()); }
                    self.runs.insert(event.run, (m,text));
                }
                "completed" if self.created => {
                    let assistant = event.message.ok_or("Missing assistant identity.")?; id(&assistant)?;
                    let reply = event.text.ok_or("Missing committed reply.")?;
                    if reply.is_empty() || reply.len() > MAX_RESPONSE_BYTES { return Err("Invalid committed reply size.".into()); }
                    let (message_id,prompt) = self.runs.get(&event.run).ok_or("Completion without original submission.")?;
                    if !self.message_ids.insert(assistant) || !self.completed_runs.insert(event.run) || self.failed_runs.contains(&event.run) || self.held_runs.contains(&event.run) || self.cancelled_runs.contains(&event.run) { return Err("Duplicate or contradictory completion.".into()); }
                    self.view.committed.push(CommittedTurn { message_id: message_id.clone(), prompt: prompt.clone(), reply: Some(reply), failed: false, truncated: false });
                }
                "failed" | "held" | "cancelled" if self.created && event.message.is_none() && event.text.is_none() => {
                    let (message_id, prompt) = self.runs.get(&event.run).ok_or("Terminal event without submission.")?;
                    if self.completed_runs.contains(&event.run) || self.failed_runs.contains(&event.run) || self.held_runs.contains(&event.run) || self.cancelled_runs.contains(&event.run) { return Err("Contradictory terminal replay.".into()); }
                    match event.kind.as_str() {
                        "held" => { self.held_runs.insert(event.run); }
                        "failed" => {
                            self.failed_runs.insert(event.run);
                            self.view.committed.push(CommittedTurn { message_id: message_id.clone(), prompt: prompt.clone(), reply: None, failed: true, truncated: false });
                        }
                        _ => {
                            self.cancelled_runs.insert(event.run);
                            self.view.committed.push(CommittedTurn { message_id: message_id.clone(), prompt: prompt.clone(), reply: None, failed: false, truncated: false });
                        }
                    }
                }
                _ => return Err("Unknown or inconsistent replay event.".into()),
            }
        }
        if after != self.after { return Err("Replay cursor mismatch.".into()); }
        self.view.history_cursor = Some(after.to_string()); self.view.at_history_end = !has_more;
        if has_more && self.pages == 8 { return Err("Replay pagination unfinished at bound.".into()); }
        Ok(())
    }
}

#[cfg(test)]
mod tray_refresh_tests {
    use super::*;

    fn connected() -> BridgeState {
        let mut state = BridgeState::new(true, String::new(), None);
        state.mark_native_ready().unwrap();
        state.connected = true;
        state.view.connection = ConnectionState::Connected;
        state.view.epoch = Some("1".into());
        state
    }

    #[test]
    fn cancel_admission_is_bound_to_one_accepted_submit() {
        let (mut state, ticket, submit) = accepted_cancel_target();
        assert!(state.request_cancel("another submit").is_err());
        assert!(state.request_cancel(&submit).is_ok());
        assert!(state.matches(ticket));
        assert!(state.request_cancel(&submit).is_err());
        assert!(state.take_cancel(Some(RunStatus::Completed)));
        assert!(!state.take_cancel(None));
        assert!(!state.snapshot().unwrap().availability.cancel);
    }

    fn accepted_cancel_target() -> (BridgeState, Ticket, String) {
        let mut state = connected();
        let ticket = state.reserve(Action::Submit("prompt".into())).unwrap();
        state.queued.take();
        let mut record = Record::empty(yokai_types::InstanceId::from_bytes([1; 16]).to_string());
        record.begin("prompt".into()).unwrap();
        let intent = record.intent.as_mut().unwrap();
        intent.phase = Phase::Accepted;
        intent.accepted_run = Some(2);
        state.view.pending = Some(pending(&record.instance, intent));
        state.arm_cancel();
        (state, ticket, intent.submit_command.clone())
    }

    #[test]
    fn late_cancel_during_replay_accepts_only_the_completed_submit() {
        let (mut state, ticket, submit) = accepted_cancel_target();
        assert!(!state.take_cancel(Some(RunStatus::Completed)));
        assert!(state.request_cancel("another submit").is_err());
        assert!(state.request_cancel(&submit).is_ok());
        assert!(!state.snapshot().unwrap().cancel_already_completed);
        assert!(state.matches(ticket));
        assert!(!state.take_cancel(None));
        state.view.pending = None;
        state.finish_cancel(false);
        assert!(state.snapshot().unwrap().cancel_already_completed);
    }

    #[test]
    fn late_cancel_after_replay_returns_the_completed_view() {
        let (mut state, ticket, submit) = accepted_cancel_target();
        assert!(!state.take_cancel(Some(RunStatus::Completed)));
        state.view.pending = None;
        state.finish_cancel(false);
        state.complete_action(ticket);
        assert!(!state.snapshot().unwrap().cancel_already_completed);
        assert!(state.request_cancel(&submit).is_ok());
        let view = state.snapshot().unwrap();
        assert!(view.cancel_already_completed);
        assert!(!view.availability.cancel);
        assert!(state.request_cancel("another submit").is_err());
        state.reserve(Action::Submit("next prompt".into())).unwrap();
        assert!(state.request_cancel(&submit).is_err());
        assert!(!state.snapshot().unwrap().cancel_already_completed);
    }

    #[test]
    fn late_cancel_does_not_hide_definite_or_transport_failure() {
        let (mut state, _, submit) = accepted_cancel_target();
        assert!(!state.take_cancel(Some(RunStatus::Failed)));
        assert!(state.request_cancel(&submit).is_err());

        let (mut state, _, submit) = accepted_cancel_target();
        assert!(!state.take_cancel(Some(RunStatus::Completed)));
        assert!(state.request_cancel(&submit).is_ok());
        state.fail(FailureKind::Transport, WriteCertainty::Unknown, false);
        assert!(state.request_cancel(&submit).is_err());
        let view = state.snapshot().unwrap();
        assert!(view.failure.is_some());
        assert!(!view.cancel_already_completed);
    }

    #[test]
    fn cancelled_replay_preserves_only_the_submitted_prompt() {
        use yokai_ipc::Event;
        let mut replay = Replay::new(yokai_types::InstanceId::from_bytes([1; 16]).to_string());
        let user = yokai_types::MessageId::from_bytes([2; 16]).to_string();
        let assistant = yokai_types::MessageId::from_bytes([3; 16]).to_string();
        let event = |sequence, run, kind: &str, message, text| Event { sequence, run, kind: kind.into(), message, text };
        replay.page(vec![
            event(1, 1, "created", None, None),
            event(2, 2, "submitted", Some(user.clone()), Some("prompt".into())),
            event(3, 2, "cancelled", None, None),
        ], 3, true).unwrap();
        let [saved] = replay.view.committed.as_slice() else { panic!("expected the original prompt"); };
        assert_eq!(saved.message_id, user);
        assert_eq!(saved.prompt, "prompt");
        assert_eq!(saved.reply, None);
        assert!(replay.page(vec![event(4, 2, "completed", Some(assistant), Some("late".into()))], 4, false).is_err());
    }

    #[test]
    fn tray_reopen_blocks_send_before_connection_check() {
        let mut state = connected();
        assert!(state.snapshot().unwrap().availability.submit);

        state.request_tray_refresh();

        let view = state.snapshot().unwrap();
        assert!(matches!(view.connection, ConnectionState::Connecting));
        assert!(!view.availability.submit);
        assert!(state.reserve(Action::Submit("new turn".into())).is_err());
        state.reserve(Action::TrayRefresh).unwrap();
        assert!(!state.snapshot().unwrap().availability.submit);
    }

    #[test]
    fn tray_reopen_does_not_invalidate_an_in_flight_action() {
        let mut state = connected();
        let ticket = state.reserve(Action::SaveDraft("local draft".into())).unwrap();

        state.request_tray_refresh();

        assert!(state.matches(ticket));
        state.queued.take();
        state.busy = false;
        assert!(!state.snapshot().unwrap().availability.submit);
    }

    #[test]
    fn exhausted_supervision_queues_durable_stop_before_quit() {
        let mut state = BridgeState::new(true, String::new(), None);
        state.native_ready = true;
        state.confirm_independent_stopped();
        assert!(matches!(state.snapshot().unwrap().connection, ConnectionState::RuntimeStopped));
        assert!(state.request_quit().unwrap());
        assert!(matches!(state.queued.take(), Some(Action::Shutdown)));
        assert!(!state.begin_window_close(true));
        state.confirm_runtime_stopped();
        state.busy = false;
        assert!(state.begin_window_close(true));
    }

    #[test]
    fn quit_is_accepted_during_a_tray_reconnect() {
        let mut state = connected();
        state.request_tray_refresh();
        let ticket = state.reserve(Action::TrayRefresh).unwrap();
        state.queued.take();

        assert!(!state.request_quit().unwrap());
        assert!(!state.request_quit().unwrap());
        assert!(state.matches(ticket));
        assert!(!state.begin_window_close(true));
        assert!(state.queued.is_none());

        state.view.connection = ConnectionState::Connected;
        state.complete_action(ticket);
        assert!(matches!(state.queued.take(), Some(Action::Shutdown)));
        assert!(!state.snapshot().unwrap().availability.submit);
        assert!(!state.begin_window_close(true));

        state.confirm_runtime_stopped();
        let shutdown_ticket = Ticket { generation: state.generation, revision: state.revision };
        state.complete_action(shutdown_ticket);
        assert!(state.begin_window_close(true));
    }

    #[test]
    fn deferred_quit_does_not_close_after_failed_reconnect() {
        let mut state = connected();
        state.request_tray_refresh();
        state.reserve(Action::TrayRefresh).unwrap();
        state.queued.take();
        state.request_quit().unwrap();

        state.fail(FailureKind::Timeout, WriteCertainty::Unknown, false);
        assert!(state.queued.is_none());
        assert!(matches!(state.snapshot().unwrap().connection, ConnectionState::Blocked));
        assert!(!state.begin_window_close(true));
    }
}
