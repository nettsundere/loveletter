// Why not the CLI or the UI: the identifier is on the reader's own file, which the CLI and the
// apps never look at; they see only readings. A reading would also need Apple Vision and its
// model compile, while this takes a copy of the built reader and reads its file with `codesign`.
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)]

use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

/// The identifier of the program at `exe`, as `codesign` reports it.
fn identifier(exe: &Path) -> String {
    let out = Command::new("codesign")
        .args(["--display", "--verbose=1"])
        .arg(exe)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .find_map(|line| line.strip_prefix("Identifier="))
        .unwrap()
        .to_owned()
}

fn inode(exe: &Path) -> u64 {
    std::fs::metadata(exe).unwrap().ino()
}

/// `--can-read` needs no picture, no turn and no model, so the run is quick
/// and reads nothing through Apple Vision.
fn run(exe: &Path) -> std::process::Output {
    Command::new(exe)
        .args(["--can-read", "en-US"])
        .output()
        .unwrap()
}

#[test]
fn a_reader_gives_its_file_the_fixed_identifier_once() {
    let dir = tempfile::tempdir().unwrap();
    let reader = dir.path().join("loveletter-ocr");
    std::fs::copy(env!("CARGO_BIN_EXE_loveletter-ocr"), &reader).unwrap();
    // The built reader may carry the fixed identifier already, from an
    // earlier run of it. The copy gets the kind of name that cargo gives.
    let signed = Command::new("codesign")
        .args([
            "--force",
            "--sign",
            "-",
            "--identifier",
            "loveletter_ocr-0123456789abcdef",
        ])
        .arg(&reader)
        .output()
        .unwrap();
    assert!(
        signed.status.success(),
        "{}",
        String::from_utf8_lossy(&signed.stderr)
    );
    assert_eq!(identifier(&reader), "loveletter_ocr-0123456789abcdef");

    // The first run signs the file and answers from the signed file.
    let out = run(&reader);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let reply: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(reply["can_read"].is_array(), "{reply}");
    assert_eq!(identifier(&reader), "loveletter-ocr");
    let signed = inode(&reader);

    // The second run finds the identifier in place and leaves the file alone.
    let out = run(&reader);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(inode(&reader), signed);
    assert_eq!(identifier(&reader), "loveletter-ocr");
}
