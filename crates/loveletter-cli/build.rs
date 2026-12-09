//! Stamps the sources of the commands into `LOVELETTER_CLI_SOURCES`:
//! every file of `src/` but `main.rs`. Some commands make fonts with code of
//! their own (`font new`, `font add-style`, `glyph compose`, `font compose`
//! and others), so a font that this code made names the stamp through
//! `version`. `main.rs` holds the arguments and their help, and a change to
//! a help text does not change a font. A version number raised by hand
//! would be forgotten; this one moves by itself.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// The file that the stamp leaves out: the arguments and their help.
const LEFT_OUT: &str = "main.rs";

fn files(dir: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, into);
        } else {
            into.push(path);
        }
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let src = manifest.join("src");
    println!("cargo:rerun-if-changed={}", src.display());
    let mut paths = Vec::new();
    files(&src, &mut paths);
    paths.retain(|path| path != &src.join(LEFT_OUT));
    paths.sort();
    let mut hash = Sha256::new();
    for path in &paths {
        if let Ok(bytes) = std::fs::read(path) {
            hash.update(
                path.strip_prefix(&manifest)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .as_bytes(),
            );
            hash.update(&bytes);
        }
    }
    let digest = hash.finalize();
    let stamp: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    println!("cargo:rustc-env=LOVELETTER_CLI_SOURCES={stamp}");
}
