//! The reference sheet binary renders a word in the system fonts that
//! `cargo xtask compare` sets beside the font.
// Why not the CLI or the UI: the reference sheet is a developer tool with no window and no CLI
// command, so neither the blackbox UI scenarios nor the CLI tests can reach it.
#![cfg(target_os = "macos")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::process::Command;

#[test]
fn the_reference_sheet_is_a_png_one_band_per_font() {
    let out = std::env::temp_dir().join(format!("loveletter-reference-{}.png", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_reference"))
        .args(["Hamburg", out.to_str().unwrap()])
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&out).unwrap();
    let _ = std::fs::remove_file(&out);
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "a PNG file");
    // The IHDR chunk carries width then height, big-endian: four fonts at
    // 170 points each, on a 1400-point page (any backing scale multiplies both).
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    assert_eq!(width * 680, height * 1400, "{width}x{height}");
}

#[test]
fn the_reference_sheet_says_how_to_call_it() {
    let out = Command::new(env!("CARGO_BIN_EXE_reference"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage: reference <text> <out.png>"));
}
