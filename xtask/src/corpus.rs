//! `cargo xtask corpus`: every font the tool makes keeps testing it. A fresh
//! font is made from each built-in template and taken through what a release
//! goes through: `glyph derive --all`, `check`, `font release --license ofl`
//! (which builds every style), `font release-check`, and a picture of a
//! sample of its characters. The picture's digest, the characters, the
//! glyphs and the release-check's findings by code are kept in
//! `tests/corpus/templates.json`, committed. A run whose records differ
//! from the kept ones stops and names the templates that moved, with the
//! new pictures in `target/corpus/` to look at: a change to the drawing, to
//! a template, to the build or to the gate is seen, and is accepted with
//! `--accept`, which writes the file again. The accepted picture of each
//! template is kept beside the records (`tests/corpus/<template>.png`, about
//! 3 KB each), so a picture that moved is looked at against the one that it
//! replaces: the run copies that one to `target/corpus/<template>.was.png`
//! and names both. A digest alone told that a picture moved and not what
//! moved in it. A `check` problem stops the run
//! outright: a fresh font must be whole. A local font (`--font`, the
//! owner's shipped families, never written) is taken through the same gate,
//! style by style, with its digests kept under `tests/corpus/fonts/`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use xshell::{Shell, cmd};

/// What is kept of one font (a template's fresh font, or one style of a
/// local font).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The characters drawn in the picture.
    pub sample: String,
    /// A digest of the picture's bytes.
    pub picture: String,
    /// The characters the built font maps, and the glyphs it carries.
    pub characters: usize,
    pub glyphs: usize,
    /// What `font release-check` finds, by code: a gate that moves is a
    /// change too.
    #[serde(default)]
    pub findings: BTreeMap<String, usize>,
}

/// How a run's records compare with the kept ones.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Differences {
    pub moved: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

impl Differences {
    pub fn is_empty(&self) -> bool {
        self.moved.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }
}

/// The names whose records moved, came or went between `kept` and `now`.
pub fn differences(kept: &BTreeMap<String, Record>, now: &BTreeMap<String, Record>) -> Differences {
    let mut d = Differences::default();
    for (name, record) in now {
        match kept.get(name) {
            None => d.added.push(name.clone()),
            Some(was) if was != record => d.moved.push(name.clone()),
            Some(_) => {}
        }
    }
    for name in kept.keys() {
        if !now.contains_key(name) {
            d.removed.push(name.clone());
        }
    }
    d
}

/// A digest of bytes that is the same on every platform and build: FNV-1a,
/// 64 bits, as hex. The pictures are compared, not stored, so a collision
/// would only hide a change.
pub fn digest(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

const TEMPLATE_DIR: &str = "crates/loveletter-font/src/template";
const KEPT_TEMPLATES: &str = "tests/corpus/templates.json";
const KEPT_FONTS: &str = "tests/corpus/fonts";
const SIZE: &str = "48";

/// One character of a template, with what the choice of a sample needs.
struct Sampled {
    character: String,
    /// The glyph takes room on the line: a mark that sits on a letter has
    /// an advance of 0.
    takes_room: bool,
    /// The template draws the glyph from strokes of its own, not as another
    /// glyph placed whole (the Cyrillic `а` is the Latin `a`).
    own_drawing: bool,
}

/// The sample drawn for a template: ten of the characters that its glyphs
/// carry, in the template's order. See [`sample_of`] for the choice. The
/// first ten characters of the Latin template are a space and nine
/// punctuation marks: 50 of its letters changed on 2026-11-14 and no
/// picture moved.
fn template_sample(root: &Path, template: &str) -> Result<String> {
    let path = root.join(TEMPLATE_DIR).join(format!("{template}.json"));
    let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    let json: serde_json::Value = serde_json::from_str(&text)?;
    let characters: Vec<Sampled> = json["glyphs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            Some(Sampled {
                character: g["unicodes"].as_array()?.first()?.as_str()?.to_owned(),
                takes_room: g["advance"].as_f64().is_some_and(|a| a > 0.0),
                own_drawing: g["strokes"].as_array().is_some_and(|s| !s.is_empty()),
            })
        })
        .collect();
    Ok(sample_of(&characters))
}

/// Ten of `characters` to draw, in their order. Each step narrows the
/// choice only where ten are left after it:
///
/// - glyphs that take room on the line, so that a row of accents is not the
///   sample of a script;
/// - glyphs that the template draws itself;
/// - small letters, else letters.
fn sample_of(characters: &[Sampled]) -> String {
    let one = |c: &Sampled, test: fn(char) -> bool| {
        let mut chars = c.character.chars();
        chars.next().is_some_and(test) && chars.next().is_none()
    };
    let steps: [&dyn Fn(&Sampled) -> bool; 4] = [
        &|c| c.takes_room,
        &|c| c.own_drawing,
        &|c| one(c, char::is_alphabetic),
        &|c| one(c, char::is_lowercase),
    ];
    let mut chosen: Vec<&Sampled> = characters.iter().collect();
    for keep in steps {
        let narrowed: Vec<&Sampled> = chosen.iter().copied().filter(|c| keep(c)).collect();
        if narrowed.len() >= 10 {
            chosen = narrowed;
        }
    }
    chosen
        .into_iter()
        .take(10)
        .map(|c| c.character.as_str())
        .collect()
}

/// The built-in templates, by file name.
fn templates(root: &Path) -> Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(root.join(TEMPLATE_DIR))?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".json").map(str::to_owned)
        })
        .collect();
    names.sort();
    Ok(names)
}

fn reply(text: &str) -> Result<serde_json::Value> {
    let v: serde_json::Value = serde_json::from_str(text.trim())?;
    if v["ok"] != serde_json::Value::Bool(true) {
        bail!("the command refused: {}", v["error"]["message"]);
    }
    Ok(v["result"].clone())
}

/// Take one font through the gate and picture its sample. `style` names the
/// style to picture; `None` draws the first.
fn gate(
    sh: &Shell,
    cli: &Path,
    ds: &Path,
    sample: &str,
    style: Option<&str>,
    out: &Path,
    picture: &Path,
) -> Result<Record> {
    let problems = reply(&cmd!(sh, "{cli} --font {ds} check").read()?)?;
    if let Some(list) = problems["problems"].as_array()
        && !list.is_empty()
    {
        bail!(
            "check names {} problems in {}: {}",
            list.len(),
            ds.display(),
            serde_json::to_string(&list[..list.len().min(5)])?
        );
    }
    let release = reply(
        &cmd!(
            sh,
            "{cli} --font {ds} font release --out {out} --license ofl"
        )
        .read()?,
    )?;
    let checked = reply(&cmd!(sh, "{cli} --font {ds} font release-check").read()?)?;
    let mut findings: BTreeMap<String, usize> = BTreeMap::new();
    for f in checked["findings"].as_array().into_iter().flatten() {
        if let Some(code) = f["code"].as_str() {
            *findings.entry(code.to_owned()).or_default() += 1;
        }
    }
    let row = release["styles"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|r| style.is_none_or(|s| r["style"] == s || r["style"].is_null()))
        })
        .cloned()
        .unwrap_or_default();
    let (characters, glyphs) = (
        row["characters"].as_u64().unwrap_or(0) as usize,
        row["glyphs"].as_u64().unwrap_or(0) as usize,
    );
    match style {
        Some(s) => cmd!(
            sh,
            "{cli} --font {ds} --in-style {s} render text {sample} --size {SIZE} --out {picture}"
        )
        .run()?,
        None => cmd!(
            sh,
            "{cli} --font {ds} render text {sample} --size {SIZE} --out {picture}"
        )
        .run()?,
    }
    let bytes = std::fs::read(picture)?;
    Ok(Record {
        sample: sample.to_owned(),
        picture: digest(&bytes),
        characters,
        glyphs,
        findings,
    })
}

fn read_kept(path: &Path) -> Result<BTreeMap<String, Record>> {
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let text = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

fn write_kept(path: &Path, records: &BTreeMap<String, Record>) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::to_string_pretty(records)?;
    text.push('\n');
    std::fs::write(path, text)?;
    Ok(())
}

/// The accepted pictures that an accept writes or takes away, so that the
/// folder holds exactly the picture of each record: `(to write, to remove)`.
/// A picture is written when the folder has none for the record or has
/// another one (`kept_digests` are the digests of the pictures that the
/// folder holds, by record name).
pub fn pictures_to_settle(
    now: &BTreeMap<String, Record>,
    kept_digests: &BTreeMap<String, String>,
) -> (Vec<String>, Vec<String>) {
    let write = now
        .iter()
        .filter(|(name, record)| kept_digests.get(*name) != Some(&record.picture))
        .map(|(name, _)| name.clone())
        .collect();
    let remove = kept_digests
        .keys()
        .filter(|name| !now.contains_key(*name))
        .cloned()
        .collect();
    (write, remove)
}

/// The digests of the accepted pictures in `folder`, by record name.
fn kept_pictures(folder: &Path) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Ok(out);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "png")
            && let Some(name) = path.file_stem().and_then(|n| n.to_str())
        {
            out.insert(name.to_owned(), digest(&std::fs::read(&path)?));
        }
    }
    Ok(out)
}

/// Compare and report; with `accept`, write the records. Returns whether the
/// run passes. With `accepted`, the folder of the accepted pictures, a
/// picture that moved is set beside the one that it replaces, and an accept
/// keeps the new one there.
fn settle(
    what: &str,
    kept_path: &Path,
    now: &BTreeMap<String, Record>,
    pictures: &Path,
    accepted: Option<&Path>,
    accept: bool,
) -> Result<bool> {
    let kept = read_kept(kept_path)?;
    let d = differences(&kept, now);
    if accept && let Some(folder) = accepted {
        // The folder follows the records, also when no record moved: the
        // first accept after this was built fills it.
        let (write, remove) = pictures_to_settle(now, &kept_pictures(folder)?);
        for name in &write {
            let from = pictures.join(format!("{name}.png"));
            if from.exists() {
                std::fs::copy(&from, folder.join(format!("{name}.png")))?;
            }
        }
        for name in &remove {
            std::fs::remove_file(folder.join(format!("{name}.png")))?;
        }
        if !write.is_empty() || !remove.is_empty() {
            eprintln!(
                "corpus: {what}: {} accepted pictures written to {} and {} taken away",
                write.len(),
                folder.display(),
                remove.len()
            );
        }
    }
    if d.is_empty() {
        eprintln!("corpus: {what}: {} records, none moved", now.len());
        return Ok(true);
    }
    for (kind, names) in [("moved", &d.moved), ("new", &d.added), ("gone", &d.removed)] {
        if !names.is_empty() {
            eprintln!("corpus: {what} {kind}: {}", names.join(", "));
        }
    }
    if accept {
        write_kept(kept_path, now)?;
        eprintln!("corpus: {what}: accepted into {}", kept_path.display());
        return Ok(true);
    }
    // Each picture that moved, beside the one that it replaces.
    if let Some(folder) = accepted {
        for name in &d.moved {
            let was = folder.join(format!("{name}.png"));
            if was.exists() {
                let beside = pictures.join(format!("{name}.was.png"));
                std::fs::copy(&was, &beside)?;
                eprintln!(
                    "corpus: {name}: it was {}, and it is {}",
                    beside.display(),
                    pictures.join(format!("{name}.png")).display()
                );
            }
        }
    }
    eprintln!(
        "corpus: {what}: the pictures are in {}; look, then `cargo xtask corpus --accept` to keep them",
        pictures.display()
    );
    Ok(false)
}

/// Run the corpus: every template, then every local font named.
pub fn run(root: &Path, accept: bool, fonts: &[PathBuf]) -> Result<()> {
    let sh = Shell::new()?;
    sh.change_dir(root);
    cmd!(sh, "cargo build -p loveletter-cli").run()?;
    let cli = root.join("target/debug/loveletter");
    let pictures = root.join("target/corpus");
    sh.remove_path(&pictures)?;
    sh.create_dir(&pictures)?;
    let mut passes = true;

    let mut now: BTreeMap<String, Record> = BTreeMap::new();
    for template in templates(root)? {
        let tmp = tempfile::Builder::new()
            .prefix("loveletter-corpus-")
            .tempdir()?;
        let dir = tmp.path().join("font");
        cmd!(
            sh,
            "{cli} font new {dir} --family Corpus --template {template}"
        )
        .run()?;
        let ds = dir.join("Corpus.designspace");
        cmd!(sh, "{cli} --font {ds} glyph derive --all").run()?;
        let sample = template_sample(root, &template)?;
        let picture = pictures.join(format!("{template}.png"));
        let record = gate(
            &sh,
            &cli,
            &ds,
            &sample,
            None,
            &tmp.path().join("release"),
            &picture,
        )
        .with_context(|| format!("template {template}"))?;
        eprintln!(
            "corpus: {template}: {} characters, {} glyphs, picture {}, findings {:?}",
            record.characters, record.glyphs, record.picture, record.findings
        );
        now.insert(template, record);
    }
    let kept_templates = root.join(KEPT_TEMPLATES);
    passes &= settle(
        "templates",
        &kept_templates,
        &now,
        &pictures,
        kept_templates.parent(),
        accept,
    )?;

    for font in fonts {
        let ds = if font.is_dir() {
            std::fs::read_dir(font)?
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "designspace"))
                .unwrap_or_else(|| font.clone())
        } else {
            font.clone()
        };
        let styles = reply(&cmd!(sh, "{cli} --font {ds} font styles").read()?)?;
        let family = reply(&cmd!(sh, "{cli} --font {ds} font info").read()?)?["info"]["family"]
            .as_str()
            .unwrap_or("font")
            .to_lowercase()
            .replace(' ', "-");
        let tmp = tempfile::Builder::new()
            .prefix("loveletter-corpus-")
            .tempdir()?;
        let mut records: BTreeMap<String, Record> = BTreeMap::new();
        let sample = "Hamburgefonstiv Привет 永字八法";
        for row in styles["styles"].as_array().into_iter().flatten() {
            let Some(style) = row["name"].as_str() else {
                continue;
            };
            let picture = pictures.join(format!("{family}-{}.png", style.replace(' ', "-")));
            let record = gate(
                &sh,
                &cli,
                &ds,
                sample,
                Some(style),
                &tmp.path().join("release"),
                &picture,
            )
            .with_context(|| format!("{family} {style}"))?;
            records.insert(style.to_owned(), record);
        }
        let kept = root.join(KEPT_FONTS).join(format!("{family}.json"));
        // A local font is the owner's own: its pictures stay out of the
        // repository, and only their digests are kept.
        passes &= settle(&family, &kept, &records, &pictures, None, accept)?;
    }
    if !passes {
        bail!("the corpus moved; look at the pictures and accept them, or fix the change");
    }
    Ok(())
}

// Why not the CLI or the UI: no command or window runs xtask. A real corpus
// run takes every template through a release, so these tests compare records
// that they make by hand.
#[cfg(test)]
mod tests {
    use super::*;

    fn record(picture: &str) -> Record {
        Record {
            sample: "ab".into(),
            picture: picture.into(),
            characters: 2,
            glyphs: 3,
            findings: BTreeMap::new(),
        }
    }

    #[test]
    fn the_sample_shows_letters_where_a_template_has_them() {
        // Every glyph takes room and is drawn by the template, unless the
        // character is in `marks` (no room) or in `placed` (another glyph
        // placed whole).
        let of = |text: &str, marks: &str, placed: &str| -> String {
            let characters: Vec<Sampled> = text
                .chars()
                .map(|c| Sampled {
                    character: c.to_string(),
                    takes_room: !marks.contains(c),
                    own_drawing: !placed.contains(c),
                })
                .collect();
            sample_of(&characters)
        };
        // A cased script: its small letters, not the marks that come first.
        assert_eq!(
            of(" .,:;!?()\"0123ABCDEFGHIJKLabcdefghijkl", "", ""),
            "abcdefghij"
        );
        // A script without case: its letters.
        assert_eq!(
            of("、。一二三四五六七八九十百", "", ""),
            "一二三四五六七八九十"
        );
        // Too few letters: the characters as they come.
        assert_eq!(of("😀🔥⚡☀❤ab", "", ""), "😀🔥⚡☀❤ab");
        // The accents that sit on letters stay out where ten letters remain.
        assert_eq!(
            of(
                "\u{901}\u{902}\u{93c}कखगघङचछजझञ",
                "\u{901}\u{902}\u{93c}",
                ""
            ),
            "कखगघङचछजझञ"
        );
        // So do the letters that are another script's, placed whole.
        assert_eq!(of("аеорсбвгджзийклм", "", "аеорс"), "бвгджзийкл");
        // The real templates.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let real = |name: &str| template_sample(&root, name).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(real("latin-basic"), "abcdefghij");
        // The Cyrillic template's own letters, not the ones that it takes
        // whole from Latin (е о р с).
        let cyrillic = real("cyrillic-basic");
        assert!(
            cyrillic.contains('г') && cyrillic.contains('ж') && !cyrillic.contains('о'),
            "{cyrillic}"
        );
    }

    #[test]
    fn records_that_moved_came_or_went_are_named() {
        let kept: BTreeMap<String, Record> = [
            ("latin-basic".to_owned(), record("aa")),
            ("kana-basic".to_owned(), record("bb")),
            ("lao-basic".to_owned(), record("cc")),
        ]
        .into_iter()
        .collect();
        let now: BTreeMap<String, Record> = [
            ("latin-basic".to_owned(), record("aa")),
            ("kana-basic".to_owned(), record("b2")),
            ("thai-basic".to_owned(), record("dd")),
        ]
        .into_iter()
        .collect();
        let d = differences(&kept, &now);
        assert_eq!(d.moved, vec!["kana-basic".to_owned()]);
        assert_eq!(d.added, vec!["thai-basic".to_owned()]);
        assert_eq!(d.removed, vec!["lao-basic".to_owned()]);
        assert!(differences(&kept, &kept).is_empty());
    }

    #[test]
    fn an_accept_writes_the_pictures_that_the_folder_lacks_and_takes_away_the_rest() {
        let now: BTreeMap<String, Record> = [("a", "1"), ("b", "2"), ("c", "3")]
            .into_iter()
            .map(|(name, picture)| (name.to_owned(), record(picture)))
            .collect();
        // `a` is kept as it is, `b` is kept as an older picture, `c` is not
        // kept, and `d` is the picture of a template that is gone.
        let kept: BTreeMap<String, String> = [("a", "1"), ("b", "0"), ("d", "9")]
            .into_iter()
            .map(|(name, digest)| (name.to_owned(), digest.to_owned()))
            .collect();
        let (write, remove) = pictures_to_settle(&now, &kept);
        assert_eq!(write, ["b", "c"]);
        assert_eq!(remove, ["d"]);
        // A folder that holds every picture is left alone.
        let all: BTreeMap<String, String> = now
            .iter()
            .map(|(name, record)| (name.clone(), record.picture.clone()))
            .collect();
        assert_eq!(pictures_to_settle(&now, &all), (vec![], vec![]));
    }

    #[test]
    fn the_digest_is_the_same_for_the_same_bytes_and_differs_for_others() {
        assert_eq!(digest(b"abc"), digest(b"abc"));
        assert_ne!(digest(b"abc"), digest(b"abd"));
        assert_eq!(digest(b"abc").len(), 16);
    }
}
