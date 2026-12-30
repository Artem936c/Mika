//! Provider adapters: LLM, embeddings, pictures, MCP servers and Telegram.

pub mod anthropic;
pub mod catalog;
mod common;
mod consent;
pub mod factory;
pub mod live;
pub mod mcp;
pub mod metering;
pub mod openai;
pub mod reasoning;
pub mod speech;
pub mod sse;
pub mod telegram;
mod text;
mod trace;

pub use factory::{
    build_or_placeholder, build_or_placeholder_with, build_provider, build_provider_with, probe,
    redact,
};
