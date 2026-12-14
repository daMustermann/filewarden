//! Talking to an OpenAI-compatible endpoint: `POST {base}/chat/completions`, with
//! streaming, tool calls and images.
//!
//! Nothing here knows about files. The client takes a request and gives an answer,
//! so it can be tested against a local server and used from a background thread.

use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

use serde_json::{json, Value};

use crate::types::{ChatRequest, ChatResponse, Role, ToolCall};

/// What went wrong, in words the interface can show. The status is kept so the
/// caller can tell "wrong key" from "server is busy".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiError {
    pub message: String,
    pub status: Option<u16>,
}

impl AiError {
    pub fn new(message: impl Into<String>, status: Option<u16>) -> Self {
        Self { message: message.into(), status }
    }

    pub fn retryable(&self) -> bool {
        matches!(self.status, Some(408 | 409 | 425 | 429 | 500 | 502 | 503 | 504)) || self.status.is_none()
    }

    /// A short line for the panel's status bar.
    pub fn short(&self) -> String {
        match self.status {
            Some(401 | 403) => format!("{} (check the API key)", self.message),
            Some(code) => format!("{} (HTTP {code})", self.message),
            None => self.message.clone(),
        }
    }
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AiError {}

/// A client for one endpoint and one model. Cheap to clone: the HTTP agent pools.
#[derive(Clone)]
pub struct Client {
    base_url: String,
    api_key: String,
    agent: ureq::Agent,
    retries: u32,
}

const MAX_ERROR_BODY: usize = 2_000;

impl Client {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(120)))
            .timeout_global(None)
            .http_status_as_error(false)
            .build()
            .into();
        Self { base_url: base_url.into(), api_key: api_key.into(), agent, retries: 2 }
    }

    pub fn with_retries(mut self, retries: u32) -> Self {
        self.retries = retries;
        self
    }

    /// The part before `/chat/completions` and `/models`: a bare host gets `/v1`.
    fn root(&self) -> Result<String, AiError> {
        let base = self.base_url.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err(AiError::new("no endpoint is set", None));
        }
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err(AiError::new("the endpoint must start with http:// or https://", None));
        }
        let base = base.strip_suffix("/chat/completions").unwrap_or(base);
        if base.ends_with("/v1") { Ok(base.to_string()) } else { Ok(format!("{base}/v1")) }
    }

    /// The URL the request goes to. A bare host gets `/v1`, a `/v1` gets the rest.
    pub fn endpoint(&self) -> Result<String, AiError> {
        Ok(format!("{}/chat/completions", self.root()?))
    }

    /// The models the endpoint names (`GET /v1/models`), sorted and without duplicates.
    /// A local server that has no list returns an error the panel shows.
    pub fn models(&self) -> Result<Vec<String>, AiError> {
        let url = format!("{}/models", self.root()?);
        let mut get = self.agent.get(&url);
        if !self.api_key.trim().is_empty() {
            get = get.header("Authorization", format!("Bearer {}", self.api_key.trim()));
        }
        let mut resp = get
            .call()
            .map_err(|e| AiError::new(format!("the endpoint did not answer: {e}"), None))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(AiError::new(error_text(&text), Some(status)));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| AiError::new(format!("the model list is not JSON: {e}"), Some(status)))?;
        let list = v
            .get("data")
            .or_else(|| v.get("models"))
            .and_then(Value::as_array)
            .ok_or_else(|| AiError::new("the answer has no model list", Some(status)))?;
        let mut out: Vec<String> = list
            .iter()
            .filter_map(|m| m.get("id").or_else(|| m.get("name")).and_then(Value::as_str))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        out.sort_by_key(|s| s.to_ascii_lowercase());
        out.dedup();
        Ok(out)
    }

    /// One answer, no streaming: the text and any tool calls are complete when it returns.
    pub fn chat(&self, request: &ChatRequest) -> Result<ChatResponse, AiError> {
        let url = self.endpoint()?;
        let mut body = request.to_json();
        body["stream"] = Value::Bool(false);
        let bytes = serde_json::to_vec(&body).map_err(|e| AiError::new(format!("request: {e}"), None))?;
        let mut attempt = 0;
        loop {
            let mut post = self.agent.post(&url).header("Content-Type", "application/json");
            if !self.api_key.trim().is_empty() {
                post = post.header("Authorization", format!("Bearer {}", self.api_key.trim()));
            }
            match post.send(bytes.as_slice()) {
                Ok(mut resp) => {
                    let status = resp.status().as_u16();
                    let text = resp.body_mut().read_to_string().unwrap_or_default();
                    if !(200..300).contains(&status) {
                        let err = AiError::new(error_text(&text), Some(status));
                        if err.retryable() && attempt < self.retries {
                            attempt += 1;
                            std::thread::sleep(Duration::from_millis(150 * u64::from(attempt)));
                            continue;
                        }
                        return Err(err);
                    }
                    return parse_response(&text);
                }
                Err(e) => {
                    let err = AiError::new(format!("the endpoint did not answer: {e}"), None);
                    if attempt < self.retries {
                        attempt += 1;
                        std::thread::sleep(Duration::from_millis(150 * u64::from(attempt)));
                        continue;
                    }
                    return Err(err);
                }
            }
        }
    }

    /// One answer, streamed. `on_text` is called with each piece as it arrives, on
    /// this thread. The returned value is the whole answer, tool calls included.
    pub fn chat_streaming(&self, request: &ChatRequest, on_text: &mut dyn FnMut(&str)) -> Result<ChatResponse, AiError> {
        let url = self.endpoint()?;
        let mut body = request.to_json();
        body["stream"] = Value::Bool(true);
        let bytes = serde_json::to_vec(&body).map_err(|e| AiError::new(format!("request: {e}"), None))?;
        let mut attempt = 0;
        let mut emitted = false;
        loop {
            let mut post = self.agent.post(&url).header("Content-Type", "application/json");
            if !self.api_key.trim().is_empty() {
                post = post.header("Authorization", format!("Bearer {}", self.api_key.trim()));
            }
            let mut resp = match post.send(bytes.as_slice()) {
                Ok(r) => r,
                Err(e) => {
                    if !emitted && attempt < self.retries {
                        attempt += 1;
                        std::thread::sleep(Duration::from_millis(150 * u64::from(attempt)));
                        continue;
                    }
                    return Err(AiError::new(format!("the endpoint did not answer: {e}"), None));
                }
            };
            let status = resp.status().as_u16();
            if !(200..300).contains(&status) {
                let text = resp.body_mut().read_to_string().unwrap_or_default();
                let err = AiError::new(error_text(&text), Some(status));
                if !emitted && err.retryable() && attempt < self.retries {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(150 * u64::from(attempt)));
                    continue;
                }
                return Err(err);
            }
            let streamed = upstream_is_events(&resp);
            if !streamed {
                // Some "compatible" servers ignore `stream` and send one JSON body.
                let text = resp.body_mut().read_to_string().unwrap_or_default();
                let answer = parse_response(&text)?;
                if !answer.text.is_empty() {
                    on_text(&answer.text);
                }
                return Ok(answer);
            }
            let reader = resp.body_mut().as_reader();
            match read_events(reader, on_text) {
                Ok(answer) => return Ok(answer),
                Err(e) if !emitted && e.retryable() && attempt < self.retries => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(150 * u64::from(attempt)));
                }
                Err(e) => return Err(e),
            }
            // (a retry after any text would show the answer twice)
            emitted = true;
        }
    }
}

fn upstream_is_events(resp: &ureq::http::Response<ureq::Body>) -> bool {
    resp.headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("text/event-stream"))
}

fn error_text(body: &str) -> String {
    let short: String = body.chars().take(MAX_ERROR_BODY).collect();
    if let Ok(v) = serde_json::from_str::<Value>(&short) {
        if let Some(m) = v.pointer("/error/message").and_then(Value::as_str) {
            return m.to_string();
        }
        if let Some(m) = v.get("message").and_then(Value::as_str) {
            return m.to_string();
        }
    }
    let trimmed = short.trim();
    if trimmed.is_empty() {
        "the endpoint refused the request".into()
    } else {
        trimmed.to_string()
    }
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

fn calls_of(v: &Value) -> Vec<ToolCall> {
    v.as_array()
        .map(|a| {
            a.iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    let name = c.pointer("/function/name").and_then(Value::as_str)?.to_string();
                    let args = c.pointer("/function/arguments").cloned().unwrap_or_else(|| json!({}));
                    let arguments = match args {
                        Value::String(s) => s,
                        other => other.to_string(),
                    };
                    let id = c.get("id").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("call_{i}"));
                    Some(ToolCall { id, name, arguments })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn usage_of(v: &Value, out: &mut ChatResponse) {
    out.prompt_tokens = v.pointer("/usage/prompt_tokens").and_then(Value::as_u64);
    out.completion_tokens = v.pointer("/usage/completion_tokens").and_then(Value::as_u64);
}

fn parse_response(body: &str) -> Result<ChatResponse, AiError> {
    let v: Value = serde_json::from_str(body).map_err(|e| AiError::new(format!("the answer is not JSON: {e}"), None))?;
    if let Some(err) = v.get("error") {
        return Err(AiError::new(error_text(&err.to_string()), None));
    }
    let choice = v.pointer("/choices/0").ok_or_else(|| AiError::new("the answer has no choices", None))?;
    let mut out = ChatResponse {
        text: text_of(&choice.pointer("/message/content").cloned().unwrap_or(Value::Null)),
        tool_calls: calls_of(choice.pointer("/message/tool_calls").unwrap_or(&Value::Null)),
        finish_reason: choice.get("finish_reason").and_then(Value::as_str).map(str::to_string),
        ..ChatResponse::default()
    };
    usage_of(&v, &mut out);
    Ok(out)
}

/// One tool call being put together from SSE fragments.
#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

/// Reads an event stream to its end, calling `on_text` for every text piece.
fn read_events(reader: impl Read, on_text: &mut dyn FnMut(&str)) -> Result<ChatResponse, AiError> {
    let mut out = ChatResponse::default();
    let mut calls: Vec<PartialCall> = Vec::new();
    let mut saw_event = false;
    for line in BufReader::new(reader).lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => return Err(AiError::new(format!("the stream broke: {e}"), None)),
        };
        let Some(payload) = line.strip_prefix("data:") else { continue };
        let payload = payload.trim();
        if payload.is_empty() {
            continue;
        }
        saw_event = true;
        if payload == "[DONE]" {
            break;
        }
        let v: Value = match serde_json::from_str(payload) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(err) = v.get("error") {
            return Err(AiError::new(error_text(&err.to_string()), None));
        }
        usage_of(&v, &mut out);
        let Some(choice) = v.pointer("/choices/0") else { continue };
        if let Some(delta) = choice.get("delta") {
            if let Some(s) = delta.get("content").and_then(Value::as_str) {
                if !s.is_empty() {
                    out.text.push_str(s);
                    on_text(s);
                }
            }
            if let Some(list) = delta.get("tool_calls").and_then(Value::as_array) {
                for c in list {
                    let ix = c.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    while calls.len() <= ix {
                        calls.push(PartialCall::default());
                    }
                    let slot = &mut calls[ix];
                    if let Some(id) = c.get("id").and_then(Value::as_str) {
                        if !id.is_empty() {
                            slot.id = id.to_string();
                        }
                    }
                    if let Some(name) = c.pointer("/function/name").and_then(Value::as_str) {
                        slot.name.push_str(name);
                    }
                    if let Some(args) = c.pointer("/function/arguments").and_then(Value::as_str) {
                        slot.arguments.push_str(args);
                    }
                }
            }
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            out.finish_reason = Some(reason.to_string());
        }
    }
    if !saw_event {
        return Err(AiError::new("the endpoint sent no events", None));
    }
    out.tool_calls = calls
        .into_iter()
        .enumerate()
        .filter(|(_, c)| !c.name.is_empty())
        .map(|(i, c)| ToolCall {
            id: if c.id.is_empty() { format!("call_{i}") } else { c.id },
            name: c.name,
            arguments: if c.arguments.trim().is_empty() { "{}".into() } else { c.arguments },
        })
        .collect();
    Ok(out)
}

/// The model's own name, for the panel: the request's model string.
pub fn model_label(request: &ChatRequest) -> String {
    if request.model.trim().is_empty() {
        "the endpoint's default model".into()
    } else {
        request.model.clone()
    }
}

/// Whether a message is the assistant's own, which the history check uses.
pub fn is_assistant(role: Role) -> bool {
    role == Role::Assistant
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Message, Part, ToolDef};
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::mpsc;

    fn read_request(s: &mut std::net::TcpStream) -> String {
        let mut raw = Vec::new();
        let mut buf = [0u8; 1024];
        loop {
            let n = s.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&raw[..pos]).to_string();
                let len = head
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().ok()).flatten())
                    .unwrap_or(0);
                while raw.len() < pos + 4 + len {
                    let n = s.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                return String::from_utf8_lossy(&raw).to_string();
            }
        }
        String::from_utf8_lossy(&raw).to_string()
    }

    fn reply(s: &mut std::net::TcpStream, status: u16, content_type: &str, body: &str) {
        let resp = format!(
            "HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = s.write_all(resp.as_bytes());
    }

    /// A server that answers with `answers` in order, one connection each.
    fn server(answers: Vec<(u16, &'static str, String)>) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (status, ct, body) in answers {
                let Ok((mut s, _)) = listener.accept() else { return };
                let req = read_request(&mut s);
                let _ = tx.send(req);
                reply(&mut s, status, ct, &body);
            }
        });
        (format!("http://{addr}/v1"), rx)
    }

    fn json_answer(text: &str) -> String {
        serde_json::json!({
            "choices": [{ "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 3 }
        })
        .to_string()
    }

    fn sse(deltas: &[Value]) -> String {
        let mut s = String::new();
        for d in deltas {
            s.push_str(&format!("data: {}\n\n", d));
        }
        s.push_str("data: [DONE]\n\n");
        s
    }

    #[test]
    fn a_plain_answer_is_read() {
        let (url, _rx) = server(vec![(200, "application/json", json_answer("Hello"))]);
        let c = Client::new(url, "").with_retries(0);
        let out = c.chat(&ChatRequest::new("m", vec![Message::user("hi")])).unwrap();
        assert_eq!(out.text, "Hello");
        assert_eq!(out.completion_tokens, Some(3));
    }

    #[test]
    fn streamed_text_arrives_in_pieces_and_is_collected() {
        let deltas = vec![
            json!({"choices":[{"delta":{"content":"Hel"}}]}),
            json!({"choices":[{"delta":{"content":"lo"}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
        ];
        let (url, _rx) = server(vec![(200, "text/event-stream", sse(&deltas))]);
        let c = Client::new(url, "").with_retries(0);
        let mut seen = String::new();
        let out = c
            .chat_streaming(&ChatRequest::new("m", vec![Message::user("hi")]), &mut |s| seen.push_str(s))
            .unwrap();
        assert_eq!(seen, "Hello");
        assert_eq!(out.text, "Hello");
        assert_eq!(out.finish_reason.as_deref(), Some("stop"));
    }

    #[test]
    fn streamed_tool_calls_are_put_together_by_index() {
        let deltas = vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"fs_list","arguments":"{\"pa"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\".\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
        ];
        let (url, _rx) = server(vec![(200, "text/event-stream", sse(&deltas))]);
        let c = Client::new(url, "").with_retries(0);
        let out = c.chat_streaming(&ChatRequest::new("m", vec![Message::user("hi")]), &mut |_| {}).unwrap();
        assert_eq!(out.tool_calls.len(), 1);
        assert_eq!(out.tool_calls[0].name, "fs_list");
        assert_eq!(out.tool_calls[0].args().unwrap()["path"], ".");
    }

    #[test]
    fn a_busy_server_is_tried_again() {
        let (url, rx) = server(vec![(429, "application/json", "{\"error\":{\"message\":\"busy\"}}".into()), (200, "application/json", json_answer("ok"))]);
        let c = Client::new(url, "").with_retries(2);
        let out = c.chat(&ChatRequest::new("m", vec![Message::user("hi")])).unwrap();
        assert_eq!(out.text, "ok");
        drop(rx);
    }

    #[test]
    fn the_request_carries_the_key_tools_and_the_image() {
        let (url, rx) = server(vec![(200, "application/json", json_answer("seen"))]);
        let c = Client::new(url, "sk-test").with_retries(0);
        let req = ChatRequest::new(
            "vision-model",
            vec![Message::user_with(vec![Part::text("what is this?"), Part::image("image/png", "iVBORw0KGgo=")])],
        )
        .with_tools(vec![ToolDef {
            name: "fs_list".into(),
            description: "list a folder".into(),
            parameters: json!({"type":"object","properties":{"path":{"type":"string"}}}),
        }]);
        c.chat(&req).unwrap();
        let raw = rx.recv().unwrap();
        assert!(raw.to_ascii_lowercase().contains("authorization: bearer sk-test"));
        assert!(raw.contains("\"tools\""));
        assert!(raw.contains("data:image/png;base64,iVBORw0KGgo="));
        assert!(raw.contains("\"stream\":false"));
    }

    #[test]
    fn the_model_list_is_read_and_sorted() {
        let body = "{\"data\":[{\"id\":\"qwen3.5-2b\"},{\"id\":\"llama3.2\"},{\"id\":\"qwen3.5-2b\"}]}";
        let (url, rx) = server(vec![(200, "application/json", body.into())]);
        let c = Client::new(url, "").with_retries(0);
        assert_eq!(c.models().unwrap(), vec!["llama3.2", "qwen3.5-2b"]);
        let raw = rx.recv().unwrap();
        assert!(raw.starts_with("GET /v1/models"), "{raw}");
    }

    #[test]
    fn a_bare_host_and_a_v1_url_both_get_the_route() {
        let bare = Client::new("http://127.0.0.1:8080", "");
        assert_eq!(bare.endpoint().unwrap(), "http://127.0.0.1:8080/v1/chat/completions");
        let v1 = Client::new("https://api.example.com/v1/", "k");
        assert_eq!(v1.endpoint().unwrap(), "https://api.example.com/v1/chat/completions");
        let full = Client::new("https://api.example.com/v1/chat/completions", "k");
        assert_eq!(full.endpoint().unwrap(), "https://api.example.com/v1/chat/completions");
        assert!(Client::new("", "").endpoint().is_err());
        assert!(Client::new("groq.com", "").endpoint().is_err());
    }

    #[test]
    fn an_http_error_keeps_the_providers_message() {
        let (url, _rx) = server(vec![(401, "application/json", "{\"error\":{\"message\":\"invalid api key\"}}".into())]);
        let c = Client::new(url, "bad").with_retries(0);
        let err = c.chat(&ChatRequest::new("m", vec![Message::user("hi")])).unwrap_err();
        assert_eq!(err.status, Some(401));
        assert!(err.message.contains("invalid api key"));
    }
}
