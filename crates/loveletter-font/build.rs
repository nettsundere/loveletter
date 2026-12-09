//! Stamps the sources of this crate and the locked dependencies into
//! `LOVELETTER_FONT_SOURCES`. A stamp that a glyph keeps of what its outline
//! was drawn from (`OutlineDrawnFrom`) includes it, so an outline drawn by
//! other code is never taken for one that this build would draw. A version
//! number raised by hand would be forgotten; this one moves by itself.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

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
    let lock = manifest.join("../../Cargo.lock");
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", lock.display());
    let mut paths = Vec::new();
    files(&src, &mut paths);
    paths.push(lock);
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
    println!("cargo:rustc-env=LOVELETTER_FONT_SOURCES={stamp}");
}
