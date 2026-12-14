//! Filewarden's client for OpenAI-compatible chat endpoints.
//!
//! The app talks to whatever the user points it at: a local `llama-server`, Ollama,
//! LM Studio, vLLM, LiteLLM, OpenRouter, OpenAI, or a company gateway. Nothing here
//! is specific to one vendor.

pub mod base64;
mod client;
mod types;

pub use client::{is_assistant, model_label, AiError, Client};
pub use types::{ChatRequest, ChatResponse, Message, Part, Role, ToolCall, ToolDef};
