//! `dogear upgrade`: the latest release, when it is newer than this
//! binary, installed over it by the installer built in, `docs/install.sh`,
//! and the new binary's `dogear setup --refresh` then run to update the
//! Herdr mod, the Antigravity plugin, the Pi extension and the Rex action
//! where they're installed. A binary Homebrew installed is left to
//! Homebrew. Only a person upgrades: `dogear mcp` never downloads or
//! replaces the binary.
//! At most once a day it starts `dogear upgrade --check` in the
//! background, which looks up the latest release and leaves a newer one's
//! tag in `update-available` in the state directory, for `dogear doctor`
//! and a bare `dogear` to mention. The network is reached only through
//! `curl`, as the installer does.

use crate::ledger::now;
use crate::setup::say;
use crate::store;
use serde_json::Value;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs, thread};

/// The installer, which downloads a release, checks it against the
/// release's checksums and puts it beside the binary before renaming it
/// over it, so a process running the old one keeps its file.
const INSTALL_SH: &str = include_str!("../docs/install.sh");

/// Where GitHub names the latest release, which the installer asks too.
const LATEST: &str = "https://api.github.com/repos/lineofflight/dogear/releases/latest";

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The file in the state directory saying when `dogear mcp` last started
/// a check, in seconds since the epoch.
pub const CHECKED: &str = "upgrade-checked";

/// The file in the state directory naming a release newer than this
/// binary, its tag, there only while one is known.
pub const AVAILABLE: &str = "update-available";

const DAY: u64 = 24 * 60 * 60;

/// Upgrades to the latest release, if newer, and says so in a line;
/// false if it failed.
pub fn run() -> bool {
    upgrade().unwrap_or_else(|e| {
        eprintln!("dogear: {e}");
        false
    })
}

fn upgrade() -> Result<bool, String> {
    let exe = exe().map_err(|e| format!("can't find this binary: {e}"))?;
    if homebrew(&exe) {
        say("Homebrew installed Dogear, so upgrade it with: brew upgrade dogear");
        return Ok(true);
    }
    let latest = latest()?;
    if !newer(&latest, VERSION) {
        note(None);
        say(&format!("dogear v{VERSION} is up to date"));
        return Ok(true);
    }
    let dir = exe.parent().ok_or("this binary is in no directory")?;
    install(dir, &latest)?;
    note(None);
    // The new binary has the new mod and plugin built in. It says what
    // failed itself.
    let refreshed = Command::new(dir.join("dogear"))
        .args(["setup", "--refresh"])
        .stdin(Stdio::null())
        .status();
    say(&format!(
        "Upgraded dogear v{VERSION} to v{}",
        latest.trim_start_matches('v')
    ));
    match refreshed {
        Ok(status) => Ok(status.success()),
        Err(e) => Err(format!("can't run the new dogear: {e}")),
    }
}

/// `dogear upgrade --check`: looks up the latest release and installs
/// nothing. A newer one's tag is kept in `AVAILABLE`, which goes when
/// there is none. Says which in a line; false if the lookup failed, what
/// was known before left as it was.
pub fn check() -> bool {
    if by_homebrew() {
        say("Homebrew installed Dogear, so upgrade it with: brew upgrade dogear");
        return true;
    }
    match latest() {
        Ok(latest) if newer(&latest, VERSION) => {
            note(Some(&latest));
            let latest = latest.trim_start_matches('v');
            say(&format!(
                "dogear v{latest} is available (this is v{VERSION}): dogear upgrade"
            ));
            true
        }
        Ok(_) => {
            note(None);
            say(&format!("dogear v{VERSION} is up to date"));
            true
        }
        Err(e) => {
            eprintln!("dogear: {e}");
            false
        }
    }
}

/// Keeps `tag` as the release to upgrade to, or that there is none.
/// Failing changes nothing a person asked for, so it is silent.
fn note(tag: Option<&str>) {
    let Some(file) = store::state_dir().map(|dir| dir.join(AVAILABLE)) else {
        return;
    };
    let _ = match tag {
        Some(tag) => file
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&file, format!("{tag}\n"))),
        None => fs::remove_file(&file),
    };
}

/// The release a check found that is newer than this binary, its tag.
/// One this binary has caught up with since is none.
pub fn available() -> Option<String> {
    let file = store::state_dir()?.join(AVAILABLE);
    let tag = fs::read_to_string(file).ok()?.trim().to_string();
    newer(&tag, VERSION).then_some(tag)
}

/// When `dogear mcp` last started a check, in Unix seconds.
pub fn checked() -> Option<u64> {
    let file = store::state_dir()?.join(CHECKED);
    fs::read_to_string(file).ok()?.trim().parse().ok()
}

/// Whether Homebrew installed this binary.
pub fn by_homebrew() -> bool {
    exe().is_ok_and(|exe| homebrew(&exe))
}

/// Whether `dogear mcp` is told not to check for releases.
pub fn off() -> bool {
    env::var_os("DOGEAR_NO_UPDATE").is_some_and(|off| !off.is_empty())
}

/// This binary, its links resolved: where Homebrew keeps it, and where
/// the new one goes.
pub fn exe() -> std::io::Result<PathBuf> {
    env::current_exe()?.canonicalize()
}

/// Whether Homebrew installed `exe`, which it keeps in its Cellar.
fn homebrew(exe: &Path) -> bool {
    exe.components().any(|part| part.as_os_str() == "Cellar")
}

/// The latest release's tag, like `v0.2.0`.
fn latest() -> Result<String, String> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "60", LATEST])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't run curl: {e}"))?;
    let release: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    match release["tag_name"].as_str() {
        Some(tag) if out.status.success() && parse(tag).is_some() => Ok(tag.to_string()),
        _ => {
            let said = String::from_utf8_lossy(&out.stderr)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let failed = "could not find the latest release";
            Err(if said.is_empty() {
                failed.into()
            } else {
                format!("{failed}: {said}")
            })
        }
    }
}

/// A version's numbers, and whether it's a pre-release, which comes
/// before the release of the same numbers. Anything else, build metadata
/// included, isn't a version here.
fn parse(version: &str) -> Option<([u64; 3], bool)> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let identifiers = |pre: &str| {
        !pre.is_empty()
            && pre
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
    };
    if !pre.is_none_or(identifiers) {
        return None;
    }
    let mut parts = core.split('.').map(|part| {
        part.parse()
            .ok()
            .filter(|_| part.bytes().all(|b| b.is_ascii_digit()))
    });
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((numbers, pre.is_some()))
}

/// Whether `latest` is a later version than `current`: never merely a
/// different one, so a build from main isn't swapped for the release it
/// came after.
fn newer(latest: &str, current: &str) -> bool {
    match (parse(latest), parse(current)) {
        (Some((latest, latest_pre)), Some((current, current_pre))) => {
            latest > current || (latest == current && current_pre && !latest_pre)
        }
        _ => false,
    }
}

/// Installs the release `tag` into `dir` with the installer built in,
/// which says why if it fails.
fn install(dir: &Path, tag: &str) -> Result<(), String> {
    let failed = || format!("could not install {tag}");
    let mut sh = Command::new("sh")
        .env("DOGEAR_VERSION", tag)
        .env("DOGEAR_INSTALL_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("can't run sh: {e}"))?;
    if let Some(mut script) = sh.stdin.take() {
        // Should sh go early, its status says so.
        let _ = script.write_all(INSTALL_SH.as_bytes());
    }
    let status = sh.wait().map_err(|e| format!("{}: {e}", failed()))?;
    if status.success() {
        Ok(())
    } else {
        Err(failed())
    }
}

/// For `dogear mcp`: `dogear upgrade --check`, at most once a day,
/// started on its own and left to finish after the server, without a word
/// on the server's stdout, where the agent reads it. It installs nothing:
/// the binary changes only when a person runs `dogear upgrade`. One that
/// fails is tried again the next day. Not when `DOGEAR_NO_UPDATE` is set,
/// nor for Homebrew's binary.
pub fn check_daily() {
    if off() {
        return;
    }
    let Ok(exe) = exe() else { return };
    if homebrew(&exe) {
        return;
    }
    let Some(file) = store::state_dir().map(|dir| dir.join(CHECKED)) else {
        return;
    };
    let now = now();
    let last = fs::read_to_string(&file)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok());
    if last.is_some_and(|last| now.checked_sub(last).is_some_and(|age| age < DAY)) {
        return;
    }
    // Written first, so servers starting together start one check.
    let written = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&file, format!("{now}\n")));
    if written.is_err() {
        return;
    }
    let started = Command::new(&exe)
        .args(["upgrade", "--check"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    if let Ok(mut check) = started {
        // Reaped when it ends, should the server still be running.
        thread::spawn(move || check.wait());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_later_version_is_newer() {
        for (latest, current) in [
            ("v0.2.0", "0.1.0"),
            ("v0.1.1", "0.1.0"),
            ("v1.0.0", "0.9.9"),
            ("v0.10.0", "0.9.0"),
            ("0.2.0", "0.1.0"),
            ("v0.2.0", "0.2.0-beta.1"),
            ("v0.2.0-beta.1", "0.1.0"),
        ] {
            assert!(newer(latest, current), "{latest} over {current}");
        }
        for (latest, current) in [
            ("v0.1.0", "0.1.0"),
            ("v0.1.0", "0.2.0"),
            ("v0.9.0", "0.10.0"),
            ("v0.2.0-beta.1", "0.2.0"),
            ("v0.2", "0.1.0"),
            ("v0.2.0.1", "0.1.0"),
            ("v+1.0.0", "0.1.0"),
            ("v1.0.0+build", "0.1.0"),
            ("v1.0.0-", "0.1.0"),
            ("v1.0.0-a/b", "0.1.0"),
            ("latest", "0.1.0"),
            ("", "0.1.0"),
        ] {
            assert!(!newer(latest, current), "{latest} over {current}");
        }
    }

    #[test]
    fn homebrew_s_binary_is_in_its_cellar() {
        assert!(homebrew(Path::new(
            "/opt/homebrew/Cellar/dogear/0.1.0/bin/dogear"
        )));
        assert!(homebrew(Path::new(
            "/home/linuxbrew/.linuxbrew/Cellar/dogear/0.1.0/bin/dogear"
        )));
        assert!(!homebrew(Path::new("/Users/me/.local/bin/dogear")));
        assert!(!homebrew(Path::new("/Users/me/Cellars/dogear")));
    }
}
