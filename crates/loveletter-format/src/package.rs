//! Writing a UFO package in place. norad's `Font::save` empties the folder
//! and writes every file again. So a change to one glyph costs as much as a
//! change to all of them, and a save that fails halfway leaves no font
//! behind. This module writes each file only when its bytes are not already
//! on disk. It writes the new file beside the old one and then renames it
//! over the old one. An edit to one glyph therefore writes one `.glif` and
//! the plists that changed, and the folder holds a whole font at every
//! moment. The bytes match norad's output byte for byte (the format crate's
//! tests check this against `Font::save`). A package that holds something
//! this writer does not cover (a layer besides the glyphs, data or images,
//! guidelines) goes to norad's writer as before.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use loveletter_font::{Error, ErrorCode, Result};
use rayon::prelude::*;

const GLYPHS_DIR: &str = "glyphs";
/// The extension of a file while it is being written, beside the old file.
const WRITING: &str = "writing";
const NORAD_CREATOR: &str = "org.linebender.norad";

/// The feature code that a package is written with, which `ufo.features` does
/// not hold yet.
pub enum Features<'a> {
    /// The code in the package is current: its file is left as it is.
    AsTheFilesHoldIt,
    /// The code, once it is made. The writer asks for it when it writes the
    /// code's file, after everything else, so the code is made while the rest
    /// is written.
    Making(Box<dyn FnOnce() -> Result<String> + 'a>),
}

/// Write `ufo` to the package at `dir` (see the module), with `features`
/// for its feature code. Given `moved`, the writer makes only the files of
/// those glyphs and compares them with what is on disk. The other glyphs of
/// the layer count only for their names (their files on disk are current),
/// and they go into the index of the layer like every glyph.
pub fn write_package(
    ufo: &mut norad::Font,
    dir: &Path,
    moved: Option<&BTreeSet<String>>,
    features: Features<'_>,
) -> Result<()> {
    if !fits_in_place(ufo) {
        // norad's writer empties the folder: the code goes in whole.
        ufo.features = match features {
            Features::AsTheFilesHoldIt => match fs::read_to_string(dir.join("features.fea")) {
                Ok(code) => code,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(e) => return Err(e.into()),
            },
            Features::Making(making) => making()?,
        };
        return ufo.save(dir).map_err(|e| cannot_write(dir, e));
    }
    let ufo = &*ufo;
    let glyphs_dir = dir.join(GLYPHS_DIR);
    // A package without its glyph folder is being made: nothing can be
    // compared and nobody reads the folder yet. Its glyphs go straight into
    // a folder under a temporary name, which is renamed once at the end. A
    // file written beside its old one and renamed costs five operations,
    // which NTFS charges for: 737 files took 0.8 s on Windows, 14 times the
    // Mac's cost (item 343).
    let fresh = !glyphs_dir.exists();
    let writing_dir = dir.join(format!(".{GLYPHS_DIR}.{WRITING}"));
    let into = if fresh {
        remove(&writing_dir)?;
        &writing_dir
    } else {
        &glyphs_dir
    };
    fs::create_dir_all(into)?;
    let options = norad::WriteOptions::default();

    // norad names itself as the creator, whatever the package said.
    let meta = if ufo.meta.creator.as_deref() == Some(NORAD_CREATOR) {
        ufo.meta.clone()
    } else {
        norad::MetaInfo::default()
    };
    let plists = loveletter_font::timing::wanted().then(std::time::Instant::now);
    keep(
        &dir.join("metainfo.plist"),
        Some(plist_bytes(&meta, &options)?),
    )?;
    keep(
        &dir.join("fontinfo.plist"),
        (!ufo.font_info.is_empty())
            .then(|| plist_bytes(&ufo.font_info, &options))
            .transpose()?,
    )?;
    let mut lib = ufo.lib.clone();
    sort_keys(&mut lib);
    keep(
        &dir.join("lib.plist"),
        (!lib.is_empty())
            .then(|| plist_bytes(&lib, &options))
            .transpose()?,
    )?;
    keep(
        &dir.join("groups.plist"),
        (!ufo.groups.is_empty())
            .then(|| plist_bytes(&ufo.groups, &options))
            .transpose()?,
    )?;
    keep(
        &dir.join("kerning.plist"),
        (!ufo.kerning.is_empty())
            .then(|| plist_bytes(&kerning_value(&ufo.kerning), &options))
            .transpose()?,
    )?;
    let layer = ufo.default_layer();
    let layers: Vec<(&str, &Path)> = ufo
        .layers
        .iter()
        .map(|l| (l.name().as_ref(), l.path()))
        .collect();
    keep(
        &dir.join("layercontents.plist"),
        Some(plist_bytes(&layers, &options)?),
    )?;
    if let Some(started) = plists {
        eprintln!(
            "timing: write: the font's plists {:.1} ms",
            started.elapsed().as_secs_f64() * 1e3
        );
    }

    // The glyphs, each beside its name in the layer's index, and the glyphs
    // to write along with their files. A glyph that the package already holds
    // keeps the file that its index names. The layer was loaded without its
    // glyphs, so the file names that it would give them are made afresh. A
    // fresh name can differ from the one on disk: `x_` beside a new `X` would
    // move to `x_01.glif` while its file stays unwritten. The sweep below
    // would then delete the old file, and the glyph would be gone. Only a
    // glyph that is new to the package takes a new name, one that no file
    // there has.
    let on_disk: BTreeMap<String, PathBuf> = if moved.is_some() {
        read_contents(&glyphs_dir.join("contents.plist"))?
    } else {
        BTreeMap::new()
    };
    let mut taken: std::collections::HashSet<String> = on_disk
        .values()
        .map(|f| f.to_string_lossy().to_lowercase())
        .collect();
    let mut named: Vec<(&norad::Glyph, PathBuf)> = Vec::new();
    for glyph in layer.iter() {
        let file = match on_disk.get(glyph.name().as_str()) {
            Some(file) => file.clone(),
            None if moved.is_some() => {
                let file = glif_file_name(glyph.name().as_str(), &taken);
                taken.insert(file.to_string_lossy().to_lowercase());
                file
            }
            None => layer
                .get_path(glyph.name())
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::Internal,
                        format!("glyph `{}` has no file name in its layer", glyph.name()),
                    )
                })?
                .to_path_buf(),
        };
        named.push((glyph, file));
    }
    let mut contents: BTreeMap<&str, &Path> = BTreeMap::new();
    let mut to_write: Vec<(&norad::Glyph, PathBuf)> = Vec::new();
    for (glyph, file) in &named {
        contents.insert(glyph.name().as_ref(), file.as_path());
        if moved.is_none_or(|moved| moved.contains(glyph.name().as_str())) {
            to_write.push((glyph, into.join(file)));
        }
    }
    // Write the glyphs first and their index after, so that the index never
    // names a file that is not there yet.
    let written = std::sync::atomic::AtomicUsize::new(0);
    loveletter_font::timing::timed_sized(
        "write: encode the glyphs and compare each with its file",
        || {
            to_write
                .par_iter()
                .try_for_each(|(glyph, path)| -> Result<()> {
                    let bytes = glyph.encode_xml().map_err(|e| cannot_write(path, e))?;
                    if fresh {
                        fs::write(path, &bytes)?;
                        written.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    } else if write_if_different(path, &bytes)? {
                        written.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    Ok(())
                })
        },
        |_| {
            format!(
                "{} of {} glyphs, {} written",
                to_write.len(),
                contents.len(),
                written.load(std::sync::atomic::Ordering::Relaxed)
            )
        },
    )?;
    loveletter_font::timing::timed("write: contents.plist", || {
        keep(
            &into.join("contents.plist"),
            Some(plist_bytes(&contents, &options)?),
        )
    })?;
    if fresh {
        loveletter_font::timing::timed("write: put the glyph folder in place", || {
            fs::rename(&writing_dir, &glyphs_dir)
        })?;
    }
    // Write the feature code last, because it is made while the rest is
    // written. Use line feeds only, as norad normalises them.
    if let Features::Making(making) = features {
        let code = loveletter_font::timing::timed("write: wait for the feature code", making)?;
        keep(
            &dir.join("features.fea"),
            (!code.is_empty()).then(|| code.replace("\r\n", "\n").into_bytes()),
        )?;
    }

    // Delete what norad would not have written: the file of a glyph that is
    // gone, a layer's own info, a temporary file that a failed save left
    // behind, and the data and image folders of a package that has none now.
    let swept = loveletter_font::timing::wanted().then(std::time::Instant::now);
    // Compare by file name: every change looks at thousands of glyphs.
    let kept: std::collections::HashSet<&std::ffi::OsStr> = contents
        .values()
        .map(|f| f.as_os_str())
        .chain(std::iter::once(std::ffi::OsStr::new("contents.plist")))
        .collect();
    for entry in fs::read_dir(&glyphs_dir)? {
        let entry = entry?;
        if !kept.contains(entry.file_name().as_os_str()) {
            remove(&entry.path())?;
        }
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == WRITING) {
            remove(&path)?;
        }
    }
    for folder in ["data", "images"] {
        remove(&dir.join(folder))?;
    }
    if let Some(started) = swept {
        eprintln!(
            "timing: write: take out what the package no longer holds {:.1} ms",
            started.elapsed().as_secs_f64() * 1e3
        );
    }
    Ok(())
}

/// The glyph index as the package holds it: glyph name to `.glif` file. An
/// absent index (a package being made) is empty.
fn read_contents(path: &Path) -> Result<BTreeMap<String, PathBuf>> {
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let map: BTreeMap<String, String> = plist::from_file(path).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("{} could not be read: {e}", path.display()),
        )
    })?;
    Ok(map
        .into_iter()
        .map(|(k, v)| (k, PathBuf::from(v)))
        .collect())
}

/// The `.glif` file name for a glyph that is new to a package. It follows the
/// UFO 3 common user-name-to-file-name algorithm as norad writes it (norad's
/// own function is private):
///
/// - illegal characters become `_`;
/// - an underscore follows each capital;
/// - a leading period becomes `_`;
/// - reserved stems get a prefix;
/// - the name has 255 characters at most;
/// - a two-digit counter is added when a name is already `taken` (compared
///   case-insensitively, in lowercase).
fn glif_file_name(name: &str, taken: &std::collections::HashSet<String>) -> PathBuf {
    use std::fmt::Write;
    const SUFFIX: &str = ".glif";
    const ILLEGAL: &[char] = &[
        ':', '?', '"', '(', ')', '[', ']', '*', '/', '\\', '+', '<', '>', '|',
    ];
    const RESERVED: &[&str] = &[
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
        "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    const MAX_LEN: usize = 255;
    let mut result = String::with_capacity(name.len() + SUFFIX.len());
    for c in name.chars() {
        match c {
            '.' if result.is_empty() => result.push('_'),
            c if ILLEGAL.contains(&c) => result.push('_'),
            c if c.is_uppercase() => {
                result.push(c);
                result.push('_');
            }
            c => result.push(c),
        }
    }
    if let Some(stem) = result.split('.').next()
        && RESERVED.contains(&stem)
    {
        result.insert(0, '_');
    }
    let clip = |result: &mut String, to: usize| {
        let mut boundary = to.min(result.len());
        while !result.is_char_boundary(boundary) {
            boundary -= 1;
        }
        result.truncate(boundary);
    };
    if result.len() + SUFFIX.len() > MAX_LEN {
        clip(&mut result, MAX_LEN - SUFFIX.len());
    }
    let candidate = format!("{result}{SUFFIX}");
    if !taken.contains(&candidate.to_lowercase()) {
        return PathBuf::from(candidate);
    }
    const NUMBER_LEN: usize = 2;
    if result.len() + SUFFIX.len() + NUMBER_LEN > MAX_LEN {
        clip(&mut result, MAX_LEN - SUFFIX.len() - NUMBER_LEN);
    }
    for counter in 1..100u8 {
        let mut numbered = result.clone();
        // Writing to a String cannot fail.
        let _ = write!(numbered, "{counter:0>2}");
        numbered.push_str(SUFFIX);
        if !taken.contains(&numbered.to_lowercase()) {
            return PathBuf::from(numbered);
        }
    }
    // A hundred glyphs whose names differ only in case. In practice nothing
    // reaches the second method of the UFO specification (a fifteen-digit
    // counter), so the last candidate is used.
    PathBuf::from(format!("{result}99{SUFFIX}"))
}

/// Whether this writer covers the whole package.
pub(crate) fn fits_in_place(ufo: &norad::Font) -> bool {
    let layer = ufo.default_layer();
    ufo.layers.len() == 1
        && layer.color.is_none()
        && layer.lib.is_empty()
        && ufo.data.is_empty()
        && ufo.images.is_empty()
        && ufo
            .font_info
            .guidelines
            .as_ref()
            .is_none_or(|g| g.is_empty())
}

/// Make `path` hold `bytes`, or remove the file when there are no bytes.
fn keep(path: &Path, bytes: Option<Vec<u8>>) -> Result<()> {
    match bytes {
        Some(bytes) => {
            let written = write_if_different(path, &bytes)?;
            if written {
                loveletter_font::timing::note("write: wrote", path.display());
            }
            Ok(())
        }
        None => remove(path),
    }
}

/// Write `bytes` to `path` unless they are already there. The bytes go to a
/// file beside it first, which is then renamed over it, so the modification
/// time of the folder moves with the write. Returns whether the file was
/// written.
///
/// A reader learns that a file moved from its stamp: its time, its size and,
/// on Unix, its inode (`UfoStore::file_stamps`). Windows gives no inode, and
/// its clock ticks in milliseconds. So a file written twice within a tick
/// with the same number of bytes (a square of 300 undone to a square of
/// 100) kept its stamp, and an app that reads only the files that moved
/// kept the old glyph. The new file therefore takes a time after the old
/// one's wherever the clock has not moved on.
fn write_if_different(path: &Path, bytes: &[u8]) -> Result<bool> {
    if fs::read(path).is_ok_and(|on_disk| on_disk == bytes) {
        return Ok(false);
    }
    let replaced = fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Error::new(ErrorCode::Internal, "a package file has no name"))?;
    let temporary = path.with_file_name(format!(".{name}.{WRITING}"));
    let mut file = fs::File::create(&temporary)?;
    file.write_all(bytes)?;
    if let Some(replaced) = replaced {
        let written = file.metadata().and_then(|m| m.modified());
        if written.is_ok_and(|written| written <= replaced) {
            // A time that cannot be set leaves the file as it is: the
            // write itself succeeded.
            let _ = file.set_modified(replaced + STAMP_STEP);
        }
    }
    drop(file);
    fs::rename(&temporary, path)?;
    Ok(true)
}

/// How far after the file that it replaces a file's time is set when the
/// clock has not moved between the two writes. It is longer than the units
/// in which NTFS (100 ns), APFS (1 ns) and ext4 (1 ns) keep a time.
const STAMP_STEP: std::time::Duration = std::time::Duration::from_micros(1);

fn remove(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path)?,
        Ok(_) => fs::remove_file(path)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

fn plist_bytes(value: &impl serde::Serialize, options: &norad::WriteOptions) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    plist::to_writer_xml_with_options(&mut bytes, value, options.xml_options())
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot write plist: {e}")))?;
    Ok(bytes)
}

/// Sort the keys at every level, as norad writes a lib.
fn sort_keys(dict: &mut plist::Dictionary) {
    dict.sort_keys();
    for value in dict.values_mut() {
        if let Some(inner) = value.as_dictionary_mut() {
            sort_keys(inner);
        }
    }
}

/// Kerning as norad writes it: a whole value is an integer.
fn kerning_value(kerning: &norad::Kerning) -> plist::Value {
    let mut outer = plist::Dictionary::new();
    for (left, row) in kerning {
        let mut inner = plist::Dictionary::new();
        for (right, value) in row {
            let value = if (value - value.round()).abs() < f64::EPSILON {
                plist::Value::Integer(i64::from(*value as i32).into())
            } else {
                plist::Value::Real(*value)
            };
            inner.insert(right.to_string(), value);
        }
        outer.insert(left.to_string(), plist::Value::Dictionary(inner));
    }
    plist::Value::Dictionary(outer)
}

fn cannot_write(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorCode::Io,
        format!("cannot write {}: {e}", path.display()),
    )
}

// Why not the CLI or the UI: two commands never write one file within a tick
// of the clock, and no reply shows a file's time. The case is two writes of
// the same length with no time between them, which only a call can make.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_again_takes_a_later_time_even_at_the_same_length() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("a.glif");
        let time = |path: &Path| {
            fs::metadata(path)
                .and_then(|m| m.modified())
                .unwrap_or_else(|e| panic!("{e}"))
        };
        assert!(write_if_different(&path, b"square 100").unwrap_or_else(|e| panic!("{e}")));
        let mut before = time(&path);
        for bytes in [b"square 300", b"square 100", b"square 300"] {
            // A clock that stands still: the file to replace is as new as
            // any file written now can be.
            let ahead = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
            fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|f| f.set_modified(ahead))
                .unwrap_or_else(|e| panic!("{e}"));
            before = before.max(time(&path));
            assert!(write_if_different(&path, bytes).unwrap_or_else(|e| panic!("{e}")));
            let after = time(&path);
            assert!(
                after > before,
                "the time stood still: {before:?} then {after:?}"
            );
            before = after;
        }
        // The same bytes are not written, and the time stays.
        assert!(!write_if_different(&path, b"square 300").unwrap_or_else(|e| panic!("{e}")));
        assert_eq!(time(&path), before);
    }
}
