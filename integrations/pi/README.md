# Dogear for Pi

An extension that registers Dogear's MCP server with Pi, for each session.

- `dogear.ts`: on each session start, registers `dogear mcp` with the session's id, which Pi gives its shell commands but not its MCP servers, and with its tools exposed directly rather than through codemode. So each session keeps its own ledger, and its Herdr tab shows it at once.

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
