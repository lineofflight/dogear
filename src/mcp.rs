//! `dogear mcp`: the ledger as an MCP server over stdio, its tools the
//! command line's `list`, `add` and `done`, and the instructions that
//! teach an agent when to use them, sent once, in `initialize`: those for
//! where it runs, as `instructions` has them. There is no tool to clear
//! the ledger, which is for a person to do, with `dogear clear`. Run by
//! the agent, it inherits the agent's session id, pane and working
//! directory, so it finds the same ledger the command line would there.
//! An agent that names the session in each call instead, as Codex and
//! Antigravity do in `_meta`, gets that session's.

use crate::ledger::{self, Entry, now};
use crate::store::{Error, Store};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::*;
use rmcp::service::RequestContext;
use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt, schemars, tool, tool_handler,
    tool_router,
};
use std::io;
use std::sync::{Arc, Mutex};

/// What the ledger is for, with two blanks: where the user sees it, and
/// what follows from that.
const LEDGER: &str = "Keep a ledger of dogears with this server's tools: questions the user hasn't answered, asks you parked or couldn't finish, and things waiting on the user or a background job. ";

/// Where the user has the ledger in sight, the agent keeps it out of its
/// replies.
const IN_SIGHT: &str = "The ledger is where the user sees them, so never write a dogears footer or list (\"Still open\", \"Carried\" or the like) in your replies, even if earlier replies had one; move its items into the ledger instead. When the user asks what's open, answer directly: `list`, then tell them.";

/// Where they have it nowhere, a turn that changed it says so, in a
/// line.
const OUT_OF_SIGHT: &str = "The ledger is where they are kept, so never write a recurring dogears footer or list (\"Still open\", \"Carried\" or the like) in your replies, even if earlier replies had one; move its items into the ledger instead. The user doesn't see the ledger from here, so in a turn where you added or closed a dogear, and only in such a turn, end your reply with one short line saying how many are open, like \"Dogear: 3 open.\" When the user asks what's open, answer directly: `list`, then tell them.";

/// When to record, and the rules for what, which hold everywhere.
const RULES: &str = "\
When a turn calls for recording something, that comes first, on its own: if these tools must be loaded, load them on their own, not alongside another tool, then `list`, then `add`, and only then start on the user's message, with no file search or read, and no text, before.

- Never add an ask you're working on now, or anything the user first hears of in your reply (a question it asks, what an agent's message just brought, a decision on that): those wait for the next turn.
- An idea or tangent parked for later in this turn, by the user (\"at some point\", \"let's park that\") or by you in your reply, goes in that same turn: `list`, then `add`, before you reply. Leave out what the user keeps for themselves (\"I'll say when\").
- At the start of each new turn, look back to your last reply to the user, past any agent or background messages since (an `<hc>` message, a task notification), and at your answers to those. If any of them left an unanswered question, pending choice, parked idea, or follow-up you put off, and this turn moves past it, with the user's message on something else or an agent or background message arriving before the user replied, record it immediately: `list`, then `add`, before any other tool call or any text.
- Treat a task you handed the user to do outside the chat (a message to send, a booking to fix, a draft or link to read) like an unanswered question, even with no question asked: until the user says they're on it, done with it, or dropping it, they may have missed it, so record it the same way.
- Check current dogears with `list` before updating (`add` or `done`), or before bringing up a previously recorded dogear. A dogear you recorded that is no longer there was dismissed: never add it back or ask about it again. Don't call `list` just because earlier turns left dogears open.
- Name each item in a few words; don't re-ask it in full.
- Leave out work already in hand (a running job, another agent on it, your next step once it reports) until it has been going for more than two hours; then record it once.
- Leave out waits on a third party, however long (a support ticket, an email reply, a vendor's or partner's approval): nobody here can act on them yet.
- Close an item with `done` once it's answered, done, or the user says to drop it. Close or update a background job's item in the turn its result lands.
";

const LAST_RULE: &str = "- Carry open items through compaction summaries and handoffs.";

/// How to keep the ledger, sent to every agent as it connects.
/// `ambient_surface` is whether the user sees their open dogears somewhere
/// besides the agent's replies, a status line or an agent's own footer:
/// without one, the agent says in a line when it changed them.
pub fn instructions(ambient_surface: bool) -> String {
    let sight = if ambient_surface {
        IN_SIGHT
    } else {
        OUT_OF_SIGHT
    };
    format!("{LEDGER}{sight}\n\n{RULES}{LAST_RULE}")
}

/// The instructions for where this process runs: with the ledger in the
/// user's sight as `status::ambient` has it.
pub fn instructions_here() -> String {
    instructions(crate::status::ambient())
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct AddArgs {
    /// Each dogear, in a few words.
    #[schemars(length(min = 1))]
    pub items: Vec<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct DoneArgs {
    /// Each dogear to close: its number in `list`, its id, or text found
    /// in it alone, whatever its case.
    #[schemars(length(min = 1))]
    pub items: Vec<String>,
}

/// The ledger as the agent reads it after a call, or what went wrong.
fn reply(result: Result<Vec<Entry>, Error>) -> CallToolResult {
    reply_after("", result)
}

/// `reply`, with `note` ahead of the ledger: what a call has to say
/// besides.
fn reply_after(note: &str, result: Result<Vec<Entry>, Error>) -> CallToolResult {
    match result {
        Ok(entries) if entries.is_empty() => {
            CallToolResult::success(vec![ContentBlock::text(format!("{note}No dogears."))])
        }
        Ok(entries) => {
            let ledger = ledger::numbered(&entries, now());
            CallToolResult::success(vec![ContentBlock::text(format!("{note}{ledger}"))])
        }
        Err(e) => CallToolResult::error(vec![ContentBlock::text(e.message)]),
    }
}

/// Where agents that give their MCP servers no session id in the
/// environment name the session beside each call, in `_meta`: Codex its
/// thread, Antigravity the conversation the user started, which a
/// subagent's call names too.
const SESSION_META: [(&str, &str); 2] = [
    ("threadId", "codex"),
    ("antigravity.google/root_conversation_id", "antigravity"),
];

/// What a session's file calls the agent that calls itself `client`, in
/// `initialize` or beside `server/discover`, for the agents known.
fn agent(client: &str) -> Option<&'static str> {
    match client {
        "claude-code" => Some("claude-code"),
        "pi" => Some("pi"),
        "codex-mcp-client" | "codex" => Some("codex"),
        "antigravity-client" | "antigravity" => Some("antigravity"),
        _ => None,
    }
}

/// Finds the ledger of a session, the server's own when none is named,
/// as that of the agent named, where one is.
pub type Open = dyn Fn(Option<String>, Option<String>) -> Result<Store, Error> + Send + Sync;

#[derive(Clone)]
pub struct Dogear {
    open: Arc<Open>,
    /// The agent, once it has said who it is and is one known.
    agent: Arc<Mutex<Option<&'static str>>>,
    /// How to keep the ledger, where this server runs.
    instructions: String,
    tool_router: ToolRouter<Dogear>,
}

#[tool_router]
impl Dogear {
    pub fn new(open: Arc<Open>) -> Self {
        Self {
            open,
            agent: Arc::default(),
            instructions: instructions_here(),
            tool_router: Self::tool_router(),
        }
    }

    /// The ledger of the session a call is made in: the one named beside
    /// the call, by an agent known by how it names it, else the server's
    /// own, as that of the agent that said who it is.
    fn store(&self, context: &RequestContext<RoleServer>) -> Result<Store, Error> {
        let named = SESSION_META.iter().find_map(|(name, agent)| {
            let id = context.meta.get(*name).and_then(|id| id.as_str())?;
            Some((id.to_string(), *agent))
        });
        match named {
            Some((session, agent)) => (self.open)(Some(session), Some(agent.into())),
            None => {
                let met = self.agent.lock().ok().and_then(|agent| *agent);
                (self.open)(None, met.map(String::from))
            }
        }
    }

    /// The agent said it is `client`: its session's file names it.
    fn meet(&self, client: &str) {
        if let (Some(agent), Ok(mut met)) = (agent(client), self.agent.lock()) {
            *met = Some(agent);
        }
    }

    #[tool(
        name = "list",
        description = "This session's dogears, numbered, each with its id and how long it has been open. Call before updating the ledger (`add` or `done`), when the user asks what's open, or before revisiting an earlier dogear, so dismissed dogears stay dropped. Skip it on unrelated turns.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list(&self, context: RequestContext<RoleServer>) -> Result<CallToolResult, McpError> {
        Ok(reply(self.store(&context).and_then(|store| store.load())))
    }

    #[tool(
        name = "add",
        description = "Record dogears, a few words each: a question, pending choice, parked idea or follow-up you put off, from your last reply to the user or your answers to agent messages since, that this turn moves past, whether the user's message is on something else or an agent or background message (an `<hc>` message, a task notification) came first, an idea parked for later in this turn, by the user or by you, or a task an earlier reply handed the user that they haven't confirmed. Never the ask you're working on now, anything the user first hears of in this turn's reply (a question it asks, what an agent's message just brought, a decision on that), what the user keeps for themselves (\"I'll say when\"), work in hand (a job or another agent on it, your next step once it reports) for under two hours, or a wait on a third party, such as a support ticket or an email reply. Ones already there are skipped. Returns the ledger.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn add(
        &self,
        Parameters(AddArgs { items }): Parameters<AddArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        Ok(reply(self.store(&context).and_then(|store| {
            let mut entries = store.load()?;
            if ledger::add(&mut entries, &items, now()) {
                store.save(&entries)?;
            }
            Ok(entries)
        })))
    }

    #[tool(
        name = "done",
        description = "Close dogears once answered, done or dropped, each by its number in `list`, by its id, or by text found in it. Text found in several dogears closes none of them: the reply lists those, to close the one meant by its id. Returns the ledger, after a line for each that matched no dogear.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn done(
        &self,
        Parameters(DoneArgs { items }): Parameters<DoneArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let mut note = String::new();
        let result = self.store(&context).and_then(|store| {
            let entries = store.load()?;
            let done = ledger::done(&entries, &items);
            if done.left != entries {
                store.save(&done.left)?;
            }
            let now = now();
            for token in &done.missed {
                note += &format!("No dogear matches {token:?}.\n");
            }
            for (token, matched) in &done.ambiguous {
                let lines: Vec<_> = matched.iter().map(|e| ledger::line(e, now)).collect();
                note += &ledger::ambiguity(token, &lines);
            }
            Ok(done.left)
        });
        Ok(reply_after(&note, result))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Dogear {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("dogear", env!("CARGO_PKG_VERSION")))
            .with_instructions(self.instructions.clone())
    }

    // The two ways an agent starts a server, each as rmcp answers it,
    // but for noting who the agent is.

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, McpError> {
        self.meet(&request.client_info.name);
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }

    async fn discover(
        &self,
        context: RequestContext<RoleServer>,
    ) -> Result<DiscoverResult, McpError> {
        if let Some(client) = context.meta.client_info() {
            self.meet(&client.name);
        }
        Ok(DiscoverResult::from_server_info(
            self.supported_protocol_versions().into_owned(),
            self.get_info(),
        ))
    }
}

/// Serves the ledgers `open` finds over stdin and stdout until the agent
/// hangs up. A signal ends it as it would any process: nothing is left
/// to tidy.
pub fn serve(
    open: impl Fn(Option<String>, Option<String>) -> Result<Store, Error> + Send + Sync + 'static,
) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let service = Dogear::new(Arc::new(open))
            .serve(rmcp::transport::stdio())
            .await
            .map_err(io::Error::other)?;
        service.waiting().await.map_err(io::Error::other)?;
        Ok(())
    })
}
