//! Bounded text streaming from an explicitly selected, local Ollama server.

use std::io::{self, BufRead, BufReader, Read};
use std::net::SocketAddr;
use std::sync::mpsc::SyncSender;
use std::time::Instant;

use serde::Deserialize;
use yokai_types::{AssistantResponse, FakeFailure, MAX_CHUNK_BYTES, MAX_RESPONSE_BYTES, MessageId, SubmitMessage};

use crate::{Cancellation, Chunk, ConversationModel, ModelOutcome, conversation::{DIRECT_INSTRUCTIONS_REVISION, send_progress}};

// A single JSON event can escape every response byte and include metadata.
const MAX_EVENT_BYTES: u64 = (6 * MAX_RESPONSE_BYTES + 16 * 1024) as u64;
const MAX_STREAM_BYTES: u64 = 8 * 1024 * 1024;

/// The caller selects the model on a trusted, local-only Ollama server.
/// Disable Ollama's cloud features before sending prompts to that server.
#[derive(Clone)]
pub struct OllamaModel {
    endpoint: SocketAddr,
    model: String,
}

impl OllamaModel {
    pub fn new(endpoint: SocketAddr, model: impl Into<String>) -> io::Result<Self> {
        let model = model.into();
        if !endpoint.ip().is_loopback() || endpoint.port() == 0 || model.trim().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Ollama requires a loopback endpoint and an explicit model",
            ));
        }
        Ok(Self { endpoint, model })
    }

    fn chat(
        &self,
        text: &str,
        assistant_id: MessageId,
        progress: &SyncSender<Chunk>,
        deadline: Instant,
        cancellation: &Cancellation,
    ) -> Result<AssistantResponse, FakeFailure> {
        let body = serde_json::to_vec(&serde_json::json!({
            "model": self.model,
            "messages": [{ "role": "user", "content": text }],
            "stream": true,
        })).map_err(|_| FakeFailure::Adapter)?;
        let timeout = deadline.saturating_duration_since(Instant::now());
        if timeout.is_zero() {
            return Err(FakeFailure::Adapter);
        }

        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(timeout))
            .build()
            .into();
        if !cancellation.register(&agent) {
            return Err(FakeFailure::Adapter);
        }
        let response = agent.post(format!("http://{}/api/chat", self.endpoint))
            .header("content-type", "application/json")
            .header("accept", "application/x-ndjson")
            .send(body.as_slice())
            .map_err(|_| FakeFailure::Adapter)?;
        if response.status().as_u16() != 200 {
            return Err(FakeFailure::Adapter);
        }
        let media_type = response.headers().get("content-type")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next());
        if !media_type.is_some_and(|value| value.trim().eq_ignore_ascii_case("application/x-ndjson")) {
            return Err(FakeFailure::InvalidResponse);
        }
        read_chat_controlled(BufReader::new(response.into_body().into_reader()), assistant_id, progress, deadline, cancellation)
    }
}

impl ConversationModel for OllamaModel {
    fn agent_revision(&self) -> Option<yokai_store::AgentRevision> {
        Some(yokai_store::AgentRevision::for_model(
            DIRECT_INSTRUCTIONS_REVISION, "ollama", &self.endpoint.to_string(), &self.model,
        ))
    }

    fn run(
        &self,
        request: &SubmitMessage,
        assistant_id: MessageId,
        progress: &SyncSender<Chunk>,
        deadline: Instant,
    ) -> Option<ModelOutcome> {
        self.run_cancellable(request, assistant_id, progress, deadline, &Cancellation::default())
    }

    fn run_cancellable(
        &self, request: &SubmitMessage, assistant_id: MessageId, progress: &SyncSender<Chunk>,
        deadline: Instant, cancellation: &Cancellation,
    ) -> Option<ModelOutcome> {
        let result = self.chat(request.text(), assistant_id, progress, deadline, cancellation);
        if cancellation.is_cancelled() {
            return None;
        }
        if Instant::now() >= deadline {
            return Some(ModelOutcome::Failed(FakeFailure::Adapter));
        }
        Some(match result {
            Ok(response) => ModelOutcome::Response(response),
            Err(reason) => ModelOutcome::Failed(reason),
        })
    }
}

#[derive(Deserialize)]
struct ChatEvent {
    done: Option<bool>,
    message: Option<ChatMessage>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[cfg(test)]
fn read_chat(
    reader: impl BufRead,
    assistant_id: MessageId,
    progress: &SyncSender<Chunk>,
    deadline: Instant,
) -> Result<AssistantResponse, FakeFailure> {
    read_chat_controlled(reader, assistant_id, progress, deadline, &Cancellation::default())
}

fn read_chat_controlled(
    reader: impl BufRead,
    assistant_id: MessageId,
    progress: &SyncSender<Chunk>,
    deadline: Instant,
    cancellation: &Cancellation,
) -> Result<AssistantResponse, FakeFailure> {
    let mut stream = reader.take(MAX_STREAM_BYTES);
    let mut line = Vec::new();
    let mut reply = String::new();
    let mut index = 0;
    loop {
        if cancellation.is_cancelled() || Instant::now() >= deadline {
            return Err(FakeFailure::Adapter);
        }
        line.clear();
        let count = (&mut stream).take(MAX_EVENT_BYTES + 1).read_until(b'\n', &mut line)
            .map_err(|_| FakeFailure::Adapter)?;
        if count == 0 || count as u64 > MAX_EVENT_BYTES {
            return Err(FakeFailure::InvalidResponse);
        }
        let event: ChatEvent = serde_json::from_slice(&line).map_err(|_| FakeFailure::InvalidResponse)?;
        if event.error.is_some() {
            return Err(FakeFailure::Adapter);
        }
        let done = event.done.ok_or(FakeFailure::InvalidResponse)?;
        let content = match event.message.as_ref() {
            Some(message) if message.role == "assistant" => message.content.as_str(),
            None if done => "",
            _ => return Err(FakeFailure::InvalidResponse),
        };
        if reply.len() + content.len() > MAX_RESPONSE_BYTES {
            return Err(FakeFailure::InvalidResponse);
        }
        reply.push_str(content);
        let mut remaining = content;
        while !remaining.is_empty() {
            let end = remaining.floor_char_boundary(MAX_CHUNK_BYTES.min(remaining.len()));
            let (part, rest) = remaining.split_at(end);
            send_progress(progress, Chunk { index, text: part.to_owned() }, deadline, || {})?;
            index += 1;
            remaining = rest;
        }
        if done {
            return AssistantResponse::new(assistant_id, &reply).map_err(|_| FakeFailure::InvalidResponse);
        }
    }
}

#[cfg(test)]
mod tests;
