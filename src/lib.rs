//! Dogear: a ledger for coding agents. The `dogear` command
//! line and `dogear mcp`, an MCP server over stdio, keep the same ledger:
//! a file of the agent session's own. A person at a shell reads every
//! session's in the workspace, `dogear status` counts them for a status
//! line, and `dogear ui` shows them to pick from and dismiss, as the
//! Herdr mod and the Rex action do in a popup of their own. `dogear herdr
//! install` puts that mod, built into the binary, into Herdr, `dogear
//! adopt` takes on what ended sessions left open, `dogear setup` adds
//! Dogear to the agents found and installs the mod and the action,
//! `dogear doctor` says how that stands, and `dogear upgrade` updates the
//! binary, when a person runs it.

pub mod adopt;
pub mod doctor;
pub mod herdr;
pub mod ledger;
pub mod mcp;
pub mod setup;
pub mod status;
pub mod store;
pub mod ui;
pub mod upgrade;
pub mod workspace;
