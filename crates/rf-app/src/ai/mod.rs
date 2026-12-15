//! Filewarden's assistant: an OpenAI-compatible client (`rf-ai`), file tools and
//! plans (`rf-agent`), and the docked panel that shows them.

pub mod config;
pub mod exec;
pub mod panel;
pub mod readers;
pub mod run;
mod text_call;
pub mod vision;
