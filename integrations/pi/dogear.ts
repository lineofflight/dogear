// Dogear for Pi. Installed and managed by `dogear setup`: setup and upgrades
// overwrite this file, so don't edit it.
// @ts-nocheck

import { execFile } from "node:child_process";

// Registers `dogear mcp` with the session's id, which Pi gives its shell
// commands but not its MCP servers, so each session keeps its own ledger.
// Pi shows its model a server's tools but not its instructions, so those
// go into the system prompt, and the count of open loops into the footer.
export default function (pi) {
  // The server's instructions for this session, once asked for.
  let instructions = Promise.resolve("");

  // What `dogear <args>` prints, nothing if it fails or takes too long.
  const dogear = (args, env) =>
    new Promise((resolve) => {
      execFile(
        "dogear",
        args,
        { env: { ...process.env, ...env }, timeout: 3000 },
        (error, stdout) => resolve(error ? "" : String(stdout)),
      );
    });

  // The session's own, whatever agent's shell Pi was started from.
  const session = (ctx) => {
    const id = ctx?.sessionManager?.getSessionId?.();
    return {
      ...(id ? { PI_SESSION_ID: id } : {}),
      // Inherited when Pi is started from another agent's shell.
      CLAUDE_CODE_SESSION_ID: "",
      ANTIGRAVITY_CONVERSATION_ID: "",
      CODEX_THREAD_ID: "",
      // With a footer to show the count in, replies needn't say it.
      ...(ctx?.hasUI ? { DOGEAR_SURFACE: "1" } : {}),
    };
  };

  // `3 open · 2d` in the footer, and nothing with none open.
  const show = async (ctx) => {
    const env = session(ctx);
    if (!ctx?.hasUI || !env.PI_SESSION_ID) return;
    const args = ["status", "--session", env.PI_SESSION_ID, "--color=never"];
    const status = (await dogear(args, env)).trim();
    ctx.ui?.setStatus?.("dogear", status ? `Dogear: ${status}` : undefined);
  };

  // Fires on startup, reload, new, resume and fork.
  pi.on("session_start", (_event, ctx) => {
    // Nothing would connect the server, and Pi would report an error.
    if (process.argv.includes("--no-mcp")) return;
    try {
      const env = session(ctx);
      pi.registerMcpServer("dogear", {
        command: "dogear",
        args: ["mcp"],
        exposure: "direct",
        env,
      });
      instructions = dogear(["instructions"], env);
      show(ctx);
    } catch {
      // A Pi without MCP support works on without Dogear.
    }
  });

  pi.on("before_agent_start", async (event) => {
    const text = (await instructions).trim();
    if (!text) return;
    return {
      systemPrompt: `${event.systemPrompt}\n\n# Dogear\n\nThe dogear MCP server's instructions:\n\n${text}`,
    };
  });

  // After each of the model's turns, its tool calls done.
  pi.on("turn_end", (_event, ctx) => {
    if (process.argv.includes("--no-mcp")) return;
    show(ctx).catch(() => {});
  });
}
