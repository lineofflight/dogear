import test from "node:test";
import assert from "node:assert/strict";
import { parseList, formatAge, ageStage, aged, sessionTag, entryKey, filterEntries, doneArgs, addArgs, fallbackCommand, REMOTE_SH, resolveLocation } from "../integrations/herdr/mods/dogear/logic.js";

const SESSION = "3f2a9c1b-0000-4000-8000-000000000001";

// What `dogear list --json` prints for a workspace: its own, then a session's.
const LISTED = JSON.stringify([
  { id: "a3f1", t: "Decide retry limit", at: 1700 },
  { id: "0b2c", t: "  Pick a\nname " },
  { id: "c4d5", t: "Rotate the staging key", at: 1800.9, session: SESSION, agent: "claude-code", resume: `claude --resume ${SESSION}` },
  { id: "e6f7", t: "Ask about the login bug", session: "pi-1" },
]);

test("parseList reads the workspace's own dogears and each session's, in the order printed", () => {
  assert.deepEqual(parseList(LISTED), [
    { id: "a3f1", text: "Decide retry limit", at: 1700, session: null, agent: null },
    { id: "0b2c", text: "Pick a name", at: null, session: null, agent: null },
    { id: "c4d5", text: "Rotate the staging key", at: 1800, session: SESSION, agent: "claude-code" },
    { id: "e6f7", text: "Ask about the login bug", at: null, session: "pi-1", agent: null },
  ]);
});

test("parseList reads anything else as none, and skips what is no dogear", () => {
  assert.deepEqual(parseList(undefined), []);
  assert.deepEqual(parseList(""), []);
  assert.deepEqual(parseList("{bad-json"), []);
  assert.deepEqual(parseList('{"not":"an-array"}'), []);
  // No text, no id, a bare string, a number, null.
  assert.deepEqual(parseList('[{"id":"a3f1","t":"  "}, {"t":"No id"}, "Plain", 42, null, {"id":"0b2c","t":"Kept","at":-5}]'), [
    { id: "0b2c", text: "Kept", at: null, session: null, agent: null },
  ]);
});

test("formatAge and ageStage format durations and bucket into 4 closing-arc stages", () => {
  assert.equal(formatAge(15_000), "<1m");
  assert.equal(formatAge(15 * 60_000), "15m");
  assert.equal(formatAge(3 * 3_600_000), "3h");
  assert.equal(formatAge(2 * 86_400_000), "2d");
  assert.equal(formatAge(21 * 86_400_000), "3w");

  assert.equal(ageStage(10 * 60_000), 1);
  assert.equal(ageStage(2 * 3_600_000), 2);
  assert.equal(ageStage(2 * 86_400_000), 3);
  assert.equal(ageStage(5 * 86_400_000), 4);
});

test("aged gives a dogear its age and stage, and neither words nor a later stage without a time", () => {
  const now = 1_000_000_000;
  const at = (ms) => ({ at: (now - ms) / 1000 });
  assert.deepEqual(aged(at(15 * 60_000), now), { ageMs: 15 * 60_000, age: "15m", stage: 1 });
  assert.deepEqual(aged(at(2 * 86_400_000), now), { ageMs: 2 * 86_400_000, age: "2d", stage: 3 });
  assert.deepEqual(aged(at(5 * 86_400_000), now), { ageMs: 5 * 86_400_000, age: "5d", stage: 4 });
  // A clock that ran ahead is no negative age.
  assert.deepEqual(aged(at(-60_000), now), { ageMs: 0, age: "<1m", stage: 1 });
  assert.deepEqual(aged({ at: null }, now), { ageMs: null, age: "", stage: 1 });
});

test("sessionTag names a session's agent and its id cut short, and nothing for the workspace's own", () => {
  const [own, , claude, pi] = parseList(LISTED);
  assert.equal(sessionTag(own), "");
  assert.equal(sessionTag(claude), "claude-code · 3f2a9c1b");
  assert.equal(sessionTag(pi), "session · pi-1");
});

test("entryKey tells apart dogears of two ledgers that share an id", () => {
  const own = { id: "a3f1", session: null };
  const other = { id: "a3f1", session: SESSION };
  assert.notEqual(entryKey(own), entryKey(other));
  assert.equal(entryKey(other), entryKey({ id: "a3f1", session: SESSION }));
});

test("filterEntries keeps the dogears whose text or session holds what was typed, in any case", () => {
  const entries = parseList(LISTED);
  const texts = (query) => filterEntries(entries, query).map((entry) => entry.text);
  assert.equal(filterEntries(entries, ""), entries);
  assert.equal(filterEntries(entries, "   "), entries);
  assert.deepEqual(texts("RETRY"), ["Decide retry limit"]);
  assert.deepEqual(texts(" the "), ["Rotate the staging key", "Ask about the login bug"]);
  assert.deepEqual(texts("claude-code"), ["Rotate the staging key"]);
  assert.deepEqual(texts("3f2a"), ["Rotate the staging key"]);
  assert.deepEqual(texts("nothing like it"), []);
});

test("doneArgs and addArgs name the session a dogear is in, and none for the workspace's own", () => {
  const [own, , claude] = parseList(LISTED);
  assert.deepEqual(doneArgs(own), ["done", "a3f1"]);
  assert.deepEqual(doneArgs(claude), ["--session", SESSION, "done", "c4d5"]);
  assert.deepEqual(addArgs(own), ["add", "Decide retry limit"]);
  assert.deepEqual(addArgs(claude), ["--session", SESSION, "add", "Rotate the staging key"]);
});

test("fallbackCommand runs the binary in ~/.local/bin on this machine", () => {
  for (const machine of [null, undefined]) {
    assert.deepEqual(fallbackCommand(["list", "--json"], machine, "/Users/me"), {
      bin: "/Users/me/.local/bin/dogear",
      args: ["list", "--json"],
    });
  }
});

test("fallbackCommand runs dogear through sh on a remote machine, args kept whole", () => {
  const args = ["add", "it's a $(bad) thing; rm -rf *", "two  words"];
  assert.deepEqual(fallbackCommand(args, "rig", "/Users/me"), {
    bin: "sh",
    args: ["-c", REMOTE_SH, "_", ...args],
  });
  assert.match(REMOTE_SH, /\.local\/bin/);
  assert.match(REMOTE_SH, /exec dogear "\$@"$/);
});

test("resolveLocation prefers the foreground folder and the terminal's machine", () => {
  const f = { pane: "p1", shown: "rig/t16v", cwd: "/home/deploy" };
  const panes = [{ pane: "p1", cwd: "/home/deploy" }];
  const terms = [{ address: "rig/t16v", cwd: "/home/deploy", foreground: { cwd: "/home/deploy/code/isbnio" } }];
  const spaces = [{ active: true, folder: "/wrong", machine: "local" }];
  assert.deepEqual(resolveLocation(f, panes, terms, spaces), { cwd: "/home/deploy/code/isbnio", machine: "rig" });
});

test("resolveLocation falls back from pane to focused to space to null", () => {
  const spaces = [{ active: true, folder: "/space", machine: "rig" }];
  assert.equal(resolveLocation({ pane: "p1", cwd: "/f" }, [{ pane: "p1", cwd: "/pane" }], [], spaces).cwd, "/pane");
  assert.equal(resolveLocation({ pane: "p1", cwd: "/f" }, [{ pane: "p1" }], [], spaces).cwd, "/f");
  assert.deepEqual(resolveLocation({ pane: "p1" }, [{ pane: "p1" }], [], spaces), { cwd: "/space", machine: "rig" });
  assert.deepEqual(resolveLocation(null, [], [], []), { cwd: null, machine: null });
});

test("resolveLocation takes a layout terminal block's machine from its address", () => {
  const spaces = [{ active: true, folder: "/space", machine: "other" }];
  assert.equal(resolveLocation({ pane: null, terminal: "t7" }, [], [], spaces).machine, null);
  assert.equal(resolveLocation({ pane: null, terminal: "rig/t7" }, [], [], spaces).machine, "rig");
});
