//! Tool calls that a model writes as text instead of using the OpenAI tool
//! protocol. Small models often answer with a line such as
//! `plan: list_files(path='C:\\Users\\me\\Downloads')`.
//!
//! This reads the first such call. The caller maps the name to a real tool,
//! checks it against the offered tools, and runs it like a native call.

use serde_json::{json, Map, Number, Value};

/// One call found in the model's text, with the byte range it occupies.
pub struct TextCall {
    pub name: String,
    pub args: Value,
    pub start: usize,
    pub end: usize,
}

/// Finds the first tool call in the answer. A `plan:` line wins over JSON.
pub fn find(text: &str) -> Option<TextCall> {
    find_line(text).or_else(|| find_json(text))
}

/// The answer without the call: what the model said around it, trimmed.
pub fn without(text: &str, call: &TextCall) -> String {
    let mut out = String::new();
    out.push_str(&text[..call.start]);
    out.push_str(&text[call.end..]);
    tidy(&out)
}

fn tidy(text: &str) -> String {
    let mut clean = text.trim().to_string();
    while clean.contains("\n\n\n") {
        clean = clean.replace("\n\n\n", "\n\n");
    }
    // A fenced block leaves its fence lines behind when the JSON inside goes.
    clean
        .lines()
        .filter(|line| !matches!(line.trim(), "```" | "```json" | "```JSON"))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// A JSON tool object: the whole answer, `plan: {...}`, or a fenced block:
/// `{"tool":"list_folder","arguments":{"path":"..."}}`.
fn find_json(text: &str) -> Option<TextCall> {
    let trimmed = text.trim();
    let after_plan = trimmed.strip_prefix("plan:").unwrap_or(trimmed);
    let body = after_plan.trim_start();
    if body.starts_with('{') && body.ends_with('}') {
        let start = (text.len() - text.trim_start().len())
            + (trimmed.len() - after_plan.len())
            + (after_plan.len() - body.len());
        let value: Value = serde_json::from_str(body).ok()?;
        let (name, args) = json_call(&value)?;
        return Some(TextCall { name, args, start, end: start + body.len() });
    }

    // A fenced block may carry a language tag and prose around the object.
    let mut offset = 0;
    let mut inside = false;
    for piece in text.split("```") {
        if inside {
            if let (Some(open), Some(close)) = (piece.find('{'), piece.rfind('}')) {
                if open < close {
                    let json = &piece[open..=close];
                    if let Ok(value) = serde_json::from_str::<Value>(json) {
                        if let Some((name, args)) = json_call(&value) {
                            return Some(TextCall {
                                name,
                                args,
                                start: offset + open,
                                end: offset + close + 1,
                            });
                        }
                    }
                }
            }
        }
        inside = !inside;
        offset += piece.len() + 3;
    }
    None
}

fn json_call(value: &Value) -> Option<(String, Value)> {
    let object = value.as_object()?;
    let (name, args) = if let Some(function) = object.get("function") {
        let function = function.as_object()?;
        (
            function.get("name")?.as_str()?.to_string(),
            function.get("arguments").cloned().unwrap_or_else(|| json!({})),
        )
    } else {
        (
            object.get("tool").or_else(|| object.get("name"))?.as_str()?.to_string(),
            object
                .get("arguments")
                .or_else(|| object.get("args"))
                .or_else(|| object.get("parameters"))
                .cloned()
                .unwrap_or_else(|| json!({})),
        )
    };
    let args = match args {
        Value::String(s) => serde_json::from_str(&s).ok()?,
        other => other,
    };
    if !args.is_object() {
        return None;
    }
    Some((name.trim().to_string(), args))
}

/// A line that starts with `plan:` or with a tool name and `(...)`.
fn find_line(text: &str) -> Option<TextCall> {
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim_start();
        let lead = line.len() - trimmed.len();
        if !trimmed.starts_with("```") {
            if let Some(call) = parse_line(trimmed, offset + lead) {
                return Some(call);
            }
        }
        offset += raw.len();
    }
    None
}

fn parse_line(line: &str, start: usize) -> Option<TextCall> {
    let rest = match line.strip_prefix("plan:") {
        Some(rest) => rest.trim_start(),
        None => line,
    };
    let name_len = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .unwrap_or(rest.len());
    let raw_name = &rest[..name_len];
    if raw_name.is_empty() || raw_name.chars().next()?.is_ascii_digit() {
        return None;
    }
    let after_name = rest[name_len..].trim_start();
    let inner_start = after_name.strip_prefix('(')?;
    let close_rel = matching_paren(inner_start)?;
    let args = parse_args(&inner_start[..close_rel])?;
    let name = raw_name.rsplit('.').next().unwrap_or(raw_name).to_string();
    let prefix_len = line.len() - after_name.len();
    let end = start + prefix_len + 1 + close_rel + 1;
    Some(TextCall { name, args, start, end })
}

/// The `)` that closes a call, with nested brackets and quoted strings skipped.
fn matching_paren(text: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut quote = 0u8;
    let mut escaped = false;
    for (i, &b) in text.as_bytes().iter().enumerate() {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == quote {
                quote = 0;
            }
            continue;
        }
        match b {
            b'\'' | b'"' => quote = b,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Python-like keyword arguments: `path='C:\\x', depth=2, paths=['a', 'b']`.
fn parse_args(src: &str) -> Option<Value> {
    let mut out = Map::new();
    if src.trim().is_empty() {
        return Some(Value::Object(out));
    }
    for part in split_top_level(src, ',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (key, value) = split_key(part)?;
        let key = key.trim();
        if key.is_empty() {
            return None;
        }
        out.insert(key.to_string(), parse_value(value.trim())?);
    }
    Some(Value::Object(out))
}

fn split_key(text: &str) -> Option<(&str, &str)> {
    let mut quote = 0u8;
    let mut escaped = false;
    for (i, &b) in text.as_bytes().iter().enumerate() {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == quote {
                quote = 0;
            }
            continue;
        }
        match b {
            b'\'' | b'"' => quote = b,
            b'=' => return Some((&text[..i], &text[i + 1..])),
            _ => {}
        }
    }
    // Some models write `path: 'C:\\x'` instead of `path=...`.
    let mut quote = 0u8;
    let mut escaped = false;
    for (i, &b) in text.as_bytes().iter().enumerate() {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == quote {
                quote = 0;
            }
            continue;
        }
        match b {
            b'\'' | b'"' => quote = b,
            b':' if !text[..i].contains(':') => return Some((&text[..i], &text[i + 1..])),
            _ => {}
        }
    }
    None
}

fn parse_value(text: &str) -> Option<Value> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let first = text.chars().next()?;
    if first == '\'' || first == '"' {
        let (value, used) = quoted(text, first)?;
        if !text[used..].trim().is_empty() {
            return None;
        }
        return Some(Value::String(value));
    }
    if first == '[' {
        let close = text.rfind(']')?;
        let inner = &text[1..close];
        let items = split_top_level(inner, ',')
            .into_iter()
            .filter(|item| !item.trim().is_empty())
            .map(parse_value)
            .collect::<Option<Vec<_>>>()?;
        return Some(Value::Array(items));
    }
    match text {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        "null" | "None" => return Some(Value::Null),
        _ => {}
    }
    if let Ok(n) = text.parse::<i64>() {
        return Some(Value::Number(Number::from(n)));
    }
    if let Ok(n) = text.parse::<f64>() {
        if let Some(n) = Number::from_f64(n) {
            return Some(Value::Number(n));
        }
    }
    if text.starts_with('{') {
        if let Ok(value) = serde_json::from_str(text) {
            return Some(value);
        }
    }
    Some(Value::String(text.trim_matches('`').to_string()))
}

/// A quoted string. Only the backslash and the quote are unescaped: a Windows
/// path written as `'C:\Users\me\notes.txt'` must keep its backslashes, so
/// `\n` is not turned into a newline.
fn quoted(text: &str, quote: char) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut escaped = false;
    for (i, c) in text.char_indices().skip(1) {
        if escaped {
            match c {
                '\\' => out.push('\\'),
                '\'' | '"' => out.push(c),
                _ => {
                    out.push('\\');
                    out.push(c);
                }
            }
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return Some((out, i + c.len_utf8()));
        } else {
            out.push(c);
        }
    }
    None
}

fn split_top_level(text: &str, separator: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut depth = 0i32;
    let mut quote = 0u8;
    let mut escaped = false;
    for (i, &b) in text.as_bytes().iter().enumerate() {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == quote {
                quote = 0;
            }
            continue;
        }
        match b {
            b'\'' | b'"' => quote = b,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b if b == separator as u8 && depth == 0 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_plan_line_from_the_screenshot() {
        let text = "Ich liste die Dateien und Ordner für Sie auf.\n\n\
                    plan: list_files(path='C:\\\\Users\\\\julia\\\\Downloads\\\\larp-amd-4.7.3')";
        let call = find(text).expect("a call");
        assert_eq!(call.name, "list_files");
        assert_eq!(call.args["path"], r"C:\Users\julia\Downloads\larp-amd-4.7.3");
        assert_eq!(without(text, &call), "Ich liste die Dateien und Ordner für Sie auf.");
    }

    #[test]
    fn reads_json_and_nested_arguments() {
        let text = r#"{"tool":"move","arguments":{"paths":["a.txt","b.txt"],"dest":"C:\\out"}}"#;
        let call = find(text).expect("a call");
        assert_eq!(call.name, "move");
        assert_eq!(call.args["paths"][1], "b.txt");
        assert_eq!(call.args["dest"], r"C:\out");
        assert_eq!(without(text, &call), "");
    }

    #[test]
    fn a_json_array_of_strings_and_numbers_keeps_its_types() {
        let call = find("plan: find_files(pattern='*.pdf', max_depth=2)").expect("a call");
        assert_eq!(call.args["pattern"], "*.pdf");
        assert_eq!(call.args["max_depth"], 2);
    }

    #[test]
    fn reads_a_fenced_json_call_and_a_plan_prefixed_one() {
        let text = "Hier ist der Aufruf:\n```json\n{\n  \"tool\": \"list_files\",\n  \"arguments\": { \"path\": \"C:\\\\Users\\\\me\" }\n}\n```";
        let call = find(text).expect("a call");
        assert_eq!(call.name, "list_files");
        assert_eq!(call.args["path"], r"C:\Users\me");
        assert!(!without(text, &call).contains("list_files"));

        let call = find("plan: {\"name\":\"list_folder\",\"arguments\":{}}").expect("a plan call");
        assert_eq!(call.name, "list_folder");
        assert_eq!(call.args, json!({}));
    }

    #[test]
    fn prose_with_parentheses_is_not_a_call() {
        assert!(find("Die Datei (a.txt) ist da.").is_none());
        assert!(find("Ich kann das nicht.").is_none());
    }

    #[test]
    fn a_bare_windows_path_keeps_its_backslash() {
        let call = find(r"plan: read_text(path='C:\Users\me\notes.txt')").expect("a call");
        assert_eq!(call.args["path"], r"C:\Users\me\notes.txt");
    }
}
