// Dogear for Pi. Installed and managed by `dogear setup`: setup and upgrades
// overwrite this file, so don't edit it.
// @ts-nocheck

// Registers `dogear mcp` with the session's id, which Pi gives its shell
// commands but not its MCP servers, so each session keeps its own ledger.
export default function (pi) {
  // Fires on startup, reload, new, resume and fork.
  pi.on("session_start", (_event, ctx) => {
    // Nothing would connect the server, and Pi would report an error.
    if (process.argv.includes("--no-mcp")) return;
    try {
      const id = ctx?.sessionManager?.getSessionId?.();
      pi.registerMcpServer("dogear", {
        command: "dogear",
        args: ["mcp"],
        exposure: "direct",
        env: {
          ...(id ? { PI_SESSION_ID: id } : {}),
          // Inherited when Pi is started from another agent's shell.
          CLAUDE_CODE_SESSION_ID: "",
          ANTIGRAVITY_CONVERSATION_ID: "",
          CODEX_THREAD_ID: "",
        },
      });
    } catch {
      // A Pi without MCP support works on without Dogear.
    }
  });
}
