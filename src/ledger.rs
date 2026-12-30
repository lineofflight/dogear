//! The ledger: its entries, as Herdr's `herdr.dogear` label holds them, and
//! what adding and closing do to them. Each entry has a short id, four
//! hex digits made from its text, so it stays the same wherever the entry
//! is read, also by something that dropped it, as Herdr's mod does when it
//! dismisses another.

use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

/// One open loop: its id, its text, on one line, and when it was added,
/// in Unix seconds, where known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub t: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

/// The time, in Unix seconds.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// `text` on one line, every run of whitespace one space, and with no
/// control characters: a loop is printed to a terminal, and anyone may
/// have written it (an agent's call, `--terminal <id> add`, a label), an
/// escape sequence included.
pub fn normalize(text: &str) -> String {
    let shown: String = text
        .chars()
        .filter(|c| c.is_whitespace() || !c.is_control())
        .collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` without control characters, for a name read from a file or
/// the environment that is printed to a terminal.
pub fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// Text compared whatever its case.
pub(crate) fn fold(text: &str) -> String {
    text.to_lowercase()
}

/// FNV-1a, a hash that stays the same from one build to the next.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| {
        (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Whether `id` is one an entry may have: four lowercase hex digits, a
/// letter among them, so that none reads as a number in the list.
fn is_id(id: &str) -> bool {
    id.len() == 4
        && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && id.bytes().any(|b| b.is_ascii_lowercase())
}

/// The id of the entry `text` among those that have `taken`: the hash of
/// its text, whatever its case, and the next one free should another
/// entry have it.
fn id_for(text: &str, taken: &HashSet<String>) -> String {
    let mut hash = fnv1a(fold(text).as_bytes()) as u16;
    loop {
        let id = format!("{hash:04x}");
        if is_id(&id) && !taken.contains(&id) {
            return id;
        }
        hash = hash.wrapping_add(1);
    }
}

/// Gives every entry an id of its own: one that has none, or one an
/// earlier entry has, gets the one its text makes.
fn settle(entries: &mut [Entry]) {
    let mut taken = HashSet::new();
    for entry in entries {
        if !is_id(&entry.id) || taken.contains(&entry.id) {
            entry.id = id_for(&entry.t, &taken);
        }
        taken.insert(entry.id.clone());
    }
}

/// The entries in `raw`: a JSON array of plain strings or `{"id", "t",
/// "at"}` objects. Anything else reads as none, so a corrupt ledger starts
/// over.
pub fn parse(raw: &str) -> Vec<Entry> {
    serde_json::from_str(raw)
        .map(|value| from_value(&value))
        .unwrap_or_default()
}

/// The entries in `value`, as `parse` reads them, each with an id: its
/// own, or for one from before entries had them, the one its text makes.
pub fn from_value(value: &Value) -> Vec<Entry> {
    let Value::Array(items) = value else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = items.iter().filter_map(entry).collect();
    settle(&mut entries);
    entries
}

fn entry(item: &Value) -> Option<Entry> {
    let (id, text, at) = match item {
        Value::String(text) => ("", text.as_str(), None),
        Value::Object(map) => {
            let at = map
                .get("at")
                .and_then(Value::as_f64)
                .filter(|at| *at > 0.0)
                .map(|at| at as u64);
            let id = map.get("id").and_then(Value::as_str).unwrap_or_default();
            (id, map.get("t")?.as_str()?, at)
        }
        _ => return None,
    };
    let t = normalize(text);
    (!t.is_empty()).then_some(Entry {
        id: id.trim().to_lowercase(),
        t,
        at,
    })
}

/// The entries as the label holds them, and as `list --json` prints
/// them: compact JSON.
pub fn serialize(entries: &[Entry]) -> String {
    serde_json::to_string(entries).expect("entries serialize")
}

/// How long ago `at` was at `now`, in its largest whole unit: `now`,
/// `18m`, `4h`, `2d`.
pub fn age(at: u64, now: u64) -> String {
    let minutes = now.saturating_sub(at) / 60;
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

/// An entry on a line: its id, its text, and its age at `now`, where
/// known, as in `[a3f1] Decide retry limit (18m)`.
pub fn line(entry: &Entry, now: u64) -> String {
    let age = entry.at.map(|at| format!(" ({})", age(at, now)));
    format!("[{}] {}{}", entry.id, entry.t, age.unwrap_or_default())
}

/// The entries numbered from 1, a line each; nothing for none.
pub fn numbered(entries: &[Entry], now: u64) -> String {
    entries
        .iter()
        .enumerate()
        .map(|(i, e)| format!("{}. {}\n", i + 1, line(e, now)))
        .collect()
}

/// Adds each of `items`, normalized and stamped `now`, unless it is blank
/// or already there whatever its case. Whether any was added.
pub fn add(entries: &mut Vec<Entry>, items: &[String], now: u64) -> bool {
    let mut seen: HashSet<_> = entries.iter().map(|e| fold(&e.t)).collect();
    let mut taken: HashSet<_> = entries.iter().map(|e| e.id.clone()).collect();
    let before = entries.len();
    for item in items {
        let t = normalize(item);
        if !t.is_empty() && seen.insert(fold(&t)) {
            let id = id_for(&t, &taken);
            taken.insert(id.clone());
            entries.push(Entry {
                id,
                t,
                at: Some(now),
            });
        }
    }
    entries.len() > before
}

/// Which of `entries` the words `token` name: the one with that id, else
/// the ones with that text, else every one it is found in, whatever its
/// case. More than one is for the caller to refuse.
pub fn find<'a>(entries: impl IntoIterator<Item = &'a Entry>, token: &str) -> Vec<usize> {
    let entries: Vec<&Entry> = entries.into_iter().collect();
    let needle = fold(token.trim());
    let tests: [&dyn Fn(&Entry) -> bool; 3] = [
        &|entry| entry.id == needle,
        &|entry| fold(&entry.t) == needle,
        &|entry| fold(&entry.t).contains(&needle),
    ];
    for test in tests {
        let found: Vec<usize> = (0..entries.len()).filter(|i| test(entries[*i])).collect();
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

/// What closing came to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// The entries left.
    pub left: Vec<Entry>,
    /// The tokens that matched no entry.
    pub missed: Vec<String>,
    /// The tokens that matched several, with those: none of them closed.
    pub ambiguous: Vec<(String, Vec<Entry>)>,
}

/// Closes what `tokens` name. A token of digits is a 1-based number, as
/// `numbered` shows them; any other is an entry's id, else its text, else
/// text found in it, whatever its case. Text found in several closes none
/// of them, as it would close what wasn't meant. Every number counts from
/// the entries as they were, so a token misses only what was not there to
/// begin with. A blank token asks for nothing.
pub fn done(entries: &[Entry], tokens: &[String]) -> Done {
    let mut closed = vec![false; entries.len()];
    let (mut missed, mut ambiguous) = (Vec::new(), Vec::new());
    for token in tokens {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let found: Vec<usize> = if token.bytes().all(|b| b.is_ascii_digit()) {
            let index = token.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
            index.filter(|i| *i < entries.len()).into_iter().collect()
        } else {
            find(entries, token)
        };
        match found[..] {
            [] => missed.push(token.to_string()),
            [one] => closed[one] = true,
            _ => {
                let matched = found.iter().map(|i| entries[*i].clone()).collect();
                ambiguous.push((token.to_string(), matched));
            }
        }
    }
    let left = entries
        .iter()
        .zip(closed)
        .filter(|(_, closed)| !closed)
        .map(|(entry, _)| entry.clone())
        .collect();
    Done {
        left,
        missed,
        ambiguous,
    }
}

/// What to say of `token`, which matched each of `matched`, a line for
/// each, and closed none.
pub fn ambiguity(token: &str, matched: &[String]) -> String {
    let mut text = format!(
        "{token:?} matches {} open loops, so none was closed; say which by its id:\n",
        matched.len()
    );
    for line in matched {
        text += &format!("  {line}\n");
    }
    text
}

/// `ours` with what happened to a copy of it applied: `base` is the copy
/// as it was made, `theirs` the copy as it is now. What left the copy
/// leaves `ours`, and what joined it joins `ours`, unless already there.
/// Texts are compared whatever their case.
pub fn merge(ours: &[Entry], base: &[Entry], theirs: &[Entry]) -> Vec<Entry> {
    let texts = |entries: &[Entry]| entries.iter().map(|e| fold(&e.t)).collect::<HashSet<_>>();
    let (base, left) = (texts(base), texts(theirs));
    let mut merged: Vec<Entry> = ours
        .iter()
        .filter(|e| !base.contains(&fold(&e.t)) || left.contains(&fold(&e.t)))
        .cloned()
        .collect();
    let mut seen = texts(&merged);
    for entry in theirs {
        if !base.contains(&fold(&entry.t)) && seen.insert(fold(&entry.t)) {
            merged.push(entry.clone());
        }
    }
    settle(&mut merged);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.t.as_str()).collect()
    }

    fn ids(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.id.as_str()).collect()
    }

    fn tokens(tokens: &[&str]) -> Vec<String> {
        tokens.iter().map(|token| token.to_string()).collect()
    }

    #[test]
    fn normalize_drops_what_would_steer_a_terminal() {
        assert_eq!(
            normalize("  Line one\n\tline\u{85}two  "),
            "Line one line two"
        );
        // An escape sequence, a bell, a C1 control and a delete.
        assert_eq!(
            normalize("\x1b[2J\x1b]0;title\x07Pick\u{9b}31m A\x7f or B"),
            "[2J]0;titlePick31m A or B"
        );
        assert_eq!(normalize("\x1b\x07"), "");
        assert_eq!(
            normalize("Raphaëlstraat · 日本 🙂"),
            "Raphaëlstraat · 日本 🙂"
        );
        assert_eq!(printable("codex\x1b[31m\n"), "codex[31m");
        let read = from_value(&serde_json::json!(["\x1b[31mRed", { "t": "\x07" }]));
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].t, "[31mRed");
    }

    #[test]
    fn merge_applies_what_left_and_joined_the_copy() {
        let ours = parse(r#"["Alpha", "Beta", "Mine"]"#);
        let base = parse(r#"["Alpha", "Beta"]"#);
        // Beta dismissed, Handed added.
        let theirs = parse(r#"["alpha", "Handed", "MINE"]"#);
        assert_eq!(
            texts(&merge(&ours, &base, &theirs)),
            ["Alpha", "Mine", "Handed"]
        );
        // An untouched copy changes nothing; no copy before adopts it all.
        assert_eq!(merge(&ours, &base, &base), ours);
        assert_eq!(merge(&[], &[], &theirs), theirs);
        // A copy from elsewhere is joined, without duplicates.
        assert_eq!(
            texts(&merge(&ours, &[], &parse(r#"["beta", "New"]"#))),
            ["Alpha", "Beta", "Mine", "New"]
        );
    }

    #[test]
    fn merge_keeps_every_id_its_own() {
        let ours = parse(r#"[{"id":"a3f1","t":"Alpha"}]"#);
        let theirs = parse(r#"[{"id":"a3f1","t":"Handed"}]"#);
        let merged = merge(&ours, &[], &theirs);
        assert_eq!(texts(&merged), ["Alpha", "Handed"]);
        assert_eq!(merged[0].id, "a3f1");
        assert_ne!(merged[1].id, "a3f1");
        assert!(is_id(&merged[1].id));
    }

    #[test]
    fn parse_reads_strings_and_objects_and_skips_the_rest() {
        let entries =
            parse(r#"[" First ", "", {"t":"Second","at":1700}, {"t":"Third","at":-1}, 42, null]"#);
        assert_eq!(texts(&entries), ["First", "Second", "Third"]);
        assert_eq!(
            entries.iter().map(|e| e.at).collect::<Vec<_>>(),
            [None, Some(1700), None]
        );
        assert!(parse("").is_empty());
        assert!(parse("{not-valid-json").is_empty());
        assert!(parse(r#"{"not":"an-array"}"#).is_empty());
    }

    #[test]
    fn an_entry_without_an_id_gets_the_one_its_text_makes() {
        let entries = parse(r#"["Pick a name", {"t":"Ship it","at":5}]"#);
        for entry in &entries {
            assert!(is_id(&entry.id), "{entry:?}");
        }
        assert_ne!(entries[0].id, entries[1].id);
        // The same wherever it is read, in whatever company and case.
        assert_eq!(parse(r#"["Other", "pick  A name"]"#)[1].id, entries[0].id);
        assert_eq!(parse(&serialize(&entries)), entries);
    }

    #[test]
    fn an_id_is_kept_unless_it_is_none_or_another_s() {
        let entries = parse(
            r#"[{"id":"A3F1","t":"One"}, {"id":"a3f1","t":"Two"}, {"id":"1234","t":"Three"}, {"id":"nope","t":"Four"}]"#,
        );
        assert_eq!(entries[0].id, "a3f1");
        let made = parse(r#"["Two", "Three", "Four"]"#);
        assert_eq!(ids(&entries[1..]), ids(&made));
        let unique: HashSet<_> = ids(&entries).into_iter().collect();
        assert_eq!(unique.len(), 4);
    }

    #[test]
    fn ids_never_read_as_a_number_and_step_past_one_taken() {
        assert!(is_id("a3f1") && is_id("000a"));
        for id in ["1234", "A3F1", "a3f", "a3f12", "g3f1", ""] {
            assert!(!is_id(id), "{id}");
        }
        let first = id_for("Alpha", &HashSet::new());
        let next = id_for("Alpha", &HashSet::from([first.clone()]));
        assert!(is_id(&first) && is_id(&next));
        assert_ne!(first, next);
        // Every text gets one, the hash all digits included.
        for n in 0..2000 {
            assert!(is_id(&id_for(&format!("loop {n}"), &HashSet::new())));
        }
    }

    #[test]
    fn serialize_is_compact_and_omits_unknown_times() {
        let entries =
            parse(r#"[{"id":"00aa","t":"Old"}, {"id":"00bb","t":"Ünïcode \"q\"","at":5}]"#);
        assert_eq!(
            serialize(&entries),
            r#"[{"id":"00aa","t":"Old"},{"id":"00bb","t":"Ünïcode \"q\"","at":5}]"#
        );
        assert_eq!(serialize(&[]), "[]");
    }

    #[test]
    fn add_normalizes_and_skips_blanks_and_duplicates_whatever_their_case() {
        let mut entries = Vec::new();
        let items = [
            "Ask  Hans".into(),
            "  ".into(),
            "ask hans".into(),
            "Line\n two".into(),
        ];
        assert!(add(&mut entries, &items, 9));
        assert_eq!(texts(&entries), ["Ask Hans", "Line two"]);
        assert_eq!(entries[0].at, Some(9));
        assert!(!add(&mut entries, &["ASK HANS".into()], 10));
    }

    #[test]
    fn add_gives_each_an_id_of_its_own_that_a_reread_keeps() {
        let mut entries = parse(r#"["Old one"]"#);
        add(&mut entries, &tokens(&["New one", "Another"]), 9);
        let unique: HashSet<_> = ids(&entries).into_iter().collect();
        assert_eq!(unique.len(), 3);
        assert!(entries.iter().all(|e| is_id(&e.id)));
        // Read back with the ids dropped, as Herdr's mod leaves them.
        assert_eq!(
            ids(&parse(r#"["Old one", "New one", "Another"]"#)),
            ids(&entries)
        );
    }

    #[test]
    fn done_closes_by_number_from_the_original_list_by_id_and_by_text() {
        let entries = parse(r#"["Alpha", "Beta", "Gamma", "Delta"]"#);
        let done_ = done(&entries, &tokens(&["1", "2"]));
        assert_eq!(texts(&done_.left), ["Gamma", "Delta"]);
        assert!(done_.missed.is_empty() && done_.ambiguous.is_empty());
        let id = entries[2].id.to_uppercase();
        let done_ = done(&entries, &tokens(&[&id, "ELT"]));
        assert_eq!(texts(&done_.left), ["Alpha", "Beta"]);
        assert!(done_.missed.is_empty() && done_.ambiguous.is_empty());
    }

    #[test]
    fn done_closes_none_of_several_that_text_is_found_in() {
        let entries = parse(r#"["Alpha", "Beta", "alphabet soup", "Alphabet"]"#);
        let done_ = done(&entries, &tokens(&["alph", "alphabet"]));
        // "alphabet" is one's whole text, so it means that one.
        assert_eq!(texts(&done_.left), ["Alpha", "Beta", "alphabet soup"]);
        assert!(done_.missed.is_empty());
        assert_eq!(done_.ambiguous.len(), 1);
        let (token, matched) = &done_.ambiguous[0];
        assert_eq!(token, "alph");
        assert_eq!(texts(matched), ["Alpha", "alphabet soup", "Alphabet"]);
        assert_eq!(
            ambiguity(token, &[line(&matched[0], 0), line(&matched[1], 0)]),
            format!(
                "\"alph\" matches 2 open loops, so none was closed; say which by its id:\n  [{}] Alpha\n  [{}] alphabet soup\n",
                matched[0].id, matched[1].id
            )
        );
    }

    #[test]
    fn an_id_wins_over_text_it_is_found_in() {
        let entries = parse(r#"[{"id":"face","t":"One"}, {"id":"00aa","t":"Save face"}]"#);
        assert_eq!(
            texts(&done(&entries, &tokens(&["face"])).left),
            ["Save face"]
        );
    }

    #[test]
    fn done_names_what_closed_nothing() {
        let entries = parse(r#"["Alpha", "Beta"]"#);
        // A number out of range and text found nowhere; a blank is no ask.
        let done_ = done(&entries, &tokens(&["0", " 9 ", " ", "Delta"]));
        assert_eq!(done_.left, entries);
        assert_eq!(done_.missed, ["0", "9", "Delta"]);
        // One that an earlier token closed is found all the same.
        let done_ = done(&entries, &tokens(&["1", "alpha", "gone"]));
        assert_eq!(texts(&done_.left), ["Beta"]);
        assert_eq!(done_.missed, ["gone"]);
    }

    #[test]
    fn numbered_counts_from_one_with_ids_and_ages() {
        let entries = parse(r#"[{"id":"00aa","t":"a"}, {"id":"00bb","t":"b","at":1000}]"#);
        assert_eq!(
            numbered(&entries, 1000 + 18 * 60),
            "1. [00aa] a\n2. [00bb] b (18m)\n"
        );
        assert_eq!(numbered(&[], 0), "");
    }

    #[test]
    fn an_age_is_in_its_largest_whole_unit() {
        for (seconds, said) in [
            (0, "now"),
            (59, "now"),
            (60, "1m"),
            (3599, "59m"),
            (3600, "1h"),
            (86399, "23h"),
            (86400, "1d"),
            (30 * 86400, "30d"),
        ] {
            assert_eq!(age(1000, 1000 + seconds), said);
        }
        // A clock set back since is no age at all.
        assert_eq!(age(1000, 5), "now");
    }
}
