//! Joined capitals, decided by legibility as well as by ink. A capital joins
//! the next letter when its way out meets the lowercase letters cleanly
//! (`loveletter_font::cursive`). But a clean join can still change how a word
//! reads: a joined О made "Олег" read as "Ouer", and a joined Г made "Глеб"
//! read as "Плеб". So loveletter sets each capital that joins by its shape in
//! words: a name and a frequent word of its script that begin with it. The
//! platform's recogniser reads each word with the capital joined. Where that
//! reading is wrong, it reads the word again with the capital standing apart.
//! A capital whose join alone causes a misreading stands apart, and the reply
//! says so (`joined, Глеб read as Плеб`).
//!
//! The reading is the slow part, so it is done only once. Each reading is
//! kept in the user's config directory, under what it depends on: the reader,
//! the language, the size, the text and a fingerprint of each glyph drawn. A
//! second `join on` reads nothing that it has read before. Only one reader
//! runs at a time, never two side by side. Where no recogniser is available,
//! or it fails, the capitals join by today's rule alone, and the reply says
//! so. So `join on` stays fast, and it never fails for want of a reader.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use loveletter_font::cursive::{CapitalTrial, Joining, Skipped};
use loveletter_font::{Font, Glyph, Op, Result, layout_text};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The size that the capitals' words are read at, the same size that
/// `font legibility` reads at.
const SIZE: u32 = crate::legibility::DEFAULT_SIZE;

/// The most readings kept. Past this number, the oldest half is dropped.
const KEPT_READINGS: usize = 20_000;

/// A name for each capital, Latin and Cyrillic. These are the words that a
/// capital most often starts, and the words that the misreadings were seen in
/// ("Олег", "Глеб").
const NAMES: &[&str] = &[
    "Anna",
    "Bella",
    "Clara",
    "David",
    "Emma",
    "Frank",
    "Greta",
    "Hugo",
    "Irene",
    "James",
    "Kate",
    "Lena",
    "Maria",
    "Nina",
    "Olga",
    "Paul",
    "Quinn",
    "Rosa",
    "Sara",
    "Tina",
    "Ulla",
    "Vera",
    "Walter",
    "Xavier",
    "Yvonne",
    "Zoe",
    "Анна",
    "Борис",
    "Вера",
    "Глеб",
    "Дарья",
    "Елена",
    "Ёжик",
    "Жанна",
    "Зоя",
    "Игорь",
    "Йод",
    "Кира",
    "Лена",
    "Мария",
    "Нина",
    "Олег",
    "Павел",
    "Роман",
    "Семён",
    "Тихон",
    "Ульяна",
    "Фёдор",
    "Харитон",
    "Цветана",
    "Чехов",
    "Шура",
    "Щукин",
    "Эмма",
    "Юрий",
    "Яков",
];

/// How one word read with its capital joined, and with the capital apart
/// where that was needed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CapitalWord {
    pub capital: String,
    pub word: String,
    /// What the reader read with the capital joined.
    pub joined: String,
    /// What it read with the capital standing apart. The word is only read
    /// this way where the joined word misread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<String>,
    /// `reads` means that the joined word reads as written. `misread_joined`
    /// means that it misreads only when joined, so the capital stands apart.
    /// `misread_apart_too` means that it misreads either way, so the join is
    /// not to blame.
    pub verdict: String,
}

/// How the capitals were judged in a run of `join on`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct CapitalReading {
    /// `legibility` means that the capitals were read in words, as well as
    /// judged by ink contact and join score. `ink` means that they were
    /// judged by ink contact and join score alone (no reader was available,
    /// or it failed).
    pub by: String,
    /// Every word read, grouped by capital.
    pub words: Vec<CapitalWord>,
    /// Readings made now.
    pub read_now: usize,
    /// Readings taken from earlier runs, kept under the glyphs that they show.
    pub from_earlier: usize,
    /// Why the capitals joined by ink alone, and what to do. Empty when
    /// they were read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// `font join on`, with each capital that joins by its shape read in words.
/// `tune_ways` works as in `join_on_tuned`. `redraw` works as `--redraw`, which
/// also draws again the forms that a person edited by hand. Capitals whose
/// join makes a word misread stand apart, with the reason in `skipped`.
/// `stop` cancels the reading; the run then joins by ink alone, and says so.
/// Without `force`, a font whose letters are not drawn to join is refused
/// before anything is drawn or read.
pub fn join_on_read(
    font: &Font,
    tune_ways: bool,
    redraw: bool,
    force: bool,
    stop: &dyn Fn() -> bool,
) -> Result<(Joining, CapitalReading)> {
    let Some(helper) = crate::legibility::reader() else {
        let joining =
            loveletter_font::cursive::join_on_judged(font, tune_ways, None, redraw, force)?;
        return Ok((joining, by_ink_alone(NO_READER.to_owned())));
    };
    let mut reading = CapitalReading::default();
    let mut failed: Option<String> = None;
    let mut judged = false;
    let joining = {
        let mut judge = |probe: &Font, trials: &[CapitalTrial]| -> Result<Vec<Skipped>> {
            judged = true;
            match judge_capitals(&helper, probe, trials, stop) {
                Ok((apart, r)) => {
                    reading = r;
                    Ok(apart)
                }
                Err(e) => {
                    failed = Some(match &e.hint {
                        Some(h) => format!("{} ({h})", e.message),
                        None => e.message.clone(),
                    });
                    Ok(Vec::new())
                }
            }
        };
        loveletter_font::cursive::join_on_judged(font, tune_ways, Some(&mut judge), redraw, force)?
    };
    if let Some(why) = failed {
        return Ok((
            joining,
            by_ink_alone(format!(
                "the capitals could not be read in words, so they joined by ink contact and join score alone: {why}"
            )),
        ));
    }
    // A run with nothing to draw judges no capital and starts no reader. Its
    // reply still says how the capitals would be read. A reader that is named
    // but not present here could not read them, so then the reply says that
    // they join by ink alone.
    if !judged && !helper.is_file() {
        return Ok((joining, by_ink_alone(NO_READER.to_owned())));
    }
    if reading.by.is_empty() {
        reading.by = "legibility".into();
    }
    Ok((joining, reading))
}

const NO_READER: &str = "no text recogniser is here, so the capitals joined by ink contact and \
                         join score alone, as before; with one (Apple Vision on macOS, Tesseract \
                         on Linux, Windows.Media.Ocr on Windows, or LOVELETTER_OCR) a capital \
                         whose join makes a word misread stands apart";

/// The letters that `joining` left apart because a word misread with them
/// joined. The apps name these on their last-change line. The letters left
/// apart by ink already stood apart before, and only `skipped` names them.
pub fn apart_by_reading(joining: &Joining, reading: &CapitalReading) -> Vec<Skipped> {
    joining
        .skipped
        .iter()
        .filter(|s| {
            reading
                .words
                .iter()
                .any(|w| w.capital == s.glyph && w.verdict == "misread_joined")
        })
        .cloned()
        .collect()
}

/// How the capitals were judged when the reading was left out
/// (`--no-legibility`): by ink alone, and why.
pub fn left_out() -> CapitalReading {
    by_ink_alone(
        "the reading was left out, so the capitals joined by ink contact and join score alone"
            .to_owned(),
    )
}

fn by_ink_alone(note: String) -> CapitalReading {
    CapitalReading {
        by: "ink".into(),
        note,
        ..CapitalReading::default()
    }
}

/// The words that a capital is tried in: its name, and the most frequent word
/// of its script that begins with it. Each word is one that the font can set.
fn words_for(font: &Font, capital: char) -> Vec<String> {
    let sets = |w: &str| layout_text(font, w).missing.is_empty();
    let mut words: Vec<String> = Vec::new();
    if let Some(name) = NAMES.iter().find(|n| n.starts_with(capital))
        && sets(name)
    {
        words.push((*name).to_owned());
    }
    let script = loveletter_font::score::script_of_char(capital);
    if let Some(list) = script.and_then(loveletter_font::words::frequent) {
        let lower: String = capital.to_lowercase().collect();
        let fits = |w: &str| {
            let n = w.chars().count();
            (4..=8).contains(&n)
                && w.chars()
                    .skip(1)
                    .all(|c| c.is_alphabetic() && c.is_lowercase())
        };
        let found = list
            .entries
            .iter()
            .map(|(w, _)| w)
            .find(|w| w.starts_with(capital) && fits(w) && !words.contains(w) && sets(w))
            .cloned()
            .or_else(|| {
                list.entries.iter().map(|(w, _)| w).find_map(|w| {
                    let rest = w.strip_prefix(lower.as_str())?;
                    let word = format!("{capital}{rest}");
                    (fits(&word) && !words.contains(&word) && sets(&word)).then_some(word)
                })
            });
        words.extend(found);
    }
    words
}

/// Judge `trials` in `probe` (the font as the run would join it). This
/// decides which capitals stand apart, and records how every word read.
fn judge_capitals(
    helper: &Path,
    probe: &Font,
    trials: &[CapitalTrial],
    stop: &dyn Fn() -> bool,
) -> Result<(Vec<Skipped>, CapitalReading)> {
    let mut kept = Readings::load();
    let reader_id = helper.display().to_string();
    let mut reading = CapitalReading {
        by: "legibility".into(),
        ..CapitalReading::default()
    };
    // Set each capital's words with the capital joined.
    let mut cases: Vec<(usize, String, String)> = Vec::new();
    for (i, t) in trials.iter().enumerate() {
        let Some(c) = probe
            .glyphs
            .get(&t.capital)
            .and_then(|g| g.unicodes.first().copied())
        else {
            continue;
        };
        for word in words_for(probe, c) {
            let language = loveletter_font::legibility::language_in(probe, &word).to_owned();
            cases.push((i, word, language));
        }
    }
    let joined = read_kept(
        helper,
        &reader_id,
        &mut kept,
        &mut reading,
        cases
            .iter()
            .map(|(_, w, l)| (probe, w.clone(), l.clone(), "joined"))
            .collect(),
        stop,
    )?;
    // Where the joined word misreads, read the same word with the capital
    // apart.
    let misread = |word: &str, read: &str| {
        !loveletter_font::legibility::judge(probe, &[(word.to_owned(), read.to_owned())], vec![])
            .misread
            .is_empty()
    };
    let mut apart_fonts: BTreeMap<usize, Font> = BTreeMap::new();
    for (k, (i, word, _)) in cases.iter().enumerate() {
        if misread(word, &joined[k]) && !apart_fonts.contains_key(i) {
            let mut apart = probe.clone();
            loveletter_font::apply(
                &mut apart,
                &Op::DeleteGlyph {
                    name: trials[*i].form.clone(),
                },
            )?;
            apart_fonts.insert(*i, apart);
        }
    }
    let second: Vec<usize> = (0..cases.len())
        .filter(|&k| misread(&cases[k].1, &joined[k]))
        .collect();
    let apart_read = read_kept(
        helper,
        &reader_id,
        &mut kept,
        &mut reading,
        second
            .iter()
            .filter_map(|&k| {
                let (i, w, l) = &cases[k];
                Some((apart_fonts.get(i)?, w.clone(), l.clone(), "apart"))
            })
            .collect(),
        stop,
    )?;
    kept.save();
    let mut apart_of: BTreeMap<usize, String> = BTreeMap::new();
    for (k, read) in second.iter().zip(apart_read) {
        apart_of.insert(*k, read);
    }
    let mut out: Vec<Skipped> = Vec::new();
    for (k, (i, word, _)) in cases.iter().enumerate() {
        let t = &trials[*i];
        let apart = apart_of.get(&k).cloned();
        let verdict = match &apart {
            None => "reads",
            Some(a) if misread(word, a) => "misread_apart_too",
            Some(_) => "misread_joined",
        };
        if verdict == "misread_joined" && !out.iter().any(|s| s.glyph == t.capital) {
            out.push(Skipped {
                glyph: t.capital.clone(),
                reason: format!(
                    "{}{word} read as {}, so it stands apart (`glyph join {} on` joins it anyway)",
                    loveletter_font::cursive::READ_JOINED,
                    joined[k],
                    t.capital
                ),
            });
        }
        reading.words.push(CapitalWord {
            capital: t.capital.clone(),
            word: word.clone(),
            joined: joined[k].clone(),
            apart,
            verdict: verdict.to_owned(),
        });
    }
    Ok((out, reading))
}

/// Read every text. Take what earlier runs read, and read the rest now, one
/// reader at a time.
fn read_kept(
    helper: &Path,
    reader_id: &str,
    kept: &mut Readings,
    reading: &mut CapitalReading,
    texts: Vec<(&Font, String, String, &str)>,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<String>> {
    let keys: Vec<String> = texts
        .iter()
        .map(|(f, w, l, _)| key(reader_id, f, w, l))
        .collect();
    let mut out: Vec<Option<String>> = keys.iter().map(|k| kept.get(k)).collect();
    reading.from_earlier += out.iter().filter(|r| r.is_some()).count();
    let missing: Vec<usize> = (0..texts.len()).filter(|&i| out[i].is_none()).collect();
    if !missing.is_empty() {
        let asked: Vec<(&Font, String, String, String)> = missing
            .iter()
            .map(|&i| {
                let (f, w, l, label) = &texts[i];
                (*f, w.clone(), l.clone(), (*label).to_owned())
            })
            .collect();
        let read = crate::legibility::read_texts(helper, &asked, SIZE, stop)?;
        reading.read_now += read.len();
        for (i, r) in missing.into_iter().zip(read) {
            kept.put(keys[i].clone(), r.clone());
            out[i] = Some(r);
        }
    }
    Ok(out.into_iter().map(Option::unwrap_or_default).collect())
}

/// FNV-1a, 64 bits: a fingerprint, not a lock.
fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= u64::from(*b);
        *h = h.wrapping_mul(0x0100_0000_01b3);
    }
}

/// A glyph's fingerprint, including the glyphs that it places.
fn glyph_print(font: &Font, glyph: &Glyph, h: &mut u64, depth: usize) {
    fnv(
        h,
        serde_json::to_string(glyph).unwrap_or_default().as_bytes(),
    );
    if depth < 4 {
        for c in &glyph.components {
            if let Some(base) = font.glyphs.get(&c.base) {
                glyph_print(font, base, h, depth + 1);
            }
        }
    }
}

/// What a reading depends on: the reader, the language, the size, the
/// text, and each glyph drawn, at the place where it is drawn.
fn key(reader: &str, font: &Font, text: &str, language: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in [
        reader,
        language,
        text,
        &SIZE.to_string(),
        &font.metrics.upm.to_string(),
    ] {
        fnv(&mut h, part.as_bytes());
        fnv(&mut h, &[0]);
    }
    for g in layout_text(font, text).glyphs {
        fnv(&mut h, format!("{:.2},{:.2}", g.x, g.y).as_bytes());
        if let Some(glyph) = g.glyph.as_deref().and_then(|n| font.glyphs.get(n)) {
            glyph_print(font, glyph, &mut h, 0);
        }
    }
    format!("{h:016x}")
}

/// The readings kept from earlier runs, in the user's config directory.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Readings {
    readings: BTreeMap<String, String>,
    #[serde(skip)]
    changed: bool,
}

impl Readings {
    fn file() -> PathBuf {
        loveletter_font::recent::config_dir().join("capital-readings.json")
    }

    /// The readings kept. There are none when the file is missing or
    /// unreadable, because the file is a convenience, never a reason to fail.
    fn load() -> Readings {
        std::fs::read(Self::file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn get(&self, key: &str) -> Option<String> {
        self.readings.get(key).cloned()
    }

    fn put(&mut self, key: String, read: String) {
        if self.readings.len() >= KEPT_READINGS {
            let half: Vec<String> = self
                .readings
                .keys()
                .take(KEPT_READINGS / 2)
                .cloned()
                .collect();
            for k in half {
                self.readings.remove(&k);
            }
        }
        self.readings.insert(key, read);
        self.changed = true;
    }

    /// Keep them for the next run. A failed write costs only a reading.
    fn save(&self) {
        if !self.changed {
            return;
        }
        let path = Self::file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string(self) {
            let _ = std::fs::write(&path, text);
        }
    }
}
