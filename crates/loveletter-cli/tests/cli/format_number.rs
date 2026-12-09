//! The format that this build writes, for the tests that say "a font is
//! written in the newest format". Each of them held the number as a figure,
//! so eleven tests failed when the format rose to 31. They ask the build.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use assert_cmd::Command;

/// The format that `loveletter version` reports.
pub fn newest() -> u64 {
    static NEWEST: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *NEWEST.get_or_init(|| {
        let out = Command::cargo_bin("loveletter")
            .expect("binary built by cargo test")
            .arg("version")
            .output()
            .expect("`loveletter version` runs");
        let v: serde_json::Value =
            serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
        v["result"]["format"]
            .as_u64()
            .expect("`version` names the format")
    })
}
