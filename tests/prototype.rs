//! The prototype's test script, run against this binary: a copy of it
//! beside a `dogear` that links to the binary, where the script looks
//! for the prototype. The prototype kept its ledger on a Herdr
//! terminal's label, through `hc`; the binary keeps the workspace's file
//! there as anywhere, so the script lost its mock `hc`, the cases that
//! read the label and `--terminal`, and reads lists without their ids
//! and ages and `list --json` by its texts.
//! Run with its own home and as no agent session, so no ledger of the
//! user's is read or written.

use std::process::Command;

#[test]
fn the_prototype_s_test_script_passes() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("test_dogear.sh");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/prototype/test_dogear.sh"),
        &script,
    )
    .unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_dogear"), dir.path().join("dogear")).unwrap();
    let mut command = Command::new("bash");
    command
        .arg(&script)
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env_remove("XDG_STATE_HOME")
        .env_remove("HC_TERMINAL_ID");
    for var in dogear::store::SESSION_VARS {
        command.env_remove(var);
    }
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "PASS: all dogear CLI tests passed\n"
    );
}
