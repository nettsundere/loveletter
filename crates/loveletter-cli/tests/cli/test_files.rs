//! Where the CLI's tests live. `cli.rs` held most of them, and every change
//! that added a test added it at the end of that file. So any two changes
//! made side by side conflicted when the second was rebased, and git's own
//! merge of the two endings once dropped a closing brace (2026-11-22, three
//! rebases out of twelve). A test now goes into the module of its topic.

use std::path::Path;

/// The number of tests in `cli.rs` on 2026-11-22. It may only go down: move
/// a test into the module of its topic and lower it.
const TESTS_IN_CLI_RS: usize = 221;

#[test]
fn cli_rs_takes_no_new_tests() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cli/cli.rs");
    let text = std::fs::read_to_string(&path).unwrap();
    let tests = text.lines().filter(|l| l.trim() == "#[test]").count();
    assert!(
        tests <= TESTS_IN_CLI_RS,
        "cli.rs holds {tests} tests, past its ceiling of {TESTS_IN_CLI_RS}. Put the new test \
         in the module of its topic (crates/loveletter-cli/tests/cli/<topic>.rs, listed in \
         main.rs), or start a module for it with helpers of its own. Changes made side by side \
         then add their tests in different files and do not conflict."
    );
}
