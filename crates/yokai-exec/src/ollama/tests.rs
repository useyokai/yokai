use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use yokai_types::{AssistantResponse, CommandId, ConversationId, FakeFailure, MAX_RESPONSE_BYTES, MessageId, SubmitMessage};

use super::{MAX_EVENT_BYTES, OllamaModel, read_chat};
use crate::{Cancellation, Chunk, ConversationModel, ModelOutcome};

const WAIT: Duration = Duration::from_secs(5);
const PART: &str = "{\"message\":{\"role\":\"assistant\",\"content\":\"Hello \"},\"done\":false}\n";
const DONE: &str = "{\"message\":{\"role\":\"assistant\",\"content\":\"🦊\"},\"done\":true}\n";

#[test]
fn agent_revision_binds_the_model_and_connection() {
    let revision = |endpoint: &str, model: &str| {
        OllamaModel::new(endpoint.parse().unwrap(), model).unwrap().agent_revision().unwrap()
    };
    let original = revision("127.0.0.1:11434", "model-a");
    assert_eq!(original, revision("127.0.0.1:11434", "model-a"));
    assert_ne!(original, revision("127.0.0.1:11434", "model-b"));
    assert_ne!(original, revision("127.0.0.1:11441", "model-a"));
    assert_eq!(original.as_str().len(), 64);
}

#[test]
fn stalled_ollama_turn_records_failure_and_releases_the_conversation() {
    use crate::{ConversationRuntime, Submission};
    use yokai_types::{ConversationDecision as Decision, CreateConversation, RunState};

    let (address, server) = serve(|mut stream| {
        read_request(&mut stream);
        write!(stream, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/x-ndjson\r\n\r\n{:x}\r\n{PART}\r\n", PART.len()).unwrap();
        stream.flush().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
        let _ = stream.read(&mut [0; 1]);
    });
    let fixture = std::env::temp_dir().join(yokai_platform::random_instance_id().unwrap().to_string());
    std::fs::create_dir(&fixture).unwrap();
    let instance = yokai_store::create_instance(&fixture).unwrap();
    let mut runtime = ConversationRuntime::with_model(instance, OllamaModel::new(address, "local-test:tag").unwrap());
    let client = runtime.handle();
    let conversation = ConversationId::from_bytes([1; 16]);
    let deadline = || Instant::now() + Duration::from_secs(10);
    assert!(matches!(client.create_conversation(CreateConversation {
        command_id: CommandId::new("deadline-create").unwrap(), conversation_id: conversation,
    }, deadline()).unwrap(), Decision::Created { .. }));
    let Submission::Streaming { ticket, stream } = client.submit_message(
        request(), MessageId::from_bytes([3; 16]), deadline(),
    ).unwrap() else { panic!("expected an admitted turn"); };
    assert_eq!(stream.progress.recv_timeout(WAIT).unwrap().text, "Hello ");
    assert_eq!(stream.completion.wait(Instant::now() + Duration::from_secs(15)).unwrap(),
        Decision::Failed { run_id: ticket.run_id, reason: FakeFailure::Adapter });
    assert_eq!(client.read_conversation(conversation, deadline()).unwrap().unwrap().latest_run,
        Some((ticket.run_id, RunState::Failed)));
    server.join().unwrap();
    let next = SubmitMessage::new(CommandId::new("deadline-next").unwrap(), conversation,
        MessageId::from_bytes([4; 16]), "Another prompt").unwrap();
    assert!(matches!(client.submit_message(next, MessageId::from_bytes([5; 16]), deadline()).unwrap(),
        Submission::Streaming { .. }));
    runtime.close(deadline()).unwrap();
}

fn serve(handler: impl FnOnce(TcpStream) + Send + 'static) -> (SocketAddr, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = thread::spawn(move || {
        let deadline = Instant::now() + WAIT;
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("accept the test request: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.set_write_timeout(Some(WAIT)).unwrap();
        handler(stream);
    });
    (address, server)
}

fn read_request(stream: &mut TcpStream) -> Value {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line, "POST /api/chat HTTP/1.1\r\n");
    let mut content_length = None;
    loop {
        line.clear();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        if name.eq_ignore_ascii_case("content-length") {
            content_length = Some(value.trim().parse().unwrap());
        }
    }
    let mut body = vec![0; content_length.expect("request body size")];
    reader.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn request() -> SubmitMessage {
    SubmitMessage::new(
        CommandId::new("ollama-test").unwrap(),
        ConversationId::from_bytes([1; 16]),
        MessageId::from_bytes([2; 16]),
        "Say hello",
    ).unwrap()
}

#[test]
fn streams_before_completion_and_returns_the_full_text() {
    let (finish, may_finish) = mpsc::channel();
    let (address, server) = serve(move |mut stream| {
        assert_eq!(read_request(&mut stream), json!({
            "model": "local-test:tag",
            "messages": [{ "role": "user", "content": "Say hello" }],
            "stream": true,
        }));
        write!(stream, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/x-ndjson\r\n\r\n{:x}\r\n{PART}\r\n", PART.len()).unwrap();
        may_finish.recv_timeout(WAIT).unwrap();
        write!(stream, "{:x}\r\n{DONE}\r\n0\r\n\r\n", DONE.len()).unwrap();
    });
    let model = OllamaModel::new(address, "local-test:tag").unwrap();
    let assistant_id = MessageId::from_bytes([3; 16]);
    let (sender, receiver) = mpsc::sync_channel(2);
    let worker = thread::spawn(move || model.run(&request(), assistant_id, &sender, Instant::now() + WAIT));
    assert_eq!(receiver.recv_timeout(WAIT).unwrap(), Chunk { index: 0, text: "Hello ".into() });
    finish.send(()).unwrap();
    assert_eq!(receiver.recv_timeout(WAIT).unwrap(), Chunk { index: 1, text: "🦊".into() });
    let outcome = worker.join().unwrap();
    server.join().unwrap();
    assert_eq!(outcome, Some(ModelOutcome::Response(AssistantResponse::new(assistant_id, "Hello 🦊").unwrap())));
}

#[test]
fn incomplete_and_failed_streams_never_return_a_reply() {
    for (tail, expected) in [("", FakeFailure::InvalidResponse), ("{\"error\":\"model failed\"}\n", FakeFailure::Adapter)] {
        let (address, server) = serve(move |mut stream| {
            read_request(&mut stream);
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/x-ndjson\r\n\r\n{PART}{tail}", PART.len() + tail.len()).unwrap();
        });
        let model = OllamaModel::new(address, "local-test").unwrap();
        let (sender, receiver) = mpsc::sync_channel(2);
        let result = model.run(&request(), MessageId::from_bytes([3; 16]), &sender, Instant::now() + WAIT);
        server.join().unwrap();
        assert_eq!(result, Some(ModelOutcome::Failed(expected)));
        assert_eq!(receiver.try_recv().unwrap().text, "Hello ");
    }
}

#[test]
fn cancellation_interrupts_a_stalled_body() {
    let (address, server) = serve(|mut stream| {
        read_request(&mut stream);
        write!(stream, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/x-ndjson\r\n\r\n{:x}\r\n{PART}\r\n", PART.len()).unwrap();
        let received = stream.read(&mut [0; 1]);
        assert!(matches!(received, Ok(0)) || received.is_err_and(|e| e.kind() == io::ErrorKind::ConnectionReset));
    });
    let model = OllamaModel::new(address, "local-test").unwrap();
    let (progress, chunks) = mpsc::sync_channel(1);
    let (terminal, result) = mpsc::sync_channel(1);
    let cancel = std::sync::Arc::new(Cancellation::default());
    let worker_cancel = cancel.clone();
    let worker = thread::spawn(move || {
        terminal.send(model.run_cancellable(&request(), MessageId::from_bytes([3; 16]), &progress,
            Instant::now() + WAIT, &worker_cancel)).unwrap();
    });
    assert_eq!(chunks.recv_timeout(WAIT).unwrap().text, "Hello ");
    cancel.cancel();
    assert_eq!(result.recv_timeout(Duration::from_secs(2)).unwrap(), None);
    worker.join().unwrap();
    server.join().unwrap();
}

#[test]
fn rejects_nonlocal_endpoints_and_refuses_to_follow_redirects() {
    assert!(OllamaModel::new("192.0.2.1:11434".parse().unwrap(), "local-test").is_err());
    let redirect = TcpListener::bind("127.0.0.1:0").unwrap();
    redirect.set_nonblocking(true).unwrap();
    let target = redirect.local_addr().unwrap();
    let (address, server) = serve(move |mut stream| {
        read_request(&mut stream);
        write!(stream, "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{target}/api/chat\r\nContent-Length: 0\r\n\r\n").unwrap();
    });
    let model = OllamaModel::new(address, "local-test").unwrap();
    let (sender, _receiver) = mpsc::sync_channel(1);
    let result = model.run(&request(), MessageId::from_bytes([3; 16]), &sender, Instant::now() + WAIT);
    server.join().unwrap();
    assert_eq!(result, Some(ModelOutcome::Failed(FakeFailure::Adapter)));
    assert_eq!(redirect.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn rejects_oversized_events_and_replies_before_sending_them() {
    let (sender, receiver) = mpsc::sync_channel(1);
    let assistant_id = MessageId::from_bytes([3; 16]);
    let deadline = Instant::now() + WAIT;
    let oversized_event = vec![b' '; MAX_EVENT_BYTES as usize + 1];
    let oversized_reply = serde_json::to_vec(&json!({
        "message": { "role": "assistant", "content": "x".repeat(MAX_RESPONSE_BYTES + 1) },
        "done": true,
    })).unwrap();
    for input in [oversized_event, oversized_reply] {
        assert_eq!(read_chat(input.as_slice(), assistant_id, &sender, deadline), Err(FakeFailure::InvalidResponse));
    }
    assert!(matches!(receiver.try_recv(), Err(mpsc::TryRecvError::Empty)));
}
