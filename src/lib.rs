//! Dogear: an open loops ledger for coding agents. The `dogear` command
//! line and `dogear mcp`, an MCP server over stdio, keep the same ledger:
//! a file of the agent session's own, mirrored to the Herdr terminal's
//! `herdr.dogear` label inside Herdr. A person at a shell reads every
//! session's in the workspace, and `dogear status` counts them for a
//! status line. `dogear herdr install` puts the Herdr mod that shows the
//! label, built into the binary, into Herdr, `dogear adopt` takes on what
//! ended sessions left open, `dogear setup` adds Dogear to the agents
//! found and installs that mod, `dogear doctor` says how that stands,
//! `dogear ui` shows a person the loops to pick from and dismiss, and
//! `dogear upgrade` updates the binary, when a person runs it.

pub mod adopt;
pub mod doctor;
pub mod herdr;
pub mod job;
pub mod ledger;
pub mod mcp;
pub mod setup;
pub mod status;
pub mod store;
pub mod ui;
pub mod upgrade;
pub mod workspace;
