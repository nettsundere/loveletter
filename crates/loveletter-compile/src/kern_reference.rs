//! The default kerning voice, per kind of pair, derived from the reference
//! fonts installed on the machine.
//!
//! `kern reference` reads the installed fonts. It fits the voice of each
//! reference to that reference's own kerning on the shapes of the font being
//! kerned (the same fit that `kern voice fit --like` makes). Then it takes
//! the median per kind of pair over the references that vote. A font votes
//! only when it earns the vote. It must be a text face (no monospace, script,
//! novelty or symbol). It must also show that it spaced the script by hand:
//! it kerns the telltale pairs of that script (`AV To Ta` / `ГА ТА РА` /
//! `ΓΑ ΤΑ`). Its vote is weighted by likeness: for a serif font, a serif
//! reference votes at full weight and a sans at half. The owner's marks
//! (`kern reference mark`) adjust the vote. A bad mark keeps a reference
//! out; a good mark lets in one that the filter would have left out.
//!
//! Nothing ships and nothing is copied out of the fonts. The cache keeps
//! only the fitted voice, a few numbers per reference. It is keyed by the
//! content of the font file, so an updated font is read again and a missing
//! one is forgotten. The cache lives in the `.loveletter` folder of the font
//! being kerned, so two fonts keep two caches, and neither cache holds data
//! from another font's machine.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use loveletter_font::{Result, Voice, hand_pair_values};
use read_fonts::types::NameId;
use read_fonts::{FontRef, TableProvider};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::import::import_ttf;

/// The telltale pairs of each script. A font that kerns these pairs spaced
/// the script by hand, so its voice may vote on that script. `AV To Ta` for Latin,
/// `ГА ТА РА` for Cyrillic, `ΓΑ ΤΑ` for Greek.
const TELLTALES: [(&str, &[(char, char)]); 3] = [
    ("latin", &[('A', 'V'), ('T', 'o'), ('T', 'a')]),
    ("cyrillic", &[('Г', 'А'), ('Т', 'А'), ('Р', 'А')]),
    ("greek", &[('Γ', 'Α'), ('Τ', 'Α')]),
];

/// A font proves a script by kerning more than half of its telltale pairs.
fn proves(kerned: usize, of: usize) -> bool {
    kerned * 2 > of
}

/// Extra characters read beside the characters of the font being kerned, so
/// that the filter can see stems and serifs (Latin) and the telltale pairs
/// of every script.
const FILTER_CHARS: &str = "AVToanmHIilwГТРАΓΤΑ";

/// The scripts that a character belongs to, or none for punctuation.
fn script_of(c: char) -> Option<&'static str> {
    if ('\u{400}'..='\u{4ff}').contains(&c) {
        Some("cyrillic")
    } else if ('\u{370}'..='\u{3ff}').contains(&c) {
        Some("greek")
    } else if c.is_alphabetic() {
        Some("latin")
    } else {
        None
    }
}

/// The scripts that the font being kerned draws, in the order in which the
/// telltales name them.
fn font_scripts(font: &loveletter_font::Font) -> Vec<&'static str> {
    let mut scripts = Vec::new();
    for (script, _) in TELLTALES {
        if font
            .glyphs
            .values()
            .flat_map(|g| g.unicodes.iter().copied())
            .filter_map(script_of)
            .any(|s| s == script)
        {
            scripts.push(script);
        }
    }
    scripts
}

/// FNV-1a over bytes: the same on every machine, so a cache written by one
/// process is found by the next.
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The content key of a font file: FNV-1a over its bytes, as hex. `None`
/// when the file cannot be read. A mark stores this key, so that the mark
/// can be shown as stale once the file changes.
pub fn content_of(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(format!("{:016x}", fnv(&bytes)))
}

/// FNV-1a over the character set of the font being kerned and the version
/// of the measure. A font whose letters change (or a measure that changed)
/// then does not read a stale voice from the cache.
fn font_key(font: &loveletter_font::Font) -> u64 {
    let mut chars: Vec<char> = font
        .glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    chars.sort_unstable();
    chars.dedup();
    let mut bytes = Vec::new();
    for c in chars {
        bytes.extend_from_slice(&(c as u32).to_le_bytes());
    }
    bytes.extend_from_slice(&loveletter_font::KERN_MEASURE.to_le_bytes());
    fnv(&bytes)
}

/// The directories that fonts are discovered in: the system's own, then the
/// user's. Missing directories are skipped. `kern reference` reads this set
/// when no `--fonts` is given. The folders that `LOVELETTER_INSTALLED_FONTS`
/// names take their place, as they do for the installed copies of a built
/// font: an agent or a test names the fonts that count as installed.
pub fn system_font_dirs() -> Vec<PathBuf> {
    if let Some(dirs) = std::env::var_os(crate::installed_copies::INSTALLED_FONTS_ENV) {
        return std::env::split_paths(&dirs).collect();
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/System/Library/Fonts/Supplemental"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = &home {
            dirs.push(home.join("Library/Fonts"));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(home) = &home {
            dirs.push(home.join(".fonts"));
            dirs.push(home.join(".local/share/fonts"));
        }
    }
    #[cfg(windows)]
    {
        let _ = &home;
        dirs.extend(windows_font_dirs());
    }
    dirs
}

/// The Fonts folders of Windows: the computer's (`%WINDIR%\Fonts`), then
/// the person's own, where Windows installs a font for one user.
#[cfg(windows)]
pub(crate) fn windows_font_dirs() -> Vec<PathBuf> {
    let windows = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut dirs = vec![windows.join("Fonts")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join(r"Microsoft\Windows\Fonts"));
    }
    dirs
}

/// Whether a path names a font file, by its extension.
fn is_font(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"))
}

fn walk_fonts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            walk_fonts(&path, out);
        } else if meta.is_file() && is_font(&path) {
            out.push(path);
        }
    }
}

/// Every font file under `dirs`, recursively, `.ttf`, `.otf` or `.ttc`, in
/// a stable order. A `dir` that is itself a font file is read as one.
pub fn list_fonts(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in dirs {
        if dir.is_file() {
            if is_font(dir) {
                out.push(dir.clone());
            }
            continue;
        }
        walk_fonts(dir, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

/// A name from a font's name table; empty when the table or the record is
/// missing.
fn name_of(font: &FontRef<'_>, id: NameId) -> String {
    let Ok(table) = font.name() else {
        return String::new();
    };
    table
        .name_record()
        .iter()
        .filter(|r| r.name_id() == id)
        .find_map(|r| r.string(table.string_data()).ok().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// Why a face's own name shows that it is not a text face; `None` for a text
/// face. The name is a hint beside the measured checks (monospace advances,
/// the telltale proof). A font named "Script" or "Symbols" is not a text
/// face, whatever its letters do.
fn name_excludes(family: &str, full: &str) -> Option<&'static str> {
    let lower = format!("{} {}", family, full).to_lowercase();
    for (marker, reason) in [
        ("mono", "a monospace face"),
        ("typewriter", "a monospace face"),
        ("courier", "a monospace face"),
        ("menlo", "a monospace face"),
        ("monaco", "a monospace face"),
        ("script", "a script face"),
        ("hand", "a script face"),
        ("cursive", "a script face"),
        ("callig", "a script face"),
        ("brush", "a script face"),
        ("chalk", "a script face"),
        ("marker", "a script face"),
        ("comic", "a script face"),
        ("snell", "a script face"),
        ("savoye", "a script face"),
        ("zapfino", "a script face"),
        ("chancery", "a script face"),
        ("herculanum", "a script face"),
        ("noteworthy", "a script face"),
        ("signpainter", "a script face"),
        ("party", "a novelty face"),
        ("phosphate", "a novelty face"),
        ("blackletter", "a blackletter face"),
        ("fraktur", "a blackletter face"),
        ("symbol", "a symbol face"),
        ("dingbat", "a symbol face"),
        ("emoji", "a symbol face"),
        ("icons", "a symbol face"),
        ("lastresort", "a symbol face"),
        ("braille", "a symbol face"),
        ("stix", "a maths face"),
        ("math", "a maths face"),
    ] {
        if lower.contains(marker) {
            return Some(reason);
        }
    }
    None
}

/// One reference font, read and assessed.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Reference {
    /// The font file, as discovered.
    pub file: String,
    pub family: String,
    pub style: String,
    /// Whether its stem letters have a serif. `kern reference` uses this to
    /// weight likeness (serif with serif).
    pub serif: bool,
    /// Whether it is a text face: not monospace, script, novelty or symbol.
    pub text_face: bool,
    /// The scripts whose telltale pairs it kerns, in the telltales' order.
    pub proven: Vec<String>,
    /// Its own voice, fitted to its kerning on the shapes of the font being
    /// kerned.
    pub voice: Option<Voice>,
    /// The pairs of the reference that the fit read.
    pub pairs: usize,
    /// The mean distance left between the fitted voice and its targets, in
    /// font units.
    pub residual: f64,
    /// Whether it votes on the default voice, after the owner's marks.
    pub votes: bool,
    /// Its weight in the median: how much it is like the font being kerned.
    pub weight: f64,
    /// Why it does not vote; empty when it votes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excluded: Option<String>,
}

/// What `kern reference` read: the references, which of them vote, and the
/// default voice that their medians make.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ReferenceSet {
    pub references: Vec<Reference>,
    /// The default voice: per kind of pair, the weighted median over the
    /// voting references. `None` when none votes.
    pub voice: Option<Voice>,
    /// How many references voted.
    pub voting: usize,
    /// The scripts that the font being kerned draws. A reference must prove
    /// these scripts to vote.
    pub scripts: Vec<String>,
}

/// What is cached for one reference: everything that depends only on the
/// bytes of the reference and the letters of the font being kerned, never on
/// the owner's marks (which are kept on the font itself).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Cached {
    family: String,
    style: String,
    serif: bool,
    text_face: bool,
    proven: Vec<String>,
    voice: Option<[f64; 5]>,
    pairs: usize,
    residual: f64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Cache {
    font: u64,
    references: BTreeMap<String, Cached>,
}

/// The cache file for `dir`, which is the font's `.loveletter` folder.
fn cache_file(dir: &Path) -> PathBuf {
    dir.join("kern-reference.json")
}

fn load_cache(dir: &Path, font_key: u64) -> Cache {
    // An empty cache carries the font's key too. It started as 0 once, so
    // every run saved its readings under 0 and the next run threw them away:
    // `kern reference show` fitted all 369 installed references again each
    // time, 130 s on this Mac (2026-11-22).
    let empty = Cache {
        font: font_key,
        ..Cache::default()
    };
    let Ok(bytes) = std::fs::read(cache_file(dir)) else {
        return empty;
    };
    let Ok(cache) = serde_json::from_slice::<Cache>(&bytes) else {
        return empty;
    };
    if cache.font != font_key {
        return empty;
    }
    cache
}

fn save_cache(dir: &Path, cache: &Cache) {
    let Ok(json) = serde_json::to_vec_pretty(cache) else {
        return;
    };
    let temporary = cache_file(dir).with_extension(format!("json.{}", std::process::id()));
    if std::fs::write(&temporary, json).is_ok() {
        let _ = std::fs::rename(temporary, cache_file(dir));
    }
}

/// Read one reference and assess it: its name, its serif, whether it is a
/// text face, the scripts that it proves, and its voice fitted to its own
/// kerning on the shapes of the font being kerned. `None` when the file
/// cannot be read as a font. The cached facts are reused when the content of
/// the file and the letters of the font being kerned have not changed. A
/// reference read afresh comes back with what to keep in the cache.
fn read_reference(
    font: &loveletter_font::Font,
    path: &Path,
    cache: &Cache,
) -> Option<(Reference, Option<(String, Cached)>)> {
    let bytes = std::fs::read(path).ok()?;
    let content = format!("{:016x}", fnv(&bytes));
    if let Some(cached) = cache.references.get(&content) {
        let reference = Reference {
            file: path.display().to_string(),
            family: cached.family.clone(),
            style: cached.style.clone(),
            serif: cached.serif,
            text_face: cached.text_face,
            proven: cached.proven.clone(),
            voice: cached.voice.map(voice_from),
            pairs: cached.pairs,
            residual: cached.residual,
            votes: false,
            weight: 1.0,
            excluded: None,
        };
        return Some((reference, None));
    }

    let Ok(font_ref) = FontRef::from_index(&bytes, 0) else {
        return None;
    };
    let family = name_of(&font_ref, NameId::TYPOGRAPHIC_FAMILY_NAME);
    let family = if family.is_empty() {
        name_of(&font_ref, NameId::FAMILY_NAME)
    } else {
        family
    };
    let style = name_of(&font_ref, NameId::TYPOGRAPHIC_SUBFAMILY_NAME);
    let style = if style.is_empty() {
        name_of(&font_ref, NameId::SUBFAMILY_NAME)
    } else {
        style
    };
    let full = name_of(&font_ref, NameId::FULL_NAME);

    // Import the characters of the font being kerned plus the filter's stems
    // and telltales, so that one read serves both the fit and the filter.
    let mut chars: Vec<char> = font
        .glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    for c in FILTER_CHARS.chars() {
        if !chars.contains(&c) {
            chars.push(c);
        }
    }
    chars.sort_unstable();
    chars.dedup();
    let imported = import_ttf(&bytes, 0, Some(&chars), None, None).ok()?;
    let reference = &imported.font;
    let Judged {
        mono,
        serif,
        proven,
    } = judge(reference);

    // Fit the voice to the reference's own kerning, over the characters of
    // the font being kerned. The extra filter letters only add pairs. The fit
    // reads all of them, as `kern voice fit --like` reads the reference.
    let targets = hand_pair_values(reference);
    let fit = if targets.is_empty() {
        None
    } else {
        loveletter_font::fit_voice_report(reference, &targets, None).ok()
    };
    let (voice, pairs, residual) = match fit {
        Some(fit) => (Some(voice_to(&fit.voice)), fit.pairs, fit.residual),
        None => (None, 0, 0.0),
    };

    let text_face = !mono && name_excludes(&family, &full).is_none();
    let cached = Cached {
        family: family.clone(),
        style: style.clone(),
        serif,
        text_face,
        proven: proven.clone(),
        voice,
        pairs,
        residual,
    };
    let reference = Reference {
        file: path.display().to_string(),
        family,
        style,
        serif,
        text_face,
        proven,
        voice: voice.map(voice_from),
        pairs,
        residual,
        votes: false,
        weight: 1.0,
        excluded: None,
    };
    Some((reference, Some((content, cached))))
}

/// What the letters of a reference show about it, read from the loaded
/// reference.
struct Judged {
    /// The stem and body letters all have the same advance.
    mono: bool,
    /// The stem letters have a serif (something sticks out past the stem).
    serif: bool,
    /// The scripts whose telltale pairs it kerns.
    proven: Vec<String>,
}

fn judge(reference: &loveletter_font::Font) -> Judged {
    let advances: Vec<f64> = ['i', 'm', 'w', 'o', 'n', 'H', 'A', 'V']
        .iter()
        .filter_map(|c| {
            reference
                .ordered_glyphs()
                .find(|g| g.unicodes.contains(c))
                .map(|g| g.advance)
        })
        .collect();
    let mono = advances.len() >= 4 && advances.iter().all(|a| (*a - advances[0]).abs() < 1.0);
    let serif = loveletter_font::KernModel::default()
        .in_font(reference, None)
        .map(|m| m.serif.iter().any(|s| *s > 0.0))
        .unwrap_or(false);
    let glyph_of = |c: char| -> Option<String> {
        reference
            .ordered_glyphs()
            .find(|g| g.unicodes.contains(&c))
            .map(|g| g.name.clone())
    };
    let kerned = |l: &str, r: &str| {
        reference
            .kerning
            .get(l)
            .and_then(|row| row.get(r))
            .is_some_and(|v| *v != 0.0)
    };
    let mut proven = Vec::new();
    for (script, pairs) in TELLTALES {
        let mut n = 0;
        for (l, r) in pairs {
            let (Some(l), Some(r)) = (glyph_of(*l), glyph_of(*r)) else {
                continue;
            };
            if kerned(&l, &r) {
                n += 1;
            }
        }
        if proves(n, pairs.len()) {
            proven.push(script.to_owned());
        }
    }
    Judged {
        mono,
        serif,
        proven,
    }
}

fn voice_to(v: &Voice) -> [f64; 5] {
    [
        v.capitals,
        v.capital_lower,
        v.lowercase,
        v.lower_capital,
        v.punctuation,
    ]
}

fn voice_from(n: [f64; 5]) -> Voice {
    Voice {
        capitals: n[0],
        capital_lower: n[1],
        lowercase: n[2],
        lower_capital: n[3],
        punctuation: n[4],
    }
}

/// A reference is like the font being kerned when both have serifs or
/// neither does. For a serif font, a serif reference votes at full weight and
/// a sans at [`OTHER_WEIGHT`].
const OTHER_WEIGHT: f64 = 0.5;

/// [`kern_references`] over the installed fonts ([`system_font_dirs`]), with
/// the readings kept in the font's `.loveletter` folder under `root`: what
/// `kern reference show` reads, and what the apps' Reference Fonts sheet
/// shows. Setting `cancelled` stops the reading, as [`kern_references`]
/// says.
pub fn installed_references(
    font: &loveletter_font::Font,
    root: &Path,
    cancelled: &AtomicBool,
) -> Result<ReferenceSet> {
    let cache_dir = root.join(loveletter_font::session::HISTORY_DIR);
    std::fs::create_dir_all(&cache_dir).map_err(|e| {
        loveletter_font::Error::new(
            loveletter_font::ErrorCode::Io,
            format!("cannot make {}: {e}", cache_dir.display()),
        )
    })?;
    kern_references(
        font,
        &system_font_dirs(),
        &font.reference_marks,
        &cache_dir,
        cancelled,
    )
}

/// Read the installed references, assess them, and take the weighted median
/// voice over the ones that vote. `dirs` are the font directories to scan
/// (the system's when empty). `marks` are the owner's marks, and `cache_dir`
/// is the font's `.loveletter` folder. Reading never fails the command: an
/// unreadable font is simply not a reference.
///
/// The reading stops when `cancelled` is set, as when a person closes the
/// sheet that waits for it: it reads no more fonts, keeps the readings that
/// it made, and fails with `Stopped`. A first reading keeps every core busy
/// for a while, and a closed sheet's work is nobody's (2026-11-30: the
/// reading went on for minutes after its sheet closed, and the window
/// answered slowly all that time).
pub fn kern_references(
    font: &loveletter_font::Font,
    dirs: &[PathBuf],
    marks: &[loveletter_font::kern_reference::ReferenceMark],
    cache_dir: &Path,
    cancelled: &AtomicBool,
) -> Result<ReferenceSet> {
    let scripts = font_scripts(font);
    let serif = loveletter_font::KernModel::default()
        .in_font(font, None)
        .map(|m| m.serif.iter().any(|s| *s > 0.0))
        .unwrap_or(false);
    let mut cache = load_cache(cache_dir, font_key(font));
    // Each reference is read and fitted by itself, so they are read side by
    // side, in their order. Read one after another, the 369 references of
    // this Mac took 130 s on one core (2026-11-22).
    // A first run on a machine fits every reference, which takes some
    // seconds: a person or an agent who waits sees how far it got, every
    // 25 references (2026-11-22, item 399).
    let read: Vec<(Reference, Option<(String, Cached)>)> = {
        use rayon::prelude::*;
        use std::sync::atomic::AtomicUsize;
        let cache = &cache;
        let paths = list_fonts(dirs);
        let done = AtomicUsize::new(0);
        let read = paths
            .par_iter()
            .filter_map(|path| {
                if cancelled.load(Ordering::Relaxed) {
                    return None;
                }
                let read = read_reference(font, path, cache);
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_multiple_of(25) || n == paths.len() {
                    loveletter_font::progress::tell(&loveletter_font::progress::Progress {
                        what: "reference fonts",
                        done: n,
                        of: paths.len(),
                        detail: "reading".to_owned(),
                    });
                }
                read
            })
            .collect();
        loveletter_font::progress::clear_beside();
        read
    };
    if cancelled.load(Ordering::Relaxed) {
        // The fonts that were fitted before the stop need no fitting again.
        for (_, fresh) in read {
            if let Some((content, cached)) = fresh {
                cache.references.insert(content, cached);
            }
        }
        save_cache(cache_dir, &cache);
        return Err(loveletter_font::Error::new(
            loveletter_font::ErrorCode::Stopped,
            "the reading of the reference fonts was stopped",
        )
        .with_hint(
            "Open Reference Fonts again to read the rest; the fonts read so far are kept.",
        ));
    }
    let mut references = Vec::new();
    for (mut reference, fresh) in read {
        if let Some((content, cached)) = fresh {
            cache.references.insert(content, cached);
        }
        // The mark, if any, overrides the filter.
        let mark = marks.iter().find(|m| m.font == reference.file);
        let mut excluded: Option<String> = None;
        match mark {
            Some(m) if m.verdict == loveletter_font::kern_reference::ReferenceVerdict::Bad => {
                excluded = Some("marked bad".to_owned());
            }
            Some(m) if m.verdict == loveletter_font::kern_reference::ReferenceVerdict::Good => {
                // A good mark lets a reference vote that the filter would
                // have left out. The reference still needs kerning to fit a
                // voice from.
                if reference.voice.is_none() {
                    excluded = Some("kerns none of the font's pairs".to_owned());
                }
            }
            _ => {
                if !reference.text_face {
                    excluded = Some("not a text face".to_owned());
                } else if reference.voice.is_none() {
                    excluded = Some("kerns none of the font's pairs".to_owned());
                } else if reference.proven.is_empty() {
                    excluded = Some("kerns none of the scripts' telltale pairs".to_owned());
                } else if !reference
                    .proven
                    .iter()
                    .any(|p| scripts.contains(&p.as_str()))
                {
                    excluded = Some("its scripts are not the font's".to_owned());
                }
            }
        }
        reference.weight = if reference.serif == serif {
            1.0
        } else {
            OTHER_WEIGHT
        };
        reference.votes = excluded.is_none();
        reference.excluded = excluded;
        references.push(reference);
    }
    save_cache(cache_dir, &cache);

    let voting: Vec<&Reference> = references.iter().filter(|r| r.votes).collect();
    let voice = if voting.is_empty() {
        None
    } else {
        let median_of = |slot: usize| {
            let values: Vec<(f64, f64)> = voting
                .iter()
                .filter_map(|r| r.voice.map(|v| (v.numbers()[slot].1, r.weight)))
                .collect();
            weighted_median(&values)
        };
        Some(Voice {
            capitals: median_of(0),
            capital_lower: median_of(1),
            lowercase: median_of(2),
            lower_capital: median_of(3),
            punctuation: median_of(4),
        })
    };
    let voting = voting.len();
    Ok(ReferenceSet {
        references,
        voice,
        voting,
        scripts: scripts.into_iter().map(str::to_owned).collect(),
    })
}

/// How many references `kern compare` reads pairs from by default: enough
/// to give a steady median, and few enough that reading the installed fonts
/// takes seconds.
pub const PAIR_REFERENCES: usize = 24;

/// A reference that `kern compare` reads pairs from: how it was assessed, and
/// the font loaded with only the letters of the pairs and of the filter, in
/// its own shapes with its own kerning.
#[derive(Debug)]
pub struct PairReference {
    pub reference: Reference,
    pub font: loveletter_font::Font,
}

/// The references that `kern compare` reads pairs from (see
/// [`pair_references`]).
#[derive(Debug)]
pub struct PairReferences {
    /// The references that vote, the most like the font being kerned first,
    /// at most as many as asked for.
    pub voting: Vec<PairReference>,
    /// The font files looked at.
    pub looked_at: usize,
    /// The number of files whose letters were read in. The rest were skipped
    /// because of what the file reports about itself (its characters, its
    /// colour tables, its name).
    pub read: usize,
}

/// The stems that the white of a pair is divided by (Н·Н for capitals, n·n
/// for lowercase), read in beside the letters of the pairs.
const STEM_CHARS: &str = "HInНнПп";

/// A few of the most common ideographs, kana and hangul. A face that maps
/// most of them is a CJK face. Its Latin, Greek and Cyrillic exist to go with
/// its own script; they are not meant as a text face for those scripts.
const CJK_SAMPLE: &str = "的一是不了人我在有他这中大来上国个到说们あいうアイウ가나다";

/// What a font file reports about itself, read before any outline.
struct SaidOfItself {
    family: String,
    style: String,
    full: String,
    /// It draws in colour (`COLR`, `CBDT`, `sbix` or `SVG `).
    colour: bool,
    /// It maps most of [`CJK_SAMPLE`].
    cjk: bool,
}

/// What the font file `bytes` reports about itself; `None` when it is not a
/// font or maps the characters of none of the scripts in `must_draw`.
fn said_of_itself(bytes: &[u8], must_draw: &[Vec<char>]) -> Option<SaidOfItself> {
    let font = FontRef::from_index(bytes, 0).ok()?;
    let cmap = font.cmap().ok()?;
    if !must_draw
        .iter()
        .any(|script| script.iter().all(|c| cmap.map_codepoint(*c).is_some()))
    {
        return None;
    }
    let colour = [b"COLR", b"CBDT", b"sbix", b"SVG "]
        .iter()
        .any(|tag| font.table_data(read_fonts::types::Tag::new(tag)).is_some());
    let sample = CJK_SAMPLE.chars().count();
    let cjk = CJK_SAMPLE
        .chars()
        .filter(|c| cmap.map_codepoint(*c).is_some())
        .count()
        * 2
        > sample;
    let named = |typographic: NameId, plain: NameId| {
        let name = name_of(&font, typographic);
        if name.is_empty() {
            name_of(&font, plain)
        } else {
            name
        }
    };
    Some(SaidOfItself {
        family: named(NameId::TYPOGRAPHIC_FAMILY_NAME, NameId::FAMILY_NAME),
        style: named(NameId::TYPOGRAPHIC_SUBFAMILY_NAME, NameId::SUBFAMILY_NAME),
        full: name_of(&font, NameId::FULL_NAME),
        colour,
        cjk,
    })
}

/// The references from which `kern compare` reads the pairs of the letters
/// `chars`, taken from the fonts under `dirs`. They are assessed and marked
/// as [`kern_references`] assesses them. So a reference votes only when it
/// is a text face that proved it spaced one of the font's scripts, and when
/// it kerns. The search is bounded, so the installed fonts take seconds, not
/// an hour:
///
/// - what a file reports about itself is read before any outline, and a
///   face that cannot draw the scripts of the pairs, a colour face, a CJK
///   face or a face whose name rules it out is left unread;
/// - each font is loaded with those letters only, and dropped once assessed;
/// - at most `max` references vote, the most alike (a serif for a serif)
///   first, and once `max` of full likeness are found the rest are not read.
///
/// A bad mark keeps a font out unread. A good mark lets one in past the name
/// and the proof, though it still has to draw and kern the letters.
pub fn pair_references(
    font: &loveletter_font::Font,
    dirs: &[PathBuf],
    marks: &[loveletter_font::kern_reference::ReferenceMark],
    chars: &[char],
    max: usize,
) -> PairReferences {
    use loveletter_font::kern_reference::ReferenceVerdict;
    use loveletter_font::timing::{Tally, timed};
    static READ_FILE: Tally = Tally::new("kern compare: read a font file");
    static SAYS_ITSELF: Tally = Tally::new("kern compare: what a file says of itself");
    static READ_IN: Tally = Tally::new("kern compare: read a font's letters in");
    static JUDGE: Tally = Tally::new("kern compare: judge a font");
    let scripts = font_scripts(font);
    let serif = timed("kern compare: the font's own likeness", || {
        loveletter_font::KernModel::default()
            .in_font(font, None)
            .map(|m| m.serif.iter().any(|s| *s > 0.0))
            .unwrap_or(false)
    });
    // What a reference must draw, any one of: the telltale letters of a
    // script that the pairs are written in (or the pairs' own letters where
    // no such script has telltales).
    let pair_scripts: Vec<&str> = chars.iter().filter_map(|c| script_of(*c)).collect();
    let mut must_draw: Vec<Vec<char>> = TELLTALES
        .iter()
        .filter(|(script, _)| pair_scripts.contains(script))
        .map(|(_, pairs)| pairs.iter().flat_map(|(l, r)| [*l, *r]).collect())
        .collect();
    if must_draw.is_empty() {
        must_draw.push(
            chars
                .iter()
                .copied()
                .filter(|c| c.is_alphabetic())
                .collect(),
        );
    }
    let mut read_for: Vec<char> = chars
        .iter()
        .copied()
        .chain(STEM_CHARS.chars())
        .chain(FILTER_CHARS.chars())
        .collect();
    read_for.sort_unstable();
    read_for.dedup();

    let mut alike: Vec<PairReference> = Vec::new();
    let mut unlike: Vec<PairReference> = Vec::new();
    let mut looked_at = 0;
    let mut read = 0;
    for path in list_fonts(dirs) {
        if alike.len() >= max {
            break;
        }
        looked_at += 1;
        let file = path.display().to_string();
        let verdict = marks.iter().find(|m| m.font == file).map(|m| m.verdict);
        if verdict == Some(ReferenceVerdict::Bad) {
            continue;
        }
        let good = verdict == Some(ReferenceVerdict::Good);
        let Ok(bytes) = READ_FILE.tallied(|| std::fs::read(&path)) else {
            continue;
        };
        let Some(said) = SAYS_ITSELF.tallied(|| said_of_itself(&bytes, &must_draw)) else {
            continue;
        };
        let named_out = name_excludes(&said.family, &said.full).is_some();
        if !good && (said.colour || said.cjk || named_out) {
            continue;
        }
        let Ok(imported) = READ_IN.tallied(|| import_ttf(&bytes, 0, Some(&read_for), None, None))
        else {
            continue;
        };
        drop(bytes);
        read += 1;
        let reference_font = imported.font;
        let (judged, kerns) = JUDGE.tallied(|| {
            (
                judge(&reference_font),
                !hand_pair_values(&reference_font).is_empty(),
            )
        });
        let text_face = !judged.mono && !named_out;
        let votes = kerns
            && (good || (text_face && judged.proven.iter().any(|p| scripts.contains(&p.as_str()))));
        if !votes {
            continue;
        }
        let weight = if judged.serif == serif {
            1.0
        } else {
            OTHER_WEIGHT
        };
        let pair_reference = PairReference {
            reference: Reference {
                file,
                family: said.family,
                style: said.style,
                serif: judged.serif,
                text_face,
                proven: judged.proven,
                voice: None,
                pairs: 0,
                residual: 0.0,
                votes: true,
                weight,
                excluded: None,
            },
            font: reference_font,
        };
        if weight >= 1.0 {
            alike.push(pair_reference);
        } else if unlike.len() < max {
            unlike.push(pair_reference);
        }
    }
    for tally in [&READ_FILE, &SAYS_ITSELF, &READ_IN, &JUDGE] {
        tally.report();
    }
    let mut voting = alike;
    voting.extend(unlike);
    voting.truncate(max);
    PairReferences {
        voting,
        looked_at,
        read,
    }
}

/// The weighted median of `values` (value, weight): the value with half the
/// weight on either side, or the largest value when the weights sum to zero.
pub fn weighted_median(values: &[(f64, f64)]) -> f64 {
    let Some(first) = values.first() else {
        return 1.0;
    };
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = sorted.iter().map(|(_, w)| w).sum::<f64>() / 2.0;
    let mut acc = 0.0;
    for (v, w) in &sorted {
        acc += w;
        if acc >= half {
            return *v;
        }
    }
    first.0
}

// Why not the CLI or the UI: no reply shows the weighted median, the telltale count or
// the name filter on its own. The CLI test reads only the medians that they produce.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_weighted_median_halves_the_weight_not_the_count() {
        // The heavier side decides: the value with half the weight on either
        // side.
        assert_eq!(weighted_median(&[(1.0, 3.0), (3.0, 1.0)]), 1.0);
        assert_eq!(weighted_median(&[(1.0, 1.0), (3.0, 3.0)]), 3.0);
        assert_eq!(weighted_median(&[]), 1.0);
    }

    #[test]
    fn a_script_is_proven_by_most_of_its_telltales() {
        assert!(proves(2, 3));
        assert!(!proves(1, 3));
        assert!(proves(2, 2));
        assert!(!proves(1, 2));
    }

    #[test]
    fn name_markers_leave_a_text_face_alone() {
        assert_eq!(name_excludes("Times", "Times Regular"), None);
        assert_eq!(name_excludes("Georgia", "Georgia"), None);
        assert_eq!(name_excludes("Snell Roundhand", ""), Some("a script face"));
        assert_eq!(name_excludes("Apple Symbols", ""), Some("a symbol face"));
    }
}
