// Dogear for Herdr: the dogears of the workspace the focused terminal is in,
// its own and every session's there, as `dogear list --json` prints them,
// in a popup. It opens from the command palette's "Show dogears" or a key
// bound to mod.open in keys.json, and the same closes it.
//
// The list opens where the command palette does, as the palette looks and
// works: Herdr's popup frame, its search box (focused, filtering the dogears as
// you type) and its rows (closing ring, text, whose session, age turning into
// × under the pointer), the first selected, ↑/↓ moving the selection. Enter or
// a click on a row closes the list and pastes that dogear into the terminal's
// prompt, without sending it. ⌘⌫ (Ctrl+Backspace elsewhere) dismisses the
// selected dogear, as × does, and the list stays open; ⌘Z (Ctrl+Z elsewhere),
// with nothing typed, takes the last dismissal back. Esc or a click outside
// closes it.
//
// The ledgers are the files `dogear` keeps, on the machine the shown space
// lives on: every read and change here is a run of `dogear` there, in the
// focused terminal's folder.

import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input, ScrollHandle } from "gpui-base";
import { exec, home, spaces, panes, terminals, focused, theme, run, props, checking, window, closeOverlay } from "herdr";
import { parseList, fallbackCommand, aged, sessionTag, entryKey, filterEntries, doneArgs, addArgs, resolveLocation } from "./logic.js";

// The list, as the command palette: padding (less below, where the last row's
// own height already leaves room), search box height, row height, and as many
// rows as it shows before scrolling.
const LIST = { pad: 18, bottom: 12, search: 36, row: 32, shown: 10 };
// How often the ledgers are read again while the list shows.
const RELOAD = 2000;

function stageColor(t, stage) {
  if (stage === 1) return t.dim;
  if (stage === 2) return t.muted;
  if (stage === 3) return t.ansi3 ?? t.working ?? t.muted;
  return t.ansi1 ?? t.blocked ?? t.foreground;
}

// What `dogear` said went wrong, on one line.
function said(result) {
  const line = (result.stderr ?? "").trim().split("\n")[0];
  return line || `dogear exited ${result.code}`;
}

export default class Dogear extends View {
  init(_props, cx) {
    // The dogears listed, whether they were read yet, and what stopped that.
    this.entries = [];
    this.loaded = false;
    this.error = null;
    // Changes made here so far, and those still running: a read begun before
    // one, or during one, is thrown away.
    this.changes = 0;
    this.busy = 0;
    // The dogears dismissed while the list was open, the last one last.
    this.dismissed = [];
    this.hoveredKey = null;
    // The selected row, among those shown, and what was shown last.
    this.query = "";
    this.at = 0;
    this.shown = [];
    // Where `dogear` runs: the focused terminal's folder, else the shown
    // space's, on that space's machine. Found once, as the list opens.
    const loc = resolveLocation(focused(), panes(), terminals(), spaces());
    this.cwd = loc.cwd;
    this.machine = loc.machine;
    this.fallback = false;

    // The search box, as the palette's: it takes the keyboard as the list
    // opens (and again a moment later, as the palette does).
    this.scroll = ScrollHandle.new();
    this.input = InputState.new({ placeholder: "Search dogears…" });
    this.input.on("change", (_e, changeCx) => {
      this.query = this.input.value();
      this.at = 0;
      changeCx.notify();
    });
    this.input.on("submit", (_e, submitCx) => this.paste(submitCx, this.shown[this.at]));
    this.handle = cx.focus_handle();
    this.input.focus();
    // A check loads the mod for real, so it reads no ledger and starts nothing.
    if (checking()) return;

    cx.timer.after(600, () => this.input?.focus());
    cx.spawn((taskCx) => this.load(taskCx));
    // Each read redraws, so the ages keep up too.
    cx.timer.every(RELOAD, (tickCx) => this.load(tickCx));
  }

  // The search box gives the keyboard back, to the terminal, and goes.
  async close() {
    if (this.input) {
      try { this.input.blur(); } catch {}
      try { this.input.release(); } catch {}
      this.input = null;
    }
    if (this.scroll) {
      try { this.scroll.release(); } catch {}
      this.scroll = null;
    }
  }

  leave() {
    closeOverlay(props().overlay);
  }

  // Runs `dogear` where the focused terminal is. A Herdr started from the
  // Dock, or a remote machine's bare non-interactive shell, may not have it on
  // its PATH, so a run that can't start (or exits 127) is tried again where the
  // installer puts it: the binary in ~/.local/bin here, a shell with the usual
  // bin directories on its PATH on a remote machine. Found so, it is run so
  // from then on.
  async call(args) {
    const options = { on: this.machine };
    if (this.cwd) options.cwd = this.cwd;
    if (this.fallback) {
      const next = fallbackCommand(args, this.machine, home());
      return await exec(next.bin, next.args, options);
    }
    let result = null;
    try {
      result = await exec("dogear", args, options);
      if (result.code !== 127) return result;
    } catch {}
    const next = fallbackCommand(args, this.machine, home());
    result = await exec(next.bin, next.args, options);
    if (result.code !== 127) this.fallback = true;
    return result;
  }

  // Reads the ledgers again, unless a change is under way or was made
  // meanwhile, which reads them itself once done.
  async load(cx) {
    if (checking() || this.busy) return;
    const changes = this.changes;
    let entries = null;
    let error = null;
    try {
      const result = await this.call(["list", "--json"]);
      if (result.code === 0) entries = parseList(result.stdout);
      else error = said(result);
    } catch {
      error = "Can't run dogear here.";
    }
    if (changes !== this.changes || this.busy) return;
    this.loaded = true;
    this.error = error;
    if (entries) this.entries = entries;
    cx.notify();
  }

  // Makes a change with `dogear`, then reads the ledgers again.
  change(cx, work) {
    this.changes++;
    this.busy++;
    cx.spawn(async (taskCx) => {
      try {
        await work();
      } catch {}
      this.busy--;
      await this.load(taskCx);
    });
  }

  // Closes the list and puts `entry`'s text in the terminal's prompt, by way
  // of the clipboard and Herdr's own paste, so it isn't sent. The dogear stays.
  paste(cx, entry) {
    if (!entry || checking()) return;
    cx.write_to_clipboard(entry.text);
    try { this.input?.blur(); } catch {}
    this.leave();
    run("terminal.paste");
  }

  // Dismisses a dogear, at once on screen and then in its ledger. One that
  // couldn't be closed comes back with the next read.
  dismiss(cx, entry) {
    if (!entry) return;
    const key = entryKey(entry);
    this.entries = this.entries.filter((e) => entryKey(e) !== key);
    this.dismissed.push(entry);
    this.hoveredKey = null;
    cx.notify();
    if (checking()) return;
    this.change(cx, async () => {
      let closed = false;
      try {
        closed = (await this.call(doneArgs(entry))).code === 0;
      } catch {}
      if (!closed) this.dismissed = this.dismissed.filter((e) => e !== entry);
    });
  }

  // Records the last dogear dismissed here again. A session whose last
  // dogear was closed keeps no file to find it by, so there it goes to the
  // workspace's own ledger.
  undo(cx) {
    const entry = this.dismissed.pop();
    if (!entry || checking()) return;
    this.change(cx, async () => {
      let added = false;
      try {
        added = (await this.call(addArgs(entry))).code === 0;
      } catch {}
      if (!added && entry.session) await this.call(["add", entry.text]);
    });
  }

  dismissButton(t, id, entry) {
    return div()
      .id(id)
      .w(26)
      .h(18)
      .flex_none()
      .flex()
      .items_center()
      .justify_end()
      .pr(2)
      .rounded(5)
      .cursor_pointer()
      .text_color(t.muted)
      .hover((s) => s.text_color(t.foreground))
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
      .on_click((_e, cx) => {
        cx.stop_propagation();
        this.dismiss(cx, entry);
      })
      .child(svg("mods/pane/close.svg").size(11));
  }

  // A row, as the command palette's: muted until selected or under the
  // pointer.
  row(t, entry, i, now) {
    const key = entryKey(entry);
    const isHovered = this.hoveredKey === key;
    const on = i === this.at;
    const { age, stage } = aged(entry, now);
    const tag = sessionTag(entry);
    const arcColor = stageColor(t, stage);
    return h_flex()
      .id(`dogear-row-${i}`)
      .h(LIST.row)
      .flex_none()
      .mx(6)
      .px(10)
      .gap(10)
      .items_center()
      .rounded(7)
      .cursor_pointer()
      .text_size(12.8)
      .when(on, (el) => el.bg(t.selected))
      .hover((s) => s.bg(t.hover))
      .on_hover((over, cx) => {
        if (over) this.hoveredKey = key;
        else if (this.hoveredKey === key) this.hoveredKey = null;
        cx.notify();
      })
      .on_click((_e, cx) => this.paste(cx, entry))
      .tooltip([age, tag, entry.text].filter(Boolean).join(" · "))
      .child(svg(`mods/dogear/arc-${stage}.svg`).size(12).flex_none().text_color(arcColor))
      .child(div().flex_1().min_w(0).truncate().text_color(on || isHovered ? t.foreground : t.muted).child(entry.text))
      .when(Boolean(tag), (row) => row.child(div().flex_none().max_w(200).truncate().text_size(11.5).text_color(t.dim).child(tag)))
      .when(!isHovered, (row) =>
        row.child(div().w(26).flex_none().text_right().text_size(11.5).text_color(stage >= 3 ? arcColor : t.dim).child(age))
      )
      .when(isHovered, (row) => row.child(this.dismissButton(t, `dogear-dismiss-${i}`, entry)));
  }

  // The list, as the command palette lays out its own: padding, its search
  // box, and rows of its height and type, scrolling past as many rows as it
  // shows; the dogears whose text or session holds what was typed, in any
  // case. Its keys, the search box focused or not: ↑/↓ (round at the ends,
  // kept in view), ⌘⌫ to dismiss the selected dogear, ⌘Z to take that back,
  // Esc to close; Enter is the search box's submit.
  render() {
    const t = theme();
    const now = Date.now();
    const shown = filterEntries(this.entries, this.query);
    this.at = Math.min(this.at, Math.max(0, shown.length - 1));
    this.shown = shown;
    const rows = shown.map((entry, i) => this.row(t, entry, i, now));
    let empty = "No dogears here.";
    if (this.error) empty = this.error;
    else if (!this.loaded && !checking()) empty = "";
    else if (this.entries.length) empty = `Nothing matches "${this.query.trim()}".`;
    return v_flex()
      .id("dogear")
      .track_focus(this.handle)
      .w_full()
      .min_h(0)
      .pt(LIST.pad)
      .px(LIST.pad)
      .pb(LIST.bottom)
      .gap(10)
      .bg(t.popover)
      .on_key_down((e, cx) => {
        const count = this.shown.length;
        // ⌘ on macOS, Ctrl elsewhere.
        const mod = e.modifiers?.platform || (window()?.platform !== "macos" && e.modifiers?.control);
        if (e.key === "escape") {
          cx.stop_propagation();
          this.leave();
        } else if ((e.key === "down" || e.key === "up") && count) {
          cx.stop_propagation();
          this.at = (this.at + (e.key === "down" ? 1 : count - 1)) % count;
          this.scroll?.scroll_to_item(this.at);
          cx.notify();
        } else if (e.key === "backspace" && mod && count) {
          // Backspace alone edits the search.
          cx.stop_propagation();
          this.dismiss(cx, this.shown[this.at]);
        } else if (e.key === "z" && mod && !e.modifiers?.shift && !this.query && this.dismissed.length) {
          // With something typed, it is the search box's own undo.
          cx.stop_propagation();
          this.undo(cx);
        }
      })
      .child(
        h_flex()
          .h(LIST.search)
          .flex_none()
          .px(10)
          .gap(10)
          .items_center()
          .rounded(9)
          .border_1()
          .border_color(t.accent)
          .bg(t.background)
          .child(svg("mods/workspace-chrome/search.svg").size(16).text_color(t.dim))
          .when(Boolean(this.input), (el) => el.child(Input.new(this.input).flex_1().h_full().text_size(12.8).text_color(t.foreground)))
          .child(div().text_size(11).text_color(t.dim).child("Esc"))
      )
      .child(
        rows.length
          ? v_flex()
              .id("dogear-rows")
              .when(rows.length > LIST.shown, (el) => el.h(LIST.shown * LIST.row).overflow_y_scrollbar().when(Boolean(this.scroll), (s) => s.track_scroll(this.scroll)))
              .children(rows)
          : div().px(16).py(14).text_size(13).text_color(t.dim).child(empty)
      );
  }
}
