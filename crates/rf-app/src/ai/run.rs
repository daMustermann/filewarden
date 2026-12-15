//! One assistant turn, on its own thread: the endpoint is asked, read tools run,
//! write tools become steps, and the panel gets events while it happens.

use std::path::PathBuf;

use futures::channel::mpsc::UnboundedSender;
use rf_agent::{all_tools, is_write_tool, system_prompt, Guard, Plan, Toolbox};
use rf_ai::{ChatRequest, Client, Message, Part, ToolCall};
use serde_json::json;

use super::config::AiSettings;
use super::text_call;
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

    /// Answers with a text-formatted plan line, then with a sentence. The listener
    /// stops after two requests or 3 seconds, so a missing second round fails the
    /// test instead of blocking it.
    fn serve_text(
        listener: TcpListener,
        plan: String,
        answer: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        rounds: usize,
    ) {
        listener.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        for round in 0..rounds {
            let mut stream = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    _ => return,
                }
            };
            stream.set_nonblocking(false).unwrap();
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
            let content = if round == 0 { plan.clone() } else { answer.clone() };
            let delta = serde_json::json!({ "choices": [{ "delta": { "content": content } }] }).to_string();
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

    #[test]
    fn a_text_plan_lists_the_folder_and_is_not_shown_raw() {
        let root = std::env::temp_dir().join(format!("fw-text-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("note.txt"), "hello").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let raw_path = root.to_string_lossy().replace('\\', "\\\\");
        let plan = format!(
            "Ich liste die Dateien und Ordner für Sie auf.\n\nplan: list_files(path='{raw_path}')"
        );
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_server = seen.clone();
        let server = std::thread::spawn(move || {
            serve_text(listener, plan, "Der Ordner enthält die Datei note.txt.".into(), seen_server, 2)
        });

        let spec = RunSpec {
            ai: AiSettings {
                endpoint: format!("http://127.0.0.1:{port}/v1"),
                model: "mock".into(),
                ..AiSettings::default()
            },
            key: None,
            roots: vec![root.clone()],
            current: root.clone(),
            selection: Vec::new(),
            history: Vec::new(),
            message: "Was ist in diesem Ordner?".into(),
            language: "de".into(),
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        run(spec, tx);
        server.join().unwrap();

        let mut replace = None;
        let mut tool = None;
        let mut text = String::new();
        let mut error = None;
        let mut plan = None;
        while let Ok(Some(ev)) = rx.try_next() {
            match ev {
                Event::Delta(d) => text.push_str(&d),
                Event::Replace(t) => replace = Some(t),
                Event::Tool { name, ok, note } => tool = Some((name, ok, note)),
                Event::Plan(p) => plan = Some(p),
                Event::Error(e) => error = Some(e),
                _ => {}
            }
        }
        let replace = replace.expect("the raw plan line is replaced");
        assert!(replace.contains("Ich liste"), "{replace}");
        assert!(!replace.contains("plan:"), "{replace}");
        assert!(!replace.contains("list_files"), "{replace}");
        let (name, ok, note) = tool.expect("the read tool ran");
        assert_eq!(name, "list_folder");
        assert!(ok, "{note}");
        assert!(note.contains("note.txt"), "{note}");
        assert!(text.contains("Der Ordner enthält die Datei note.txt."), "{text}");
        assert!(error.is_none(), "{error:?}");
        assert!(plan.is_none());

        let bodies = seen.lock().unwrap();
        assert_eq!(bodies.len(), 2, "a tool result and a final answer");
        assert!(bodies[0].contains("list_folder"), "the tool names are in the prompt");
        assert!(bodies[1].contains("TOOL RESULT (list_folder)"));
        assert!(bodies[1].contains("note.txt"));
        drop(bodies);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unknown_text_tool_does_not_leave_its_raw_line() {
        let root = std::env::temp_dir().join(format!("fw-text-unknown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_server = seen.clone();
        let server = std::thread::spawn(move || {
            serve_text(
                listener,
                "plan: get_files(path='C:\\\\nowhere')".into(),
                String::new(),
                seen_server,
                1,
            )
        });

        let spec = RunSpec {
            ai: AiSettings {
                endpoint: format!("http://127.0.0.1:{port}/v1"),
                model: "mock".into(),
                ..AiSettings::default()
            },
            key: None,
            roots: vec![root.clone()],
            current: root.clone(),
            selection: Vec::new(),
            history: Vec::new(),
            message: "Was ist in diesem Ordner?".into(),
            language: "de".into(),
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        run(spec, tx);
        server.join().unwrap();

        let mut replace = None;
        let mut error = None;
        let mut tool = None;
        while let Ok(Some(ev)) = rx.try_next() {
            match ev {
                Event::Replace(t) => replace = Some(t),
                Event::Error(e) => error = Some(e),
                Event::Tool { .. } => tool = Some(()),
                _ => {}
            }
        }
        let replace = replace.expect("the raw line is replaced");
        assert!(!replace.contains("get_files"), "{replace}");
        assert!(!replace.contains("plan:"), "{replace}");
        let error = error.expect("an error");
        assert!(error.contains("not available"), "{error}");
        assert!(tool.is_none());
        assert_eq!(seen.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_repeated_text_tool_runs_only_once() {
        let root = std::env::temp_dir().join(format!("fw-text-repeat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("note.txt"), "hello").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let raw_path = root.to_string_lossy().replace('\\', "\\\\");
        let plan = format!("plan: list_files(path='{raw_path}')");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_server = seen.clone();
        let plan_server = plan.clone();
        let server = std::thread::spawn(move || {
            serve_text(listener, plan_server.clone(), plan_server, seen_server, 2)
        });

        let spec = RunSpec {
            ai: AiSettings {
                endpoint: format!("http://127.0.0.1:{port}/v1"),
                model: "mock".into(),
                ..AiSettings::default()
            },
            key: None,
            roots: vec![root.clone()],
            current: root.clone(),
            selection: Vec::new(),
            history: Vec::new(),
            message: "Was ist in diesem Ordner?".into(),
            language: "de".into(),
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        run(spec, tx);
        server.join().unwrap();

        let mut tools = 0usize;
        let mut error = None;
        while let Ok(Some(ev)) = rx.try_next() {
            match ev {
                Event::Tool { .. } => tools += 1,
                Event::Error(e) => error = Some(e),
                _ => {}
            }
        }
        assert_eq!(tools, 1, "the read runs once");
        let error = error.expect("a repeat error");
        assert!(error.contains("wiederholt"), "{error}");
        assert_eq!(seen.lock().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_text_write_call_becomes_a_plan_and_nothing_runs_yet() {
        let root = std::env::temp_dir().join(format!("fw-text-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let target = root.join("new-folder");
        let raw_path = target.to_string_lossy().replace('\\', "\\\\");
        let plan = format!("plan: create_folder(path='{raw_path}')");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_server = seen.clone();
        let server = std::thread::spawn(move || {
            serve_text(listener, plan, "Der Plan steht.".into(), seen_server, 2)
        });

        let spec = RunSpec {
            ai: AiSettings {
                endpoint: format!("http://127.0.0.1:{port}/v1"),
                model: "mock".into(),
                ..AiSettings::default()
            },
            key: None,
            roots: vec![root.clone()],
            current: root.clone(),
            selection: Vec::new(),
            history: Vec::new(),
            message: "Lege einen Ordner new-folder an".into(),
            language: "de".into(),
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        run(spec, tx);
        server.join().unwrap();

        let mut planned = None;
        let mut text = String::new();
        let mut error = None;
        while let Ok(Some(ev)) = rx.try_next() {
            match ev {
                Event::Plan(p) => planned = Some(p),
                Event::Delta(d) => text.push_str(&d),
                Event::Error(e) => error = Some(e),
                _ => {}
            }
        }
        assert!(error.is_none(), "{error:?}");
        assert!(text.contains("Der Plan steht."), "{text}");
        let planned = planned.expect("a plan");
        assert_eq!(planned.actions.len(), 1);
        assert!(!target.exists(), "a plan must not run before Apply");
        assert_eq!(seen.lock().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_names_small_models_invent_map_to_real_tools() {
        assert_eq!(super::canonical_tool("list_files"), "list_folder");
        assert_eq!(super::canonical_tool("read_file"), "read_text");
        assert_eq!(super::canonical_tool("delete"), "trash");
        assert_eq!(super::canonical_tool("list_folder"), "list_folder");
    }
}

#[derive(Debug)]
pub enum Event {
    /// A new model round starts (a tool result is in, or this is the first).
    Round,
    Delta(String),
    /// Replaces the assistant line that is being streamed: a text-formatted tool
    /// call is taken out before the tool runs.
    Replace(String),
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

/// Names a small model tends to invent, mapped to the tool that exists.
fn canonical_tool(name: &str) -> &str {
    match name {
        "list_files" | "list_dir" | "ls" | "dir" | "list" => "list_folder",
        "read_file" => "read_text",
        "find" | "find_file" | "search_files" => "find_files",
        "mkdir" | "create_dir" => "create_folder",
        "delete" | "remove" | "rm" => "trash",
        "search" => "search_text",
        _ => name,
    }
}

/// A line for a model that sends only the call, with no words around it.
fn fallback_line(language: &str) -> &'static str {
    if language.starts_with("de") {
        "Ich sehe nach."
    } else {
        "Let me check."
    }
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
    let offered = offered_tools(&spec.ai);
    let mut system = system_prompt(
        &rf_agent::plan::clean(&spec.current),
        &selection,
        language_note(&spec.language),
    );
    if spec.ai.tools {
        system.push_str("\nTOOL NAMES\nUse these exact names: ");
        system.push_str(&offered.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "));
        system.push_str(".\nNever write a tool call as text. Call the tool itself.\n");
    } else {
        system = system.replace(
            "Use the tools for facts. Never guess names, sizes or paths.",
            "The file tools are off. Never guess names, sizes or paths.",
        );
        system.push_str(
            "\nTOOLS ARE OFF\nThe user turned the file tools off. Do not list files or plan changes. \
             Say that the tools are off and where the switch is.\n",
        );
    }
    let mut messages = vec![Message::system(system)];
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
    let mut text_calls = 0usize;
    let mut text_seen = std::collections::HashSet::new();
    for _round in 0..5 {
        if tx.unbounded_send(Event::Round).is_err() {
            return;
        }
        let mut request = ChatRequest::new(spec.ai.model.clone(), messages.clone());
        request.temperature = spec.ai.temperature.clamp(0.0, 2.0);
        request.max_tokens = spec.ai.max_tokens.clamp(64, 16_384);
        if spec.ai.tools {
            request = request.with_tools(offered.clone());
        }
        let mut on_text = |piece: &str| {
            let _ = tx.unbounded_send(Event::Delta(piece.to_string()));
        };
        match client.chat_streaming(&request, &mut on_text) {
            Ok(answer) => {
                let mut calls = answer.tool_calls;
                let mut assistant_text = answer.text.clone();
                let mut from_text = false;

                if calls.is_empty() && !spec.ai.tools {
                    if let Some(found) = text_call::find(&answer.text) {
                        let clean = text_call::without(&answer.text, &found);
                        let _ = tx.unbounded_send(Event::Replace(if clean.is_empty() {
                            fallback_line(&spec.language).to_string()
                        } else {
                            clean
                        }));
                        let _ = tx.unbounded_send(Event::Error(if spec.language.starts_with("de") {
                            "Die Dateiwerkzeuge sind aus. Schalte sie in den Optionen ein.".into()
                        } else {
                            "The file tools are off. Turn them on in the options.".into()
                        }));
                        let _ = tx.unbounded_send(Event::Done);
                        return;
                    }
                }

                if calls.is_empty() && spec.ai.tools {
                    if let Some(found) = text_call::find(&answer.text) {
                        let clean = text_call::without(&answer.text, &found);
                        assistant_text = if clean.is_empty() {
                            fallback_line(&spec.language).to_string()
                        } else {
                            clean
                        };
                        let _ = tx.unbounded_send(Event::Replace(assistant_text.clone()));

                        let name = canonical_tool(&found.name);
                        if !offered.iter().any(|t| t.name == name) {
                            let _ = tx.unbounded_send(Event::Error(format!(
                                "the model called '{}', but that tool is not available",
                                found.name
                            )));
                            let _ = tx.unbounded_send(Event::Done);
                            return;
                        }
                        if text_calls >= 4 {
                            let _ = tx.unbounded_send(Event::Error("too many tool calls in one turn".into()));
                            let _ = tx.unbounded_send(Event::Done);
                            return;
                        }
                        let signature = format!("{}\u{1}{}", name, found.args);
                        if !text_seen.insert(signature) {
                            let _ = tx.unbounded_send(Event::Error(if spec.language.starts_with("de") {
                                "Das Modell hat denselben Aufruf wiederholt. Ich habe gestoppt.".into()
                            } else {
                                "The model repeated the same tool call; stopped.".into()
                            }));
                            let _ = tx.unbounded_send(Event::Done);
                            return;
                        }
                        text_calls += 1;
                        calls = vec![ToolCall {
                            id: format!("text_{text_calls}"),
                            name: name.to_string(),
                            arguments: found.args.to_string(),
                        }];
                        from_text = true;
                    }
                }

                if calls.is_empty() {
                    break;
                }
                if from_text {
                    messages.push(Message::assistant(assistant_text.clone()));
                } else {
                    messages.push(Message::assistant_calls(assistant_text.clone(), calls.clone()));
                }
                for call in calls {
                    tool_calls += 1;
                    if tool_calls > 24 {
                        let _ = tx.unbounded_send(Event::Error("too many tool calls in one turn".into()));
                        let _ = tx.unbounded_send(Event::Done);
                        return;
                    }
                    let name = canonical_tool(&call.name).to_string();
                    let args = match call.args() {
                        Ok(v) => v,
                        Err(_) => json!({}),
                    };
                    let result = if is_write_tool(&name) {
                        toolbox.write(&name, &args)
                    } else {
                        toolbox.read(&name, &args)
                    };
                    let (ok, content, note) = match result {
                        Ok(v) => {
                            let note = match &v {
                                serde_json::Value::Object(o) => {
                                    if let Some(entries) = o.get("entries").and_then(|x| x.as_array()) {
                                        let names = entries
                                            .iter()
                                            .filter_map(|e| e.get("name").and_then(|n| n.as_str()))
                                            .take(3)
                                            .collect::<Vec<_>>();
                                        let label = if entries.len() == 1 { "entry" } else { "entries" };
                                        if names.is_empty() {
                                            format!("{} {label}", entries.len())
                                        } else {
                                            let more = entries.len().saturating_sub(names.len());
                                            let more = if more == 0 { String::new() } else { format!(", +{more}") };
                                            format!("{} {label}: {}{more}", entries.len(), names.join(", "))
                                        }
                                    } else if let Some(n) = o.get("seen").and_then(|x| x.as_u64()) {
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
                    let _ = tx.unbounded_send(Event::Tool { name: name.clone(), ok, note });
                    if from_text {
                        messages.push(Message::user(format!(
                            "TOOL RESULT ({name})\n{content}\n\nUse this result to answer the user's question. Do not repeat the same call."
                        )));
                    } else {
                        messages.push(Message::tool(&call.id, content));
                    }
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
