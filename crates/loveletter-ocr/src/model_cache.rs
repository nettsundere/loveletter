//! Apple Vision's cache of its compiled text model, read to learn whether
//! Vision is compiling the model for this reader.
//!
//! Vision keeps the compiled model per program, in
//! `~/Library/Caches/<program>/com.apple.e5rt.e5bundlecache/<macOS build>/`.
//! The program is the executable's name, or the app's bundle identifier for
//! a reader inside an app. The model has three parts, each in a folder of
//! its own. Vision compiles a part again when the program's code-signing
//! identifier is one that it has not seen, so every build of the reader
//! carries the same one (see `identity`). A compile of one part goes
//! through three steps:
//!
//! - Vision makes `<part>.tmp.<pid>_<n>.bundle`, named with the process id
//!   of the reader that asked, and the reader writes the part's input into
//!   it. The folder changes every second or two.
//! - Apple's model compiler, another process, compiles the input. Nothing in
//!   the folder changes then.
//! - Vision renames the folder to `<part>.bundle`, and the part is ready.
//!
//! On 2026-11-08, at a load of 100 on ten cores, the three parts took 4, 41
//! and 38 s, and their compile steps 1.4, 25 and 26 s.
//!
//! So a temporary folder named with this reader's process id means that the
//! compile for this reader is under way, from its first step to its last.
//! The folder's changes are the signs of progress that the compile gives. A
//! temporary folder named with another process id belongs to another
//! reader: one that was ended during its compile leaves its folder behind.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// This reader's compile as the cache shows it: each temporary folder that
/// Vision made for this process, with the time of its last change. Two equal
/// values mean that nothing moved in between.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct OwnCompile {
    parts: Vec<(PathBuf, SystemTime)>,
}

impl OwnCompile {
    /// Whether Vision is compiling a part of its model for this reader.
    pub(crate) fn under_way(&self) -> bool {
        !self.parts.is_empty()
    }
}

/// What a new look at the cache shows of this reader's compile, against
/// the look `before` it (`None` when that look found no answer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Vision took a step in preparing its model for this reader: it began
    /// a part, or a part's folder changed.
    Preparing,
    /// The preparation ended: no part is being compiled any more.
    Ended,
}

/// The step that the cache shows between two looks at it, `before` and
/// `now`, or `None` when nothing moved in a compile for this reader.
pub(crate) fn step(before: Option<&OwnCompile>, now: &OwnCompile) -> Option<Step> {
    let was = before.is_some_and(OwnCompile::under_way);
    if before == Some(now) || !(now.under_way() || was) {
        return None;
    }
    Some(if now.under_way() {
        Step::Preparing
    } else {
        Step::Ended
    })
}

/// This reader's compile as the cache shows it now, or `None` when the
/// cache could not be read: the check then does not know. Off the Mac there
/// is no such cache, and the answer is always `None`.
pub(crate) fn own_compile() -> Option<OwnCompile> {
    #[cfg(target_os = "macos")]
    return own_compile_in(&caches()?, std::process::id());
    #[cfg(not(target_os = "macos"))]
    None
}

/// The folders where Vision may keep this reader's model: one for the
/// executable's name and, inside an app, one for the app's bundle
/// identifier.
#[cfg(target_os = "macos")]
fn caches() -> Option<Vec<PathBuf>> {
    let home = std::env::var_os("HOME")?;
    let caches = Path::new(&home).join("Library/Caches");
    let mut programs: Vec<String> = Vec::new();
    if let Some(name) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.file_name().map(|n| n.to_string_lossy().into_owned()))
    {
        programs.push(name);
    }
    if let Some(id) = objc2_foundation::NSBundle::mainBundle().bundleIdentifier() {
        programs.push(id.to_string());
    }
    Some(
        programs
            .into_iter()
            .map(|p| caches.join(p).join("com.apple.e5rt.e5bundlecache"))
            .collect(),
    )
}

/// The temporary folders under `caches` that name the process `pid`.
/// `None` when a folder that exists could not be listed. A cache that does
/// not exist yet holds no compile.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn own_compile_in(caches: &[PathBuf], pid: u32) -> Option<OwnCompile> {
    let mark = format!(".tmp.{pid}_");
    let mut parts = Vec::new();
    for cache in caches {
        // <cache>/<macOS build>/<part>/<bundle>.tmp.<pid>_<n>.bundle
        let Some(builds) = entries(cache)? else {
            continue;
        };
        for build in builds {
            for part in entries(&build)?.unwrap_or_default() {
                for bundle in entries(&part)?.unwrap_or_default() {
                    let named = bundle
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.contains(&mark) && n.ends_with(".bundle"));
                    if !named {
                        continue;
                    }
                    // A folder that Vision renamed since it was listed has
                    // finished, and counts as gone.
                    match std::fs::metadata(&bundle).and_then(|m| m.modified()) {
                        Ok(changed) => parts.push((bundle, changed)),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(_) => return None,
                    }
                }
            }
        }
    }
    parts.sort();
    Some(OwnCompile { parts })
}

/// The folders in `dir`: `Some(None)` when it does not exist (or was just
/// renamed), `None` when it could not be listed.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn entries(dir: &Path) -> Option<Option<Vec<PathBuf>>> {
    let list = match std::fs::read_dir(dir) {
        Ok(list) => list,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotADirectory => return Some(Some(Vec::new())),
        Err(_) => return None,
    };
    let mut out = Vec::new();
    for entry in list {
        let entry = entry.ok()?;
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            out.push(entry.path());
        }
    }
    Some(Some(out))
}

// Why not the CLI or the UI: Vision compiles its model only for a reader whose code signature it
// has not seen, the compile takes a minute or more, and a test that ended it would make the next
// reader start over. So these tests lay out the cache's folders as a compile leaves them, and read
// them as the watchdog does.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Set the time of a file or a folder. Windows sets a time only through
    /// a handle opened to write, and opens a folder only with
    /// FILE_FLAG_BACKUP_SEMANTICS; a handle opened to read was refused
    /// ("Access is denied", 2026-11-17).
    fn set_time(path: &std::path::Path, at: std::time::SystemTime) -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.write(true).custom_flags(0x0200_0000);
        }
        #[cfg(not(windows))]
        options.read(true);
        options.open(path)?.set_modified(at)
    }

    /// `<cache>/<macOS build>/<part>/<name>`, made as a folder.
    fn folder(cache: &Path, part: &str, name: &str) -> PathBuf {
        let dir = cache.join("26B123").join(part).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_temporary_part_named_with_this_process_is_its_compile() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("com.apple.e5rt.e5bundlecache");
        folder(&cache, "C7DA", "802F.bundle");
        // Left by a reader that ended during its compile.
        folder(&cache, "97F2", "B68F.tmp.27661_4373549376.bundle");
        let caches = [cache.clone()];
        assert!(!own_compile_in(&caches, 90668).unwrap().under_way());

        let part = folder(&cache, "A571", "339D.tmp.90668_517900308288.bundle");
        let seen = own_compile_in(&caches, 90668).unwrap();
        assert!(seen.under_way());
        // The same pid as a prefix of another does not count.
        assert!(!own_compile_in(&caches, 9066).unwrap().under_way());

        // Vision renames the folder when the part is compiled.
        std::fs::rename(&part, part.with_file_name("339D.bundle")).unwrap();
        assert!(!own_compile_in(&caches, 90668).unwrap().under_way());
    }

    #[test]
    fn a_change_inside_the_part_moves_the_stamp() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let part = folder(&cache, "C7DA", "802F.tmp.7_1.bundle");
        let caches = [cache];
        let before = own_compile_in(&caches, 7).unwrap();
        assert_eq!(own_compile_in(&caches, 7).unwrap(), before);
        let earlier = SystemTime::now() - std::time::Duration::from_secs(60);
        set_time(&part, earlier).unwrap();
        assert_ne!(own_compile_in(&caches, 7).unwrap(), before);
    }

    #[test]
    fn each_move_of_a_compile_is_a_step_and_its_end_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let caches = [cache.clone()];
        let look = || own_compile_in(&caches, 7).unwrap();
        let idle = look();
        // Nothing compiles, before or now: no step, whatever the look before.
        assert_eq!(step(None, &idle), None);
        assert_eq!(step(Some(&idle), &idle), None);

        let part = folder(&cache, "C7DA", "802F.tmp.7_1.bundle");
        let begun = look();
        assert_eq!(step(Some(&idle), &begun), Some(Step::Preparing));
        assert_eq!(step(None, &begun), Some(Step::Preparing));
        assert_eq!(step(Some(&begun), &begun), None);

        let earlier = SystemTime::now() - std::time::Duration::from_secs(60);
        set_time(&part, earlier).unwrap();
        let moved = look();
        assert_eq!(step(Some(&begun), &moved), Some(Step::Preparing));

        std::fs::rename(&part, part.with_file_name("802F.bundle")).unwrap();
        let done = look();
        assert_eq!(step(Some(&moved), &done), Some(Step::Ended));
    }

    #[test]
    fn a_cache_that_does_not_exist_holds_no_compile() {
        let dir = tempfile::tempdir().unwrap();
        let caches = [dir.path().join("never-made")];
        assert_eq!(own_compile_in(&caches, 1), Some(OwnCompile::default()));
    }
}
