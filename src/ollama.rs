use std::time::Duration;

use super::{Message, Role};

const CHAT_URL: &str = "http://127.0.0.1:11434/api/chat";
const MODEL: &str = "qwen2.5-coder:1.5b";
const MAX_HISTORY_MESSAGES: usize = 8;

#[derive(serde::Deserialize)]
pub(super) struct ChatMessage {
    pub(super) content: String,
}

#[derive(serde::Deserialize)]
pub(super) struct ChatResponse {
    pub(super) message: ChatMessage,
    pub(super) prompt_eval_count: Option<u64>,
    pub(super) eval_count: Option<u64>,
    pub(super) total_duration: Option<u64>,
}

pub(super) fn ask_ollama(
    history: &[Message],
    prompt: &str,
) -> Result<ChatResponse, reqwest::Error> {
    request_chat(CHAT_URL, Duration::from_secs(120), history, prompt)
}

fn request_chat(
    endpoint: &str,
    timeout: Duration,
    history: &[Message],
    prompt: &str,
) -> Result<ChatResponse, reqwest::Error> {
    let start = history.len().saturating_sub(MAX_HISTORY_MESSAGES);
    let mut messages = Vec::new();

    for message in &history[start..] {
        let role = match message.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        messages.push(serde_json::json!({
            "role": role,
            "content": &message.text,
        }));
    }
    messages.push(serde_json::json!({"role": "user", "content": prompt}));

    let body = serde_json::json!({
        "model": MODEL,
        "messages": messages,
        "stream": false,
    });
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(timeout)
        .build()?;
    client
        .post(endpoint)
        .json(&body)
        .send()?
        .error_for_status()?
        .json()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::{ChatResponse, Message, Role, request_chat};

    const TEST_TIMEOUT: Duration = Duration::from_secs(5);

    #[test]
    fn decodes_assistant_reply() {
        //testing valid reply decoding
        let json = r#"{"message":{"content":"hello"}}"#;
        let reply = serde_json::from_str::<ChatResponse>(json)
            .expect("response with message content should decode");

        assert_eq!(reply.message.content, "hello");
    }

    #[test]
    fn rejects_response_without_message_content() {
        //a required field is missing
        let json = r#"{"message":{}}"#;

        assert!(serde_json::from_str::<ChatResponse>(json).is_err());
    }

    #[test]
    fn sends_recent_turns_and_reads_usage() {
        let history: Vec<_> = (0..10)
            .map(|index| Message {
                role: if index % 2 == 0 {
                    Role::User
                } else {
                    Role::Assistant
                },
                text: format!("message {index}"),
            })
            .collect();
        let (endpoint, server) = mock_server(
            "200 OK",
            r#"{"message":{"content":"hello"},"prompt_eval_count":12,"eval_count":2,"total_duration":3000000}"#,
        );

        let reply = request_chat(&endpoint, TEST_TIMEOUT, &history, "follow-up");
        let body = server.join().expect("mock server should finish");
        let reply = reply.expect("mock response should decode");
        let mut expected: Vec<_> = (2..10)
            .map(|index| {
                let role = if index % 2 == 0 { "user" } else { "assistant" };
                json!({"role": role, "content": format!("message {index}")})
            })
            .collect();
        expected.push(json!({"role": "user", "content": "follow-up"}));

        assert_eq!(body["model"], "qwen2.5-coder:1.5b");
        assert_eq!(body["stream"], false);
        assert_eq!(body["messages"], json!(expected));
        assert_eq!(reply.message.content, "hello");
        assert_eq!(reply.prompt_eval_count, Some(12));
        assert_eq!(reply.eval_count, Some(2));
        assert_eq!(reply.total_duration, Some(3_000_000));
    }

    #[test]
    fn reports_backend_http_error() {
        let (endpoint, server) = mock_server("503 Service Unavailable", "{}");
        let reply = request_chat(&endpoint, TEST_TIMEOUT, &[], "hello");
        server.join().expect("mock server should finish");

        assert!(
            matches!(reply, Err(error) if error.status().is_some_and(|status| status.as_u16() == 503))
        );
    }

    #[test]
    fn reports_connection_failure() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("reserve a test port");
        let endpoint = format!("http://{}/api/chat", listener.local_addr().unwrap());
        drop(listener);

        let reply = request_chat(&endpoint, TEST_TIMEOUT, &[], "hello");
        assert!(matches!(reply, Err(error) if error.is_connect()));
    }

    fn mock_server(
        status: &'static str,
        body: &'static str,
    ) -> (String, thread::JoinHandle<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let endpoint = format!("http://{}/api/chat", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let server = thread::spawn(move || {
            let deadline = Instant::now() + TEST_TIMEOUT;
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("mock server could not accept request: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(TEST_TIMEOUT)).unwrap();
            stream.set_write_timeout(Some(TEST_TIMEOUT)).unwrap();

            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), "POST /api/chat HTTP/1.1");
            let mut content_length = None;
            loop {
                line.clear();
                assert_ne!(
                    reader.read_line(&mut line).unwrap(),
                    0,
                    "incomplete HTTP headers"
                );
                if line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    content_length = Some(value.trim().parse().unwrap());
                }
            }
            let mut request_body = vec![0; content_length.expect("request content length")];
            reader.read_exact(&mut request_body).unwrap();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            )
            .unwrap();
            serde_json::from_slice(&request_body).expect("request JSON")
        });
        (endpoint, server)
    }
}
