//! GridCraft's MCP server.
//!
//! [Model Context Protocol](https://modelcontextprotocol.io) over newline-delimited JSON-RPC 2.0.
//! The server exposes GridCraft as MCP tools and resources and forwards everything to a
//! [`Backend`]; [`Headless`] is the in-process one the tests use. Vendored by Nghiên without the
//! TCP control channel (see VENDORED.md).
//!
//! Entry points: [`Server::serve`] (stdio loop) and [`Server::handle_line`] (one message).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod backend;
mod headless;
mod server;
mod tools;

pub use backend::Backend;
pub use headless::Headless;
pub use server::{Brand, COMMANDS_URI, FUNCTIONS_URI, PROTOCOL_VERSION, SUPPORTED_VERSIONS, Server, WORKBOOK_URI};
pub use tools::{ToolResult, call_tool, tool_definitions};

#[cfg(test)]
mod tests;
