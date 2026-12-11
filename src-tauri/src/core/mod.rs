//! Editor-agnostic core. Nothing in here depends on Tauri, so the same
//! functions back the desktop UI and the MCP server (see `crate::mcp` and
//! docs/mcp.md).

pub mod archive;
pub mod askpass;
pub mod buildinfo;
pub mod causes;
pub mod changes;
pub mod compile;
pub mod crash;
pub mod diagnostics;
pub mod downloads;
pub mod edits;
pub mod error;
pub mod git;
pub mod github;
pub mod menu;
pub mod project;
pub mod refs;
#[cfg(windows)]
pub mod sandbox;
pub mod search;
pub mod settings;
pub mod spell;
pub mod synctex;
pub mod templates;
pub mod typst_engine;
pub mod typst_sync;
pub mod watch;
pub mod zotero;
pub mod zotero_library;
pub mod zotero_web;
