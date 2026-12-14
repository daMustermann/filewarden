//! What a chat request and its answer are made of. The shapes follow the OpenAI
//! `/v1/chat/completions` API, which every provider Filewarden targets speaks.

use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        }
    }
}

/// One piece of a message. Text and, for vision models, an image as base64.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    Image { mime: String, data: String },
}

impl Part {
    pub fn text(s: impl Into<String>) -> Self {
        Part::Text(s.into())
    }

    pub fn image(mime: impl Into<String>, data_base64: impl Into<String>) -> Self {
        Part::Image { mime: mime.into(), data: data_base64.into() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// The arguments as the model wrote them: a JSON object in a string.
    pub arguments: String,
}

impl ToolCall {
    pub fn args(&self) -> Result<Value, serde_json::Error> {
        if self.arguments.trim().is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_str(&self.arguments)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
    pub tool_calls: Vec<ToolCall>,
    /// For `Role::Tool`: the call this message answers.
    pub tool_call_id: Option<String>,
}

impl Message {
    pub fn system(text: impl Into<String>) -> Self {
        Self { role: Role::System, parts: vec![Part::text(text)], tool_calls: Vec::new(), tool_call_id: None }
    }

    pub fn user(text: impl Into<String>) -> Self {
        Self { role: Role::User, parts: vec![Part::text(text)], tool_calls: Vec::new(), tool_call_id: None }
    }

    pub fn user_with(parts: Vec<Part>) -> Self {
        Self { role: Role::User, parts, tool_calls: Vec::new(), tool_call_id: None }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Self { role: Role::Assistant, parts: vec![Part::text(text)], tool_calls: Vec::new(), tool_call_id: None }
    }

    pub fn assistant_calls(text: impl Into<String>, calls: Vec<ToolCall>) -> Self {
        Self { role: Role::Assistant, parts: vec![Part::text(text)], tool_calls: calls, tool_call_id: None }
    }

    pub fn tool(call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            parts: vec![Part::text(content)],
            tool_calls: Vec::new(),
            tool_call_id: Some(call_id.into()),
        }
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        for p in &self.parts {
            if let Part::Text(t) = p {
                s.push_str(t);
            }
        }
        s
    }

    /// The OpenAI shape. A message with an image goes as content parts; plain text
    /// stays a string, which every provider accepts.
    pub fn to_json(&self) -> Value {
        let has_image = self.parts.iter().any(|p| matches!(p, Part::Image { .. }));
        let content = if has_image {
            Value::Array(
                self.parts
                    .iter()
                    .map(|p| match p {
                        Part::Text(t) => json!({ "type": "text", "text": t }),
                        Part::Image { mime, data } => json!({
                            "type": "image_url",
                            "image_url": { "url": format!("data:{mime};base64,{data}") }
                        }),
                    })
                    .collect(),
            )
        } else if !self.tool_calls.is_empty() && self.text().is_empty() {
            // an assistant turn that only calls tools: OpenAI wants null here
            Value::Null
        } else {
            Value::String(self.text())
        };
        let mut m = json!({ "role": self.role.as_str(), "content": content });
        if !self.tool_calls.is_empty() {
            m["tool_calls"] = Value::Array(
                self.tool_calls
                    .iter()
                    .map(|c| {
                        json!({
                            "id": c.id,
                            "type": "function",
                            "function": { "name": c.name, "arguments": c.arguments }
                        })
                    })
                    .collect(),
            );
        }
        if let Some(id) = &self.tool_call_id {
            m["tool_call_id"] = Value::String(id.clone());
        }
        m
    }
}

/// A function the model may call. `parameters` is a JSON Schema object.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

impl ToolDef {
    pub fn to_json(&self) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.parameters
            }
        })
    }
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDef>,
    pub temperature: f32,
    pub max_tokens: u32,
    /// When set, the answer is constrained to this schema (`response_format`).
    pub json_schema: Option<(String, Value)>,
}

impl ChatRequest {
    pub fn new(model: impl Into<String>, messages: Vec<Message>) -> Self {
        Self { model: model.into(), messages, tools: Vec::new(), temperature: 0.2, max_tokens: 2048, json_schema: None }
    }

    pub fn with_tools(mut self, tools: Vec<ToolDef>) -> Self {
        self.tools = tools;
        self
    }

    pub fn with_schema(mut self, name: impl Into<String>, schema: Value) -> Self {
        self.json_schema = Some((name.into(), schema));
        self
    }

    pub fn to_json(&self) -> Value {
        let mut body = json!({
            "model": self.model,
            "messages": self.messages.iter().map(Message::to_json).collect::<Vec<_>>(),
            "temperature": self.temperature,
            "max_tokens": self.max_tokens,
        });
        if !self.tools.is_empty() {
            body["tools"] = Value::Array(self.tools.iter().map(ToolDef::to_json).collect());
            body["tool_choice"] = Value::String("auto".into());
        }
        if let Some((name, schema)) = &self.json_schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": name, "strict": true, "schema": schema }
            });
        }
        body
    }
}

#[derive(Debug, Clone, Default)]
pub struct ChatResponse {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
}

impl ChatResponse {
    pub fn wants_tools(&self) -> bool {
        !self.tool_calls.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_messages_stay_strings() {
        let v = Message::user("hello").to_json();
        assert_eq!(v["role"], "user");
        assert_eq!(v["content"], "hello");
    }

    #[test]
    fn an_image_becomes_content_parts() {
        let m = Message::user_with(vec![Part::text("what is this?"), Part::image("image/png", "AAAA")]);
        let v = m.to_json();
        assert_eq!(v["content"][0]["type"], "text");
        assert_eq!(v["content"][1]["type"], "image_url");
        assert_eq!(v["content"][1]["image_url"]["url"], "data:image/png;base64,AAAA");
    }

    #[test]
    fn an_assistant_tool_call_has_a_null_content_and_the_calls() {
        let m = Message::assistant_calls("", vec![ToolCall { id: "c1".into(), name: "fs_list".into(), arguments: "{\"path\":\".\"}".into() }]);
        let v = m.to_json();
        assert!(v["content"].is_null());
        assert_eq!(v["tool_calls"][0]["function"]["name"], "fs_list");
        assert_eq!(v["tool_calls"][0]["id"], "c1");
    }

    #[test]
    fn tools_and_schema_are_sent_only_when_present() {
        let req = ChatRequest::new("m", vec![Message::user("x")]);
        let v = req.to_json();
        assert!(v.get("tools").is_none());
        assert!(v.get("response_format").is_none());
        let req = req.with_schema("action", json!({"type": "object"}));
        assert_eq!(req.to_json()["response_format"]["json_schema"]["name"], "action");
    }
}
