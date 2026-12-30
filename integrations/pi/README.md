# Dogear for Pi

An extension that registers Dogear's MCP server with Pi, for each session, tells the model how to use it and shows the count of open loops in the footer.

- `dogear.ts`: on each session start, registers `dogear mcp` with the session's id, which Pi gives its shell commands but not its MCP servers, and with its tools exposed directly rather than through codemode. So each session keeps its own ledger, and its Herdr tab shows it at once.
- Pi shows its model a server's tools but not its instructions, so before each run the extension adds them (`dogear instructions`) to the system prompt.
- At the start of a session and after each of the model's turns it sets the footer status to `dogear status`, as `Dogear: 3 open · 2d`, and clears it with none open. With a footer to show it (the TUI, or an RPC client), the server is told so (`DOGEAR_SURFACE=1`) and replies leave the count out; in print mode a reply that changed the ledger says it in a line.

## Install

Install `dogear` on your `PATH` first (see the [main README](../../README.md)). Then `dogear setup` installs the extension, or, from a Dogear checkout:

```sh
mkdir -p ~/.pi/agent/extensions
cp integrations/pi/dogear.ts ~/.pi/agent/extensions/
```

With `PI_CODING_AGENT_DIR` set, it goes in `extensions/` there. Restart Pi, or run `/reload`, to pick it up.

`dogear setup` and upgrades overwrite the file, but leave a symlink alone. Don't add Dogear to Pi's `mcp.json` as well: a server of the same name there wins, and gets no session id.

## Test

Try it in a throwaway folder, which starts signed out and without your settings:

```sh
PI_CODING_AGENT_DIR=$(mktemp -d) pi -e ./integrations/pi/dogear.ts
```

`/mcp` lists the `dogear` server.

Checked against Pi 1.12.0 over `--mode rpc` and `-p`, with a stand-in model on localhost: the instructions are in the system prompt of each request, `setStatus` follows each `add`, a resumed session shows its count at once, and `--no-mcp` adds neither.
