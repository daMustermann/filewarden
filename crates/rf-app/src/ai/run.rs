//! One assistant turn, on its own thread: the endpoint is asked, read tools run,
//! write tools become steps, and the panel gets events while it happens.

use std::path::PathBuf;

use futures::channel::mpsc::UnboundedSender;
use rf_agent::{all_tools, is_write_tool, system_prompt, Guard, Plan, Toolbox};
use rf_ai::{ChatRequest, Client, Message, Part};
use serde_json::json;

use super::config::AiSettings;
use super::vision;

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::config::AiSettings;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// One OpenAI-compatible answer: a tool call, then a plain sentence.
    fn serve(listener: TcpListener, tool_args: String, seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        for round in 0..2 {
            let Ok((stream, _)) = listener.accept() else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0u8; len];
            let _ = std::io::Read::read_exact(&mut reader, &mut body);
            seen.lock().unwrap().push(String::from_utf8_lossy(&body).into_owned());
            let delta = if round == 0 {
                serde_json::json!({
                    "choices": [{ "delta": { "tool_calls": [{
                        "index": 0, "id": "call_1", "type": "function",
                        "function": { "name": "create_folder", "arguments": tool_args }
                    }] } }]
                })
                .to_string()
            } else {
                "{\"choices\":[{\"delta\":{\"content\":\"Der Plan steht.\"}}]}".to_string()
            };
            let mut stream = stream;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {delta}\n\ndata: [DONE]\n\n"
            );
            let _ = stream.flush();
        }
    }

    #[test]
    fn the_answer_language_follows_the_ui() {
        assert!(language_note("de-DE").contains("Answer in German"));
        assert!(language_note("en").contains("Answer in English"));
        assert!(language_note("tr").contains("Answer in English"));
    }

    #[test]
    fn a_switched_off_feature_takes_its_tool_out_of_the_request() {
        let all = super::offered_tools(&AiSettings::default());
        assert!(all.iter().any(|t| t.name == "read_document"));
        assert!(all.iter().any(|t| t.name == "read_image_text"));
        assert!(all.iter().any(|t| t.name == "trash"));

        let mut ai = AiSettings::default();
        ai.read_documents = false;
        ai.ocr = false;
        let less = super::offered_tools(&ai);
        assert!(!less.iter().any(|t| t.name == "read_document"));
        assert!(!less.iter().any(|t| t.name == "read_image_text"));
        assert!(less.iter().any(|t| t.name == "read_text"));

        ai.allow_writes = false;
        let read_only = super::offered_tools(&ai);
        assert!(!read_only.iter().any(|t| rf_agent::is_write_tool(&t.name)));
        assert!(read_only.iter().any(|t| t.name == "list_folder"));
    }

    #[test]
    fn a_turn_asks_the_endpoint_turns_the_call_into_a_plan_and_applies_it() {
        let root = std::env::temp_dir().join(format!("fw-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let target = root.join("sorted");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let args = serde_json::json!({ "path": target.to_string_lossy() }).to_string();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_server = seen.clone();
        let server = std::thread::spawn(move || serve(listener, args, seen_server));

        let spec = RunSpec {
            ai: AiSettings { endpoint: format!("http://127.0.0.1:{port}/v1"), model: "mock".into(), ..AiSettings::default() },
            key: None,
            roots: vec![root.clone()],
            current: root.clone(),
            selection: Vec::new(),
            history: Vec::new(),
            message: "Lege einen Ordner sorted an".into(),
            language: "de".into(),
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        run(spec, tx);
        server.join().unwrap();

        let mut plan = None;
        let mut text = String::new();
        while let Ok(Some(ev)) = rx.try_next() {
            match ev {
                Event::Delta(d) => text.push_str(&d),
                Event::Plan(p) => plan = Some(p),
                Event::Error(e) => panic!("endpoint error: {e}"),
                _ => {}
            }
        }
        assert!(text.contains("Der Plan steht"), "{text}");
        let bodies = seen.lock().unwrap();
        assert_eq!(bodies.len(), 2, "two rounds: the tool call and its answer");
        assert!(bodies[0].contains("You are Filewarden's file assistant"), "the system prompt is sent");
        assert!(bodies[0].contains("Answer in German"), "the answer language is sent");
        assert!(bodies[0].contains("\"tools\""), "the tool schemas are sent");
        assert!(bodies[1].contains("\"role\":\"tool\""), "the tool result goes back");
        assert!(bodies[1].contains("call_1"), "the call id is kept");
        drop(bodies);
        let plan = plan.expect("a plan");
        assert_eq!(plan.actions.len(), 1);
        let report = super::super::exec::apply(&plan);
        assert!(!report.failed(), "{report:?}");
        assert!(target.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[derive(Debug)]
pub enum Event {
    /// A new model round starts (a tool result is in, or this is the first).
    Round,
    Delta(String),
    Tool { name: String, ok: bool, note: String },
    Plan(Plan),
    Error(String),
    Done,
}

pub struct RunSpec {
    pub ai: AiSettings,
    pub key: Option<String>,
    pub roots: Vec<PathBuf>,
    pub current: PathBuf,
    pub selection: Vec<PathBuf>,
    /// (is the user, text), oldest first.
    pub history: Vec<(bool, String)>,
    pub message: String,
    /// "de" or "en": the language the model must answer in.
    pub language: String,
}

/// The rule the model gets about its answer language.
fn language_note(code: &str) -> &'static str {
    if code.starts_with("de") {
        "\nLANGUAGE\nAnswer in German. Use the German names of files and folders exactly as they are. Keep the answer short and concrete.\n"
    } else {
        "\nLANGUAGE\nAnswer in English. Use the names of files and folders exactly as they are. Keep the answer short and concrete.\n"
    }
}

/// The tools this setup offers: what the user switched off is not sent at all.
fn offered_tools(ai: &super::config::AiSettings) -> Vec<rf_ai::ToolDef> {
    let mut tools = all_tools();
    if !ai.allow_writes {
        tools.retain(|t| !is_write_tool(&t.name));
    }
    if !ai.read_documents {
        tools.retain(|t| t.name != "read_document");
    }
    if !ai.ocr {
        tools.retain(|t| t.name != "read_image_text");
    }
    tools
}

/// Runs to the end and sends events. Blocking: call it on a thread of its own.
pub fn run(spec: RunSpec, tx: UnboundedSender<Event>) {
    let client = Client::new(spec.ai.endpoint.clone(), spec.key.clone().unwrap_or_default());
    let mut guard = Guard::new(spec.current.clone());
    for root in &spec.roots {
        if root != &spec.current {
            guard.add_root(root.clone());
        }
    }
    let mut toolbox = Toolbox::new(guard);
    if spec.ai.read_documents {
        toolbox = toolbox.with_document_reader(std::sync::Arc::new(|p: &std::path::Path| super::readers::document(p)));
    }
    if spec.ai.ocr {
        toolbox = toolbox.with_image_text_reader(std::sync::Arc::new(|p: &std::path::Path| super::readers::image_text(p)));
    }

    let selection: Vec<String> = spec.selection.iter().map(|p| rf_agent::plan::clean(p)).collect();
    let mut messages = vec![Message::system(system_prompt(
        &rf_agent::plan::clean(&spec.current),
        &selection,
        language_note(&spec.language),
    ))];
    let keep = usize::from(spec.ai.history.clamp(0, 20));
    for (user, text) in spec.history.iter().rev().take(keep).rev() {
        messages.push(if *user { Message::user(text.clone()) } else { Message::assistant(text.clone()) });
    }

    let mut parts = vec![Part::text(spec.message.clone())];
    if spec.ai.vision && spec.ai.may_send() && spec.selection.len() == 1 {
        if let Some(image) = vision::attach(&spec.selection[0]) {
            parts.push(image);
        }
    }
    messages.push(Message::user_with(parts));

    let mut tool_calls = 0usize;
    for _round in 0..5 {
        if tx.unbounded_send(Event::Round).is_err() {
            return;
        }
        let mut request = ChatRequest::new(spec.ai.model.clone(), messages.clone());
        request.temperature = spec.ai.temperature.clamp(0.0, 2.0);
        request.max_tokens = spec.ai.max_tokens.clamp(64, 16_384);
        if spec.ai.tools {
            request = request.with_tools(offered_tools(&spec.ai));
        }
        let mut on_text = |piece: &str| {
            let _ = tx.unbounded_send(Event::Delta(piece.to_string()));
        };
        match client.chat_streaming(&request, &mut on_text) {
            Ok(answer) => {
                if answer.tool_calls.is_empty() {
                    break;
                }
                messages.push(Message::assistant_calls(answer.text.clone(), answer.tool_calls.clone()));
                for call in answer.tool_calls {
                    tool_calls += 1;
                    if tool_calls > 24 {
                        let _ = tx.unbounded_send(Event::Error("too many tool calls in one turn".into()));
                        let _ = tx.unbounded_send(Event::Done);
                        return;
                    }
                    let args = match call.args() {
                        Ok(v) => v,
                        Err(_) => json!({}),
                    };
                    let result = if is_write_tool(&call.name) {
                        toolbox.write(&call.name, &args)
                    } else {
                        toolbox.read(&call.name, &args)
                    };
                    let (ok, content, note) = match result {
                        Ok(v) => {
                            let note = match &v {
                                serde_json::Value::Object(o) => {
                                    if let Some(n) = o.get("seen").and_then(|x| x.as_u64()) {
                                        format!("{n} seen")
                                    } else if let Some(n) = o.get("matches").and_then(|x| x.as_array()).map(|a| a.len()) {
                                        format!("{n} matches")
                                    } else if let Some(n) = o.get("hits").and_then(|x| x.as_array()).map(|a| a.len()) {
                                        format!("{n} hits")
                                    } else if o.get("planned").and_then(|x| x.as_bool()).unwrap_or(false) {
                                        "planned".to_string()
                                    } else {
                                        "ok".to_string()
                                    }
                                }
                                _ => "ok".to_string(),
                            };
                            (true, v.to_string(), note)
                        }
                        Err(e) => (false, json!({ "error": e.clone() }).to_string(), e),
                    };
                    let _ = tx.unbounded_send(Event::Tool { name: call.name.clone(), ok, note });
                    messages.push(Message::tool(&call.id, content));
                }
            }
            Err(e) => {
                let _ = tx.unbounded_send(Event::Error(e.short()));
                let _ = tx.unbounded_send(Event::Done);
                return;
            }
        }
    }
    if let Some(plan) = toolbox.finish() {
        let _ = tx.unbounded_send(Event::Plan(plan));
    }
    let _ = tx.unbounded_send(Event::Done);
}
