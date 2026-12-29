//! Dogear: an open loops ledger for coding agents. The `dogear` command
//! line and `dogear mcp`, an MCP server over stdio, keep the same ledger:
//! a file of the agent session's own, mirrored to the Herdr terminal's
//! `herdr.dogear` label inside Herdr. `dogear herdr install` puts the
//! Herdr mod that shows it, built into the binary, into Herdr,
//! `dogear adopt` takes on what ended sessions left open,
//! `dogear setup` adds Dogear to the agents found and installs that mod,
//! and `dogear upgrade`, which `dogear mcp` runs daily, updates the binary.

pub mod adopt;
pub mod herdr;
pub mod job;
pub mod ledger;
pub mod mcp;
pub mod setup;
pub mod store;
pub mod upgrade;
