//! `dogear ui`, also `dogear pick`: the dogears of the workspace's
//! sessions, or of every workspace's, on a full screen for a person to
//! search, copy, print or paste into a Rex block, dismiss and take back.
//!
//! `App` is all of what it does without a terminal: the dogears, what is
//! selected and typed, and what a key comes to. A dismissal goes through
//! the dogear's own `Store`, so a session's Herdr label follows. `run` puts
//! it on the screen, drawn to `/dev/tty` so that stdout stays free for
//! `--print`, and reads the ledgers again every half second in a thread,
//! as each may ask Herdr for a label.

use crate::ledger::{self, Entry};
use crate::setup::on_path;
use crate::status;
use crate::store::{self, Error, Store};
use crate::workspace::{self, Group};
use crate::{job, setup};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use crossterm::{cursor, execute};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::{Frame, Terminal};
use std::env;
use std::fs::File;
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

/// How often the ledgers are read again.
const RELOAD: Duration = Duration::from_millis(500);

/// How long a key is waited for before looking for a reload.
const POLL: Duration = Duration::from_millis(100);

/// How long a message stays.
const SHOWN: Duration = Duration::from_secs(4);

/// Where Rex keeps its command line on macOS, for a shell without it on
/// `PATH`.
const REX_APP: &str = "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex";

/// What Enter does with the selected dogear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Copies it, and stays.
    Copy,
    /// Prints it to stdout, and exits.
    Print,
    /// Pastes it into this Rex block, and exits.
    Rex(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    all: bool,
    session: Option<String>,
    action: Action,
}

impl Options {
    /// `dogear ui <args>`, with the session named before the command, if
    /// one was. None when `args` make no sense.
    pub fn parse(args: &[String], session: Option<String>) -> Option<Options> {
        let mut options = Options {
            all: false,
            session,
            action: Action::Copy,
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let (flag, value) = match arg.split_once('=') {
                Some((flag, value)) => (flag, Some(value.to_string())),
                None => (arg.as_str(), None),
            };
            match (flag, value) {
                ("--all", None) => options.all = true,
                ("--print", None) if options.action == Action::Copy => {
                    options.action = Action::Print;
                }
                ("--session", value) => {
                    options.session = Some(stated(value.or_else(|| args.next().cloned()))?);
                }
                ("--rex-target", value) if options.action == Action::Copy => {
                    options.action = Action::Rex(stated(value.or_else(|| args.next().cloned()))?);
                }
                _ => return None,
            }
        }
        Some(options)
    }
}

/// A flag's value, unless it is missing or blank.
fn stated(value: Option<String>) -> Option<String> {
    let value = value?.trim().to_string();
    (!value.is_empty()).then_some(value)
}

/// Whose dogears are shown.
enum Scope {
    /// Those beside this ledger, the command's own, or everyone's.
    Groups { own: Store, all: bool },
    /// The session's with this id.
    Session(String),
}

impl Scope {
    fn load(&self) -> Result<Vec<Group>, Error> {
        match self {
            Scope::Groups { own, all } => workspace::gather(own, *all),
            // One whose dogears are all closed keeps no file.
            Scope::Session(id) => Ok(store::kept(id).map(Group::of).into_iter().collect()),
        }
    }
}

/// What a key asks of the screen.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Stay,
    Quit,
    /// Enter, on the dogear with this text.
    Pick(String),
}

/// A dismissal to take back.
struct Undo {
    store: Store,
    entry: Entry,
    /// The entry's place in its group.
    at: usize,
    /// The group as it was, for when it left the screen since.
    group: Group,
}

struct Message {
    text: String,
    error: bool,
    since: Instant,
}

/// The screen's state.
struct App {
    /// Whose dogears these are, as the top bar says.
    place: String,
    /// Whether they are every workspace's, so that each group names its.
    all: bool,
    action: Action,
    groups: Vec<Group>,
    /// The key of every group seen, in the order shown. A dismissal makes
    /// its session the last used, and must not move it under the cursor.
    order: Vec<String>,
    /// What was typed after `/`, while filtering.
    filter: Option<String>,
    /// The selected dogear, by its group's key and its id.
    selected: Option<(String, String)>,
    /// Its place among the dogears shown.
    at: usize,
    undo: Vec<Undo>,
    message: Option<Message>,
    /// How many changes were made here: a reload begun before the last
    /// one doesn't know of it.
    changes: u64,
    /// The first line of the list on the screen.
    top: usize,
}

impl App {
    fn new(place: String, all: bool, action: Action, groups: Vec<Group>) -> App {
        let mut app = App {
            place,
            all,
            action,
            groups: Vec::new(),
            order: Vec::new(),
            filter: None,
            selected: None,
            at: 0,
            undo: Vec::new(),
            message: None,
            changes: 0,
            top: 0,
        };
        app.reload(groups);
        app
    }

    /// Shows `groups` in place of what is there, the cursor staying on
    /// its dogear. Groups stay in the order they were first shown in, and a
    /// new one goes before the one it was read before.
    fn reload(&mut self, groups: Vec<Group>) {
        self.groups = groups;
        self.groups.retain(|group| !group.dogears.is_empty());
        let mut next = self.order.len();
        for group in self.groups.iter().rev() {
            let key = group.key();
            match self.order.iter().position(|known| *known == key) {
                Some(at) => next = at,
                None => self.order.insert(next, key),
            }
        }
        self.sort();
        self.settle();
    }

    fn sort(&mut self) {
        let order = &self.order;
        self.groups
            .sort_by_key(|group| order.iter().position(|key| *key == group.key()));
    }

    /// The dogears shown, those that hold what was typed, as the places of
    /// their group and of theirs in it.
    fn shown(&self) -> Vec<(usize, usize)> {
        let query = self.filter.as_deref().unwrap_or_default().trim();
        let query = ledger::fold(query);
        let holds = |entry: &Entry| ledger::fold(&entry.t).contains(&query);
        self.groups
            .iter()
            .enumerate()
            .flat_map(|(g, group)| {
                let entries = group.dogears.iter().enumerate();
                entries
                    .filter(|(_, entry)| holds(entry))
                    .map(move |(e, _)| (g, e))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn name(&self, (g, e): (usize, usize)) -> (String, String) {
        let group = &self.groups[g];
        (group.key(), group.dogears[e].id.clone())
    }

    /// Finds the selected dogear among those shown. If it has gone, the one
    /// now in its place is selected. With none shown, it stays selected
    /// for when the filter lets it back.
    fn settle(&mut self) {
        let shown = self.shown();
        let selected = self.selected.as_ref();
        let found = shown
            .iter()
            .position(|dogear_at| Some(&self.name(*dogear_at)) == selected);
        if let Some(at) = found {
            self.at = at;
        } else if let Some(last) = shown.len().checked_sub(1) {
            self.at = self.at.min(last);
            self.selected = Some(self.name(shown[self.at]));
        }
    }

    /// The selected dogear, if it is shown.
    fn current(&self) -> Option<(usize, usize)> {
        self.shown().get(self.at).copied()
    }

    /// Moves the cursor a dogear down or up, round at the ends.
    fn step(&mut self, down: bool) {
        let shown = self.shown();
        if !shown.is_empty() {
            let by = if down { 1 } else { shown.len() - 1 };
            self.at = (self.at + by) % shown.len();
            self.selected = Some(self.name(shown[self.at]));
        }
    }

    fn say(&mut self, text: impl Into<String>, error: bool) {
        self.message = Some(Message {
            text: text.into(),
            error,
            since: Instant::now(),
        });
    }

    fn key(&mut self, key: KeyEvent) -> Outcome {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return match key.code {
                KeyCode::Char('c') => Outcome::Quit,
                _ => Outcome::Stay,
            };
        }
        match key.code {
            KeyCode::Up => self.step(false),
            KeyCode::Down => self.step(true),
            KeyCode::Enter => {
                if let Some((g, e)) = self.current() {
                    return Outcome::Pick(self.groups[g].dogears[e].t.clone());
                }
            }
            code => match &mut self.filter {
                Some(query) => {
                    match code {
                        KeyCode::Esc => self.filter = None,
                        KeyCode::Backspace => {
                            query.pop();
                        }
                        KeyCode::Char(c) => query.push(c),
                        _ => return Outcome::Stay,
                    }
                    self.settle();
                }
                None => match code {
                    KeyCode::Esc | KeyCode::Char('q') => return Outcome::Quit,
                    KeyCode::Char('/') => self.filter = Some(String::new()),
                    KeyCode::Char('j') => self.step(true),
                    KeyCode::Char('k') => self.step(false),
                    KeyCode::Char('d') | KeyCode::Backspace | KeyCode::Delete => self.dismiss(),
                    KeyCode::Char('u') => self.restore(),
                    _ => {}
                },
            },
        }
        Outcome::Stay
    }

    /// Closes the selected dogear where it is kept.
    fn dismiss(&mut self) {
        let Some((g, e)) = self.current() else {
            return;
        };
        let group = self.groups[g].clone();
        let (store, entry) = (group.store(), group.dogears[e].clone());
        match store.close(std::slice::from_ref(&entry)) {
            Ok(true) => {
                self.undo.push(Undo {
                    store,
                    entry,
                    at: e,
                    group,
                });
                self.say("Dismissed · press u to undo", false);
            }
            Ok(false) => self.say("Already closed", false),
            Err(e) => return self.say(e.message, true),
        }
        self.changes += 1;
        self.groups[g].dogears.remove(e);
        self.groups.retain(|group| !group.dogears.is_empty());
        self.settle();
    }

    /// Takes back the last dogear dismissed.
    fn restore(&mut self) {
        let Some(undo) = self.undo.pop() else {
            return self.say("Nothing to undo", false);
        };
        if let Err(e) = undo.store.reopen(&undo.entry, undo.at) {
            self.undo.push(undo);
            return self.say(e.message, true);
        }
        self.changes += 1;
        let key = undo.group.key();
        let id = undo.entry.id.clone();
        match self.groups.iter_mut().find(|group| group.key() == key) {
            Some(group) if group.dogears.iter().any(|open| open.id == id) => {}
            Some(group) => {
                let at = undo.at.min(group.dogears.len());
                group.dogears.insert(at, undo.entry);
            }
            None => {
                let mut group = undo.group;
                group.dogears = vec![undo.entry];
                self.groups.push(group);
                self.sort();
            }
        }
        self.selected = Some((key, id));
        self.settle();
        self.say("Restored", false);
    }

    fn enter(&self) -> &'static str {
        match self.action {
            Action::Copy => "copy",
            Action::Print => "print",
            Action::Rex(_) => "paste",
        }
    }

    /// What the list says with no dogear to show.
    fn nothing(&self) -> String {
        match &self.filter {
            Some(query) if !self.groups.is_empty() => format!("Nothing matches \"{query}\"."),
            _ if self.all => "No dogears in any workspace.".into(),
            _ => format!("No dogears in {}.", self.place),
        }
    }

    /// The list's lines, `width` wide, and which one is selected.
    fn lines(&self, width: usize, now: u64) -> (Vec<Line<'static>>, usize) {
        let (mut lines, mut selected) = (Vec::new(), 0);
        let mut under = None;
        for (i, (g, e)) in self.shown().into_iter().enumerate() {
            let group = &self.groups[g];
            if under != Some(g) {
                if under.is_some() {
                    lines.push(Line::default());
                }
                under = Some(g);
                let title = fit(&group.title(self.all), width.saturating_sub(2));
                lines.push(Line::styled(format!(" {title}"), muted()));
            }
            let entry = &group.dogears[e];
            let age = entry.at.map(|at| ledger::age(at, now)).unwrap_or_default();
            let color = entry
                .at
                .and_then(|at| status::color(now.saturating_sub(at)))
                .map_or(muted(), |color| Style::new().fg(Color::Indexed(color)));
            // The mark, two spaces before the age, four for it, and one
            // at the end.
            let text = fit(&entry.t, width.saturating_sub(10));
            let (mark, style) = if i == self.at {
                selected = lines.len();
                (" › ", Style::new().add_modifier(Modifier::BOLD))
            } else {
                ("   ", Style::new())
            };
            lines.push(Line::from(vec![
                Span::styled(format!("{mark}{text}  "), style),
                Span::styled(format!("{age:>4}"), color),
            ]));
        }
        (lines, selected)
    }

    fn draw(&mut self, frame: &mut Frame, now: u64) {
        let filtering = u16::from(self.filter.is_some());
        let [bar, _, list, filter, message, help] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(filtering),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let width = usize::from(list.width);

        let open: usize = self.groups.iter().map(|group| group.dogears.len()).sum();
        let open = format!("{open} open");
        let place = fit(&self.place, width.saturating_sub(open.len() + 4));
        frame.render_widget(
            Line::from(vec![
                Span::styled(
                    format!(" {place}  "),
                    Style::new().add_modifier(Modifier::BOLD),
                ),
                Span::styled(open, muted()),
            ]),
            bar,
        );

        let (lines, selected) = self.lines(width, now);
        if lines.is_empty() {
            let nothing = format!(" {}", self.nothing());
            frame.render_widget(Line::styled(nothing, muted()), list);
        } else {
            // As little scrolled as shows the selected dogear, and, where
            // there is room, the line above, a group's header at its
            // first.
            let height = usize::from(list.height).max(1);
            self.top = self.top.min(selected - 1);
            self.top = self.top.max((selected + 1).saturating_sub(height));
            self.top = self.top.min(lines.len().saturating_sub(height));
            let shown: Vec<Line> = lines.into_iter().skip(self.top).take(height).collect();
            frame.render_widget(Paragraph::new(shown), list);
        }

        if let Some(query) = &self.filter {
            let line = Line::raw(format!(" / {query}"));
            let end = u16::try_from(line.width()).unwrap_or(u16::MAX);
            let x = filter.x + end.min(filter.width.saturating_sub(1));
            frame.render_widget(line, filter);
            frame.set_cursor_position((x, filter.y));
        }
        if let Some(said) = &self.message {
            let style = match said.error {
                true => Style::new().fg(Color::Red),
                false => Style::new(),
            };
            let text = fit(&ledger::normalize(&said.text), width.saturating_sub(2));
            frame.render_widget(Line::styled(format!(" {text}"), style), message);
        }
        let enter = self.enter();
        let keys = match self.filter {
            Some(_) => format!(" Enter {enter}   Esc clear"),
            None => format!(" / search   Enter {enter}   d dismiss   u undo   q quit"),
        };
        frame.render_widget(Line::styled(keys, muted()), help);
    }
}

fn muted() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

/// `text` in exactly `width` columns: cut short with an ellipsis, or
/// followed by spaces.
fn fit(text: &str, width: usize) -> String {
    let span = Span::raw(text);
    let whole = span.width();
    if whole <= width {
        return format!("{text}{}", " ".repeat(width - whole));
    }
    if width == 0 {
        return String::new();
    }
    let (mut cut, mut used) = (String::new(), 0);
    for grapheme in span.styled_graphemes(Style::new()) {
        let wide = Span::raw(grapheme.symbol).width();
        if used + wide > width - 1 {
            break;
        }
        cut += grapheme.symbol;
        used += wide;
    }
    format!("{cut}…{}", " ".repeat(width - 1 - used))
}

/// Whether the screen is up, for whichever of an exit and a panic comes
/// first to take it down.
static UP: AtomicBool = AtomicBool::new(false);

fn tty() -> io::Result<File> {
    File::options().write(true).open("/dev/tty")
}

/// Gives the terminal back as it was.
fn take_down() {
    if UP.swap(false, Ordering::SeqCst) {
        if let Ok(mut tty) = tty() {
            let _ = execute!(tty, LeaveAlternateScreen, cursor::Show);
        }
        let _ = disable_raw_mode();
    }
}

/// The terminal in raw mode, on its alternate screen, until dropped.
struct Screen {
    terminal: Terminal<CrosstermBackend<BufWriter<File>>>,
}

impl Screen {
    fn open() -> io::Result<Screen> {
        static HOOK: Once = Once::new();
        HOOK.call_once(|| {
            let hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                take_down();
                hook(info);
            }));
        });
        let mut out = tty()?;
        let terminal = Terminal::new(CrosstermBackend::new(BufWriter::new(tty()?)))?;
        enable_raw_mode()?;
        UP.store(true, Ordering::SeqCst);
        let screen = Screen { terminal };
        execute!(out, EnterAlternateScreen, cursor::Hide)?;
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        take_down();
    }
}

/// Runs `command`, giving it `input`, and says whether it went well, or
/// what it said.
fn feed(command: &mut Command, input: &str) -> Result<(), String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    match child.wait() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(status.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// `bytes` in base64, as OSC 52 takes them.
fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let bits = (0..3).fold(0, |bits, i| {
            bits << 8 | u32::from(three.get(i).copied().unwrap_or(0))
        });
        for i in 0..4 {
            text.push(match i <= three.len() {
                true => DIGITS[(bits >> (18 - 6 * i) & 63) as usize] as char,
                false => '=',
            });
        }
    }
    text
}

/// Puts `text` on the clipboard: through the first of the system's tools
/// that takes it, and through the terminal, by OSC 52, where none does or
/// over SSH, whose tools reach only the far machine's.
fn copy(text: &str) -> Result<(), String> {
    let tools: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    };
    let copied = tools.iter().any(|(name, args)| {
        on_path(name).is_some_and(|bin| {
            // Without a UTF-8 locale pbcopy garbles all but ASCII.
            let mut command = Command::new(bin);
            if cfg!(target_os = "macos") {
                command.env("LC_ALL", "en_US.UTF-8");
            }
            feed(command.args(*args), text).is_ok()
        })
    });
    let remote = ["SSH_CONNECTION", "SSH_TTY"]
        .iter()
        .any(|var| env::var_os(var).is_some_and(|value| !value.is_empty()));
    if copied && !remote {
        return Ok(());
    }
    let sent = tty().and_then(|mut tty| {
        write!(tty, "\x1b]52;c;{}\x07", base64(text.as_bytes()))?;
        tty.flush()
    });
    match sent {
        Err(e) if !copied => Err(format!("dogear: failed to copy: {e}")),
        _ => Ok(()),
    }
}

/// Types `text` at the prompt in the Rex block `block`, without Enter: a
/// dogear's text is one line, with no control characters.
fn send_to_rex(block: &str, text: &str) -> Result<(), String> {
    let bin = on_path("rex")
        .or_else(|| Some(PathBuf::from(REX_APP)).filter(|bin| bin.is_file()))
        .ok_or("dogear: rex not found")?;
    // Past `--`, a dogear that starts with a dash is no flag.
    let out = Command::new(bin)
        .args(["send", "-b", block, "--", text])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("dogear: failed to run rex: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let said = ledger::normalize(&String::from_utf8_lossy(&out.stderr));
    Err(match said.is_empty() {
        true => format!("rex: {}", out.status),
        false => format!("rex: {said}"),
    })
}

/// `dogear ui`.
pub fn run(options: Options) -> Result<(), Error> {
    let failed = |e: io::Error| Error::new(format!("dogear: {e}"));
    let current = store::current_workspace();
    let (scope, workspace) = match &options.session {
        Some(prefix) => {
            let kept = workspace::find(prefix, options.all)?;
            (Scope::Session(kept.id), kept.saved.workspace.or(current))
        }
        None => {
            // As a person sees it, also in an agent's shell.
            let session = store::session_from_env();
            let place = job::place(session.as_deref(), store::terminal_from_env());
            let own = Store::open(None, place.terminal)?;
            let all = options.all;
            (Scope::Groups { own, all }, current)
        }
    };
    let all = options.all && options.session.is_none();
    let place = match workspace {
        _ if all => "All workspaces".into(),
        Some(workspace) => workspace::folder(&workspace),
        None => "this workspace".into(),
    };
    if !io::stdin().is_terminal() {
        return Err(Error::new("dogear: ui needs a terminal"));
    }
    let mut app = App::new(place, all, options.action, scope.load()?);

    // Asked for with the changes made so far, each reload says so back.
    let (ask, asked) = mpsc::channel::<u64>();
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
        for changes in asked {
            thread::sleep(RELOAD);
            if tell.send((changes, scope.load())).is_err() {
                break;
            }
        }
    });
    let _ = ask.send(app.changes);

    let mut screen = Screen::open().map_err(failed)?;
    loop {
        app.message.take_if(|said| said.since.elapsed() > SHOWN);
        screen
            .terminal
            .draw(|frame| app.draw(frame, ledger::now()))
            .map_err(failed)?;
        if event::poll(POLL).map_err(failed)?
            && let Event::Key(key) = event::read().map_err(failed)?
            && key.kind != KeyEventKind::Release
        {
            match app.key(key) {
                Outcome::Stay => {}
                Outcome::Quit => return Ok(()),
                Outcome::Pick(text) => match &app.action {
                    Action::Copy => match copy(&text) {
                        Ok(()) => app.say("Copied", false),
                        Err(e) => app.say(e, true),
                    },
                    Action::Print => {
                        drop(screen);
                        setup::say(&text);
                        return Ok(());
                    }
                    // Sent with the screen still up, to say so if it fails.
                    Action::Rex(block) => match send_to_rex(block, &text) {
                        Ok(()) => return Ok(()),
                        Err(e) => app.say(e, true),
                    },
                },
            }
        }
        match told.try_recv() {
            Ok((changes, loaded)) => {
                match loaded {
                    Ok(groups) if changes == app.changes => app.reload(groups),
                    Ok(_) => {}
                    Err(e) => app.say(e.message, true),
                }
                let _ = ask.send(app.changes);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                return Err(Error::new("dogear: stopped reading the ledgers"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Kept;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use serde_json::{Value, json};
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;

    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 24 * 60 * 60;
    const CC: &str = "3f2a9c1b-0000-4000-8000-000000000001";
    const CX: &str = "0199aaaa-1111-7000-8000-000000000002";

    /// Writes the file of the session `id` with `dogears`, each a text and
    /// how old it is, in a workspace called `shop`.
    fn session(dir: &TempDir, id: &str, agent: &str, dogears: &[(&str, u64)]) -> PathBuf {
        let dogears: Vec<Value> = dogears
            .iter()
            .map(|(t, old)| json!({ "t": t, "at": NOW - old }))
            .collect();
        let file = dir.path().join(format!("{id}.json"));
        let data = json!({
            "session": id,
            "dogears": dogears,
            "workspace": "/code/shop",
            "agent": agent,
            "pane": "tmux:%1",
        });
        fs::write(&file, data.to_string()).unwrap();
        file
    }

    fn read(files: &[&Path]) -> Vec<Group> {
        files
            .iter()
            .filter_map(|file| Kept::read(file.to_path_buf()))
            .map(Group::of)
            .collect()
    }

    /// A Claude Code session with three dogears, and a Codex one with two.
    fn two(dir: &TempDir) -> (PathBuf, PathBuf) {
        let cc = [
            ("Decide retry limit", 60),
            ("Review PR draft", DAY),
            ("Pick a name", 0),
        ];
        let cx = [("Rename the CLI", 3 * DAY), ("Review the README", 2 * 3600)];
        (
            session(dir, CC, "claude-code", &cc),
            session(dir, CX, "codex", &cx),
        )
    }

    fn app(files: &[&Path]) -> App {
        App::new("shop".into(), false, Action::Copy, read(files))
    }

    fn press(app: &mut App, code: KeyCode) -> Outcome {
        app.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn kind(app: &mut App, text: &str) {
        for c in text.chars() {
            assert_eq!(press(app, KeyCode::Char(c)), Outcome::Stay);
        }
    }

    /// The text of the selected dogear, and none where none is shown.
    fn at(app: &App) -> &str {
        app.current()
            .map_or("", |(g, e)| app.groups[g].dogears[e].t.as_str())
    }

    fn said(app: &App) -> &str {
        app.message.as_ref().map_or("", |said| said.text.as_str())
    }

    fn screen(app: &mut App, width: u16, height: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| app.draw(frame, NOW)).unwrap();
        terminal.backend().buffer().clone()
    }

    fn rows(buffer: &Buffer) -> Vec<String> {
        let width = usize::from(buffer.area.width);
        let cells = buffer.content.chunks(width);
        cells
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .map(|row| row.trim_end().to_string())
            .collect()
    }

    fn parse(args: &[&str]) -> Option<Options> {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        Options::parse(&args, None)
    }

    #[test]
    fn options_say_whose_dogears_and_what_enter_does() {
        let options = |all, session: Option<&str>, action| {
            Some(Options {
                all,
                session: session.map(String::from),
                action,
            })
        };
        assert_eq!(parse(&[]), options(false, None, Action::Copy));
        assert_eq!(
            parse(&["--all", "--session", "3f2a", "--print"]),
            options(true, Some("3f2a"), Action::Print)
        );
        for args in [&["--rex-target", "b1"][..], &["--rex-target=b1"]] {
            assert_eq!(parse(args), options(false, None, Action::Rex("b1".into())));
        }
        assert_eq!(
            Options::parse(&[], Some("3f2a".into())),
            options(false, Some("3f2a"), Action::Copy)
        );
        for args in [
            &["--nope"][..],
            &["text"],
            &["--all=yes"],
            &["--session"],
            &["--session="],
            &["--rex-target"],
            &["--rex-target", " "],
            &["--print", "--rex-target", "b1"],
        ] {
            assert_eq!(parse(args), None, "{args:?}");
        }
    }

    #[test]
    fn keys_move_over_dogears_alone_and_round_at_the_ends() {
        let dir = tempfile::tempdir().unwrap();
        let (cc, cx) = two(&dir);
        let mut app = app(&[&cc, &cx]);
        assert_eq!(at(&app), "Decide retry limit");
        press(&mut app, KeyCode::Down);
        kind(&mut app, "jj");
        assert_eq!(at(&app), "Rename the CLI");
        kind(&mut app, "k");
        assert_eq!(at(&app), "Pick a name");
        kind(&mut app, "jjj");
        assert_eq!(at(&app), "Decide retry limit");
        press(&mut app, KeyCode::Up);
        assert_eq!(at(&app), "Review the README");
        assert_eq!(
            press(&mut app, KeyCode::Enter),
            Outcome::Pick("Review the README".into())
        );
        for code in [KeyCode::Esc, KeyCode::Char('q')] {
            assert_eq!(press(&mut app, code), Outcome::Quit);
        }
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        assert_eq!(app.key(ctrl('c')), Outcome::Quit);
        // No dismissal.
        assert_eq!(app.key(ctrl('d')), Outcome::Stay);
        assert_eq!(app.shown().len(), 5);
    }

    #[test]
    fn a_filter_narrows_whatever_the_case_and_takes_every_letter() {
        let dir = tempfile::tempdir().unwrap();
        let (cc, cx) = two(&dir);
        let mut app = app(&[&cc, &cx]);
        kind(&mut app, "/REVIEW");
        assert_eq!(app.shown(), [(0, 1), (1, 1)]);
        assert_eq!(at(&app), "Review PR draft");
        press(&mut app, KeyCode::Down);
        assert_eq!(
            press(&mut app, KeyCode::Enter),
            Outcome::Pick("Review the README".into())
        );

        // The letters that are keys elsewhere are typed here.
        kind(&mut app, "qdujk/");
        assert_eq!(app.filter.as_deref(), Some("REVIEWqdujk/"));
        assert_eq!(at(&app), "");
        assert_eq!(press(&mut app, KeyCode::Enter), Outcome::Stay);
        for _ in 0..6 {
            press(&mut app, KeyCode::Backspace);
        }
        // Back on the dogear it was on before nothing matched.
        assert_eq!(at(&app), "Review the README");

        assert_eq!(press(&mut app, KeyCode::Esc), Outcome::Stay);
        assert_eq!((app.filter.as_deref(), app.shown().len()), (None, 5));
        assert_eq!(at(&app), "Review the README");
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        kind(&mut app, "/");
        assert_eq!(app.key(ctrl_c), Outcome::Quit);
    }

    #[test]
    fn a_reload_keeps_the_cursor_on_its_dogear() {
        let dir = tempfile::tempdir().unwrap();
        let (cc, cx) = two(&dir);
        let mut app = app(&[&cc, &cx]);
        kind(&mut app, "jjj");
        assert_eq!(at(&app), "Rename the CLI");

        // One closed above it, one added, and its session now the last
        // used: the groups stay where they were.
        session(&dir, CC, "claude-code", &[("Pick a name", 0), ("New", 0)]);
        app.reload(read(&[&cx, &cc]));
        assert_eq!(at(&app), "Rename the CLI");
        assert_eq!(app.shown().len(), 4);
        assert_eq!(app.groups[0].title(false), "claude-code · 3f2a9c1b");

        // A session new to the screen goes where it was read.
        let pi = session(&dir, "pi-1", "pi", &[("Try it", 0)]);
        app.reload(read(&[&pi, &cc, &cx]));
        assert_eq!(app.groups[0].title(false), "pi · pi-1");
        assert_eq!(at(&app), "Rename the CLI");

        // Closed elsewhere, it leaves the cursor on the next.
        session(&dir, CX, "codex", &[("Review the README", 0)]);
        app.reload(read(&[&pi, &cc, &cx]));
        assert_eq!(at(&app), "Review the README");
        app.reload(read(&[&pi]));
        assert_eq!(at(&app), "Try it");
        app.reload(Vec::new());
        assert_eq!((at(&app), app.current()), ("", None));
        app.reload(read(&[&cc]));
        assert_eq!(at(&app), "Pick a name");
    }

    #[test]
    fn a_dismissal_closes_the_dogear_in_its_file_and_undo_puts_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let (cc, cx) = two(&dir);
        let before = Kept::read(cc.clone()).unwrap().saved;
        let codex = fs::read_to_string(&cx).unwrap();
        let mut app = app(&[&cc, &cx]);
        kind(&mut app, "jd");
        assert_eq!(said(&app), "Dismissed · press u to undo");
        assert_eq!(at(&app), "Pick a name");
        let texts = |file: &Path| -> Vec<String> {
            let kept = Kept::read(file.to_path_buf());
            let dogears = kept.map(|kept| kept.saved.dogears).unwrap_or_default();
            dogears.into_iter().map(|entry| entry.t).collect()
        };
        assert_eq!(texts(&cc), ["Decide retry limit", "Pick a name"]);

        // The rest of the session's, which removes its file.
        press(&mut app, KeyCode::Backspace);
        assert_eq!(at(&app), "Rename the CLI");
        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Delete);
        assert!(!cc.exists());
        assert_eq!(at(&app), "Rename the CLI");
        app.reload(read(&[&cc, &cx]));
        assert_eq!(app.groups.len(), 1);

        // Each comes back as it was, the last first, in the session's
        // place, and selected.
        kind(&mut app, "u");
        assert_eq!((said(&app), at(&app)), ("Restored", "Decide retry limit"));
        assert_eq!(app.groups[0].title(false), "claude-code · 3f2a9c1b");
        app.reload(read(&[&cc, &cx]));
        assert_eq!(at(&app), "Decide retry limit");
        kind(&mut app, "uu");
        assert_eq!(at(&app), "Review PR draft");
        let after = Kept::read(cc.clone()).unwrap().saved;
        // The ids, ages, order, workspace, agent and pane included.
        assert_eq!(after, before);
        app.reload(read(&[&cc, &cx]));
        assert_eq!(app.shown().len(), 5);
        kind(&mut app, "u");
        assert_eq!(said(&app), "Nothing to undo");
        assert_eq!(fs::read_to_string(&cx).unwrap(), codex);
    }

    #[test]
    fn a_dogear_closed_or_added_elsewhere_meanwhile_is_respected() {
        let dir = tempfile::tempdir().unwrap();
        let (cc, _) = two(&dir);
        let mut app = app(&[&cc]);
        session(&dir, CC, "claude-code", &[("Pick a name", 0)]);
        kind(&mut app, "d");
        assert_eq!(said(&app), "Already closed");
        kind(&mut app, "u");
        assert_eq!(said(&app), "Nothing to undo");

        app.reload(read(&[&cc]));
        kind(&mut app, "d");
        // Recorded again by its agent, it isn't doubled.
        session(&dir, CC, "claude-code", &[("Other", 0), ("pick a name", 0)]);
        kind(&mut app, "u");
        app.reload(read(&[&cc]));
        assert_eq!(app.shown().len(), 2);
    }

    #[test]
    fn a_ledger_that_cannot_be_written_says_so_and_keeps_the_dogear() {
        let dir = tempfile::tempdir().unwrap();
        let (cc, _) = two(&dir);
        let mut app = app(&[&cc]);
        // A directory in the file's place can't be read as one.
        fs::remove_file(&cc).unwrap();
        fs::create_dir(&cc).unwrap();
        kind(&mut app, "d");
        assert!(app.message.as_ref().unwrap().error);
        assert!(said(&app).contains("failed to read"), "{}", said(&app));
        assert_eq!((app.shown().len(), app.undo.len()), (3, 0));
    }

    #[test]
    fn the_screen_groups_dogears_under_their_sessions_with_ages_at_the_right() {
        let dir = tempfile::tempdir().unwrap();
        let (cc, cx) = two(&dir);
        let mut app = app(&[&cc, &cx]);
        let buffer = screen(&mut app, 60, 14);
        assert_eq!(
            rows(&buffer),
            [
                " shop                                                5 open",
                "",
                " claude-code · 3f2a9c1b",
                " › Decide retry limit                                    1m",
                "   Review PR draft                                       1d",
                "   Pick a name                                          now",
                "",
                " codex · 0199aaaa",
                "   Rename the CLI                                        3d",
                "   Review the README                                     2h",
                "",
                "",
                "",
                " / search   Enter copy   d dismiss   u undo   q quit",
            ]
        );
        let age = |row| buffer[(57, row)].style();
        assert!(age(3).add_modifier.contains(Modifier::DIM));
        assert_eq!(age(4).fg, Some(Color::Indexed(214)));
        assert_eq!(age(8).fg, Some(Color::Indexed(209)));

        kind(&mut app, "/readme");
        app.say("Copied", false);
        app.action = Action::Rex("b1".into());
        let filtered = rows(&screen(&mut app, 60, 8));
        assert_eq!(filtered[2], " codex · 0199aaaa");
        assert!(filtered[3].starts_with(" › Review the README"));
        assert_eq!(
            filtered[5..],
            [" / readme", " Copied", " Enter paste   Esc clear"]
        );
        kind(&mut app, "x");
        let none = rows(&screen(&mut app, 60, 8));
        assert_eq!(none[2], " Nothing matches \"readmex\".");
    }

    #[test]
    fn every_workspace_s_groups_name_theirs() {
        let dir = tempfile::tempdir().unwrap();
        let (cc, _) = two(&dir);
        let groups = read(&[&cc]);
        let mut app = App::new("All workspaces".into(), true, Action::Print, groups);
        let shown = rows(&screen(&mut app, 60, 10));
        assert!(shown[0].starts_with(" All workspaces "));
        assert_eq!(shown[2], " claude-code · 3f2a9c1b · shop");
        assert!(shown[9].contains("Enter print"));
        app.reload(Vec::new());
        let shown = rows(&screen(&mut app, 60, 10));
        assert_eq!(shown[2], " No dogears in any workspace.");
    }

    #[test]
    fn the_empty_screen_says_so() {
        let mut app = app(&[]);
        let shown = rows(&screen(&mut app, 40, 8));
        assert!(shown[0].ends_with("0 open"));
        assert_eq!(shown[2], " No dogears in shop.");
        for code in [KeyCode::Down, KeyCode::Enter, KeyCode::Char('d')] {
            assert_eq!(press(&mut app, code), Outcome::Stay);
        }
    }

    #[test]
    fn the_list_scrolls_with_the_cursor_and_fits_any_size() {
        let dir = tempfile::tempdir().unwrap();
        let texts: Vec<String> = (0..30).map(|n| format!("Dogear {n} 日本語")).collect();
        let dogears: Vec<(&str, u64)> = texts.iter().map(|text| (text.as_str(), 0)).collect();
        let file = session(&dir, CC, "claude-code", &dogears);
        let mut app = app(&[&file]);
        for n in 0..30 {
            let shown = rows(&screen(&mut app, 40, 10));
            let marked = shown.iter().find(|row| row.starts_with(" › ")).unwrap();
            assert!(marked.contains(&format!("Dogear {n} ")), "{marked}");
            kind(&mut app, "j");
        }
        // Round to the first, whose header shows.
        assert!(rows(&screen(&mut app, 40, 10))[2].contains("claude-code"));
        for (width, height) in [(1, 1), (3, 4), (9, 5), (12, 6), (200, 60)] {
            for keys in ["", "/", "jj"] {
                kind(&mut app, keys);
                screen(&mut app, width, height);
            }
            press(&mut app, KeyCode::Esc);
        }
    }

    #[test]
    fn text_is_cut_to_its_columns() {
        assert_eq!(fit("abc", 5), "abc  ");
        assert_eq!(fit("abcdef", 4), "abc…");
        // Wide characters take two, so one column may be left over.
        assert_eq!(fit("日本語", 4), "日… ");
        assert_eq!(fit("abc", 0), "");
    }

    #[test]
    fn base64_pads_as_osc_52_expects() {
        for (text, encoded) in [("", ""), ("M", "TQ=="), ("Ma", "TWE="), ("Man", "TWFu")] {
            assert_eq!(base64(text.as_bytes()), encoded);
        }
        assert_eq!(base64("é?>".as_bytes()), "w6k/Pg==");
    }
}
