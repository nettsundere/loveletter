//! Legibility, measured by reading the font back. The test words, and every
//! letter that the font draws on its own, are set in the font at a size in
//! pixels and drawn. The platform's text recogniser reads the pictures, and
//! the results are scored. `loveletter_font::legibility` chooses the words
//! and scores what was read. This module draws the pictures and runs the
//! recogniser. The recogniser runs as a separate process (`loveletter-ocr`)
//! because it is platform code. The CLI and both apps measure legibility
//! through this module, so they report the same score.
//!
//! One reader process reads many pictures, so the recogniser loads once.
//! Each process reads one language. After a warm-up (`--warm`), only one
//! process runs at a time. Every process is watched: a reader that stops
//! responding (Apple Vision while the screen is locked) is ended and
//! reported, never waited on. A reader that waits for another reading's turn
//! on the machine is not on the clock. A picture that this machine has read
//! before is not read again. Its reading is stored (`readings`), keyed by
//! its pixels, its language and the reader, and only pictures that were
//! never read go to the reader.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use loveletter_font::legibility::{
    ContextWord, GlyphLegibility, Legibility, NotReadable, TestWord, Unset, character_lines,
    character_lines_in_rounds, context_words, judge_characters, judge_characters_by_majority,
    judge_glyph, judge_in_context, judge_with, set_aside_blind_spots, test_words, words_with_glyph,
};
use loveletter_font::progress::{self, Progress};
use loveletter_font::{
    AlternateFeature, BackgroundTask, Error, ErrorCode, Font, LaidOutGlyph, Layout, Polled, Result,
    Typesetter, layout_text,
};
use loveletter_render::{Scene, SceneOptions, rasterize_scaled, scene_bounds, text_scene};

use crate::readings::Readings;

/// The platform's reader program, if this build has one. The search order
/// is: an explicit path (`LOVELETTER_OCR`), then beside the running binary
/// (where a workspace build puts it), then the PATH.
pub fn reader() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("LOVELETTER_OCR") {
        return Some(PathBuf::from(path));
    }
    // On Windows the file is `loveletter-ocr.exe`.
    let name = format!("loveletter-ocr{}", std::env::consts::EXE_SUFFIX);
    if let Ok(exe) = std::env::current_exe() {
        let beside = exe.with_file_name(&name);
        if beside.is_file() {
            return Some(beside);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(&name))
        .find(|candidate| candidate.is_file())
}

/// The size that text is drawn at when none is given, in pixels per em. It
/// is a comfortable reading size on a screen, and small enough that a shape
/// that is legible only when large shows up as misread.
pub const DEFAULT_SIZE: u32 = 24;

/// Sizes below this are drawn at several pixel phases. At a small size, the
/// recogniser reads the same outline differently when it is shifted by a
/// third of a pixel. With one phase, a font's score would depend on where
/// its lines happen to fall.
const PHASED_BELOW: u32 = 24;

/// How long a reader may go without reading a picture when no other limit
/// is given (`LOVELETTER_OCR_TIMEOUT`, in seconds). This matches the default
/// wait of `loveletter-ocr`.
const DEFAULT_TIMEOUT: f64 = 120.0;

/// The message for when a recogniser is needed and none is available: what
/// happened, and what to do.
const NEEDS_READER: &str = "Legibility is read by the platform's text recogniser: Apple Vision on \
                            macOS, Tesseract on Linux (`apt install tesseract-ocr \
                            tesseract-ocr-rus tesseract-ocr-chi-sim tesseract-ocr-jpn \
                            tesseract-ocr-kor`), Windows.Media.Ocr on Windows (adding a \
                            language in Settings adds its recogniser). Build the reader with \
                            `cargo build -p loveletter-ocr`, or set LOVELETTER_OCR to its path.";

/// The message for when the reader stopped responding: what to do.
const NO_ANSWER: &str = "Run again when the machine is free (on a Mac, with its screen \
                         unlocked); LOVELETTER_OCR_TIMEOUT gives the reader more seconds.";

/// The first reading of a run gets this many times the usual time limit, as
/// the reader itself allows. Apple Vision prepares its text model for the
/// Mac once, on the first reading, and that takes minutes. A reading that is
/// ended before the preparation finishes makes the next one start it over.
const WARM_UP_FACTOR: u32 = 5;

/// The message for when the reading was cancelled while the recogniser may
/// have been preparing: what that costs.
const STARTS_OVER: &str = "A reading ended while the recogniser was preparing its text model \
                           makes the next one start the preparation over.";

/// How to read: at what size, in what languages, and beside what font.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadOptions {
    /// Pixels per em; [`DEFAULT_SIZE`] when `None`.
    pub size: Option<u32>,
    /// The languages to read every picture in (BCP 47 tags); `None` reads
    /// each picture in its script's own language (`zh-Hans` for Han, `ru-RU`
    /// for Cyrillic).
    pub languages: Option<Vec<String>>,
    /// A built font (.ttf, .otf, .ttc) to read the same way, for comparison.
    pub against: Option<PathBuf>,
    /// Features to set the text with (`ss01`, `salt`…), in both fonts:
    /// their alternates are drawn and read in place of the default forms.
    pub features: Vec<AlternateFeature>,
    /// Read every character on its own, not a sample of
    /// [`loveletter_font::legibility::MOST_CHARACTERS`]. This takes about 45
    /// minutes for 21,000 characters on a Mac.
    pub all_characters: bool,
    /// Scripts to leave out of the reading, both words and characters
    /// (`cyrillic`, `han`), as `script_of_char` names them.
    pub skip_scripts: Vec<String>,
    /// Read only these characters alone (each one the font draws), all of
    /// them, instead of every character or a sample. A change to one part
    /// is then read on the characters that hold it, in seconds.
    pub only: Option<Vec<char>>,
    /// Read every character this many times, each time on lines in another
    /// order, and count it misread only when most of its readings are
    /// wrong. A reader takes a character partly by its neighbours, so one
    /// reading flips with the line; 0 and 1 read once.
    pub rounds: usize,
}

/// Set the test words (the built-in ones and `extra`) and every letter of
/// the font on its own, and score how well the recogniser reads them.
pub fn read_back(font: &Font, extra: &[String]) -> Result<Legibility> {
    read_back_with(font, extra, &ReadOptions::default())
}

/// [`read_back`] at a given size, in given languages, or beside a reference
/// font.
pub fn read_back_with(font: &Font, extra: &[String], opts: &ReadOptions) -> Result<Legibility> {
    read_back_unless(font, extra, opts, &AtomicBool::new(false))
}

/// One font's part of the reading: what it sets, and where the readings of
/// its pictures go.
struct Plan {
    words: Vec<TestWord>,
    not_set: Vec<Unset>,
    lines: Vec<TestWord>,
    left_out: usize,
}

/// What a picture shows: its text, whether that is a line of characters
/// read alone (set apart), and the pixel phase that it is drawn at.
struct Shows {
    text: String,
    alone: bool,
    phase: (f64, f64),
}

/// One picture to read: its file, its language, and the font that it
/// belongs to.
struct Picture {
    path: PathBuf,
    language: String,
    font: usize,
    /// A test word (its index), or a line of characters read alone.
    word: Option<usize>,
    line: Option<usize>,
}

/// [`read_back_with`], abandoned as soon as `stop` is set. No reader starts
/// after that, and the running ones are ended. So a window that closes, or an
/// app that quits, leaves no recogniser working for no one.
pub fn read_back_unless(
    font: &Font,
    extra: &[String],
    opts: &ReadOptions,
    stop: &AtomicBool,
) -> Result<Legibility> {
    if let Some(unknown) = opts
        .skip_scripts
        .iter()
        .find(|s| !loveletter_font::score::SCRIPTS.contains(&s.as_str()))
    {
        return Err(Error::new(
            ErrorCode::Usage,
            format!("`{unknown}` is not a script the reader knows"),
        )
        .with_hint(format!(
            "Name scripts as these: {}.",
            loveletter_font::score::SCRIPTS.join(", ")
        )));
    }
    let helper = reader().ok_or_else(|| {
        Error::new(
            ErrorCode::Io,
            "no text recogniser is available: the letter reader `loveletter-ocr` is not here",
        )
        .with_hint(NEEDS_READER)
    })?;
    let size = opts.size.unwrap_or(DEFAULT_SIZE);
    if !(6..=400).contains(&size) {
        return Err(Error::new(
            ErrorCode::Usage,
            format!("{size} px is not a size text is read at"),
        )
        .with_hint("Give --size between 6 and 400 pixels per em, such as 16 or 24."));
    }
    let features = &opts.features;
    switches_something(font, features)?;
    let (mut words, not_set) = test_words(font, extra);
    // Leaving out a script also leaves out its words, and so its characters,
    // because the characters are read for the scripts that the words are
    // written in.
    words.retain(|w| {
        !w.text
            .chars()
            .filter_map(loveletter_font::score::script_of_char)
            .any(|s| opts.skip_scripts.iter().any(|k| k == s))
    });
    // A recogniser with no model for a language reads its text as another
    // language and does not say so: Apple Vision reads Greek as Cyrillic.
    // Such words, and so their characters, are left out, and the reply names
    // their script.
    let language_of = |w: &TestWord| match &opts.languages {
        Some(forced) => forced.join(","),
        None => w.language.clone(),
    };
    let mut asked: Vec<String> = words
        .iter()
        .flat_map(|w| {
            language_of(w)
                .split(',')
                .map(|l| l.trim().to_owned())
                .collect::<Vec<_>>()
        })
        .collect();
    asked.sort();
    asked.dedup();
    let readable = can_read(&helper, &asked);
    let mut not_readable: Vec<NotReadable> = Vec::new();
    words.retain(|w| {
        let language = language_of(w);
        if language
            .split(',')
            .any(|l| readable.contains(&l.trim().to_owned()))
        {
            return true;
        }
        if let Some(script) = w
            .text
            .chars()
            .find_map(loveletter_font::score::script_of_char)
        {
            not_readable.push(NotReadable {
                script: script.to_owned(),
                language,
            });
        }
        false
    });
    not_readable.sort();
    not_readable.dedup();
    if words.is_empty() && !not_readable.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "the text recogniser here cannot read {}, the language of every test word",
                not_readable
                    .iter()
                    .map(|n| n.language.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
        .with_hint(
            "Read the font where the recogniser knows the language (Tesseract on Linux reads \
             Greek; on Windows, adding the language in Settings adds its recogniser), or give \
             words in another script with --words.",
        ));
    }
    if words.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font cannot set any test word yet: it lacks letters every word needs",
        )
        .with_hint(
            "Draw the lowercase letters first, or give words the font can set with --words.",
        ));
    }
    let most = if opts.all_characters || opts.only.is_some() {
        usize::MAX
    } else {
        loveletter_font::legibility::MOST_CHARACTERS
    };
    let setter = Typesetter::with_features(font, features, None);
    let rounds = opts.rounds.max(1);
    let (mut lines, left_out) = character_lines_in_rounds(font, &words, most, rounds, |chars| {
        let chars: Vec<char> = match &opts.only {
            Some(only) => chars.iter().copied().filter(|c| only.contains(c)).collect(),
            None => chars.to_vec(),
        };
        let chars = chars.as_slice();
        let inked = in_parallel(chars, |c| has_ink(font, &setter, *c));
        chars
            .iter()
            .zip(inked)
            .filter_map(|(c, ink)| ink.then_some(*c))
            .collect()
    });
    if let Some(languages) = &opts.languages {
        let languages = languages.join(",");
        for w in words.iter_mut().chain(lines.iter_mut()) {
            w.language.clone_from(&languages);
        }
    }
    let ours = Plan {
        words,
        not_set,
        lines,
        left_out,
    };
    let reference = match &opts.against {
        Some(path) => Some(reference_plan(path, &ours, features)?),
        None => None,
    };

    let dir = tempfile::tempdir().map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot make a folder for the test pictures: {e}"),
        )
    })?;
    let fonts: Vec<(&Font, &Plan)> = std::iter::once((font, &ours))
        .chain(reference.as_ref().map(|(f, p, _)| (f, p)))
        .collect();
    let mut pictures: Vec<Picture> = Vec::new();
    let mut shows: Vec<Shows> = Vec::new();
    for (k, (_, plan)) in fonts.iter().enumerate() {
        // Running text scores near its best at any phase, so a word is drawn
        // once. The phase changes the result for characters read alone, so
        // they are drawn at every phase. A Han word of two characters is
        // read like characters alone: at text size the recogniser reads 中国
        // or nothing on a pixel of weight, so it is drawn at every phase too,
        // and it counts as read when any phase reads it.
        for (i, word) in plan.words.iter().enumerate() {
            let phases = if word.language.starts_with("zh") {
                phases(size)
            } else {
                vec![(0.0, 0.0)]
            };
            let phased = phases.len() > 1;
            for (p, phase) in phases.into_iter().enumerate() {
                // A word drawn once keeps its plain name; a reader that a
                // test scripts tells the pictures apart by their names.
                let file = if phased {
                    format!("f{k}-w{i}-p{p}-{}.png", named(&word.text))
                } else {
                    format!("f{k}-w{i}-{}.png", named(&word.text))
                };
                pictures.push(Picture {
                    path: dir.path().join(file),
                    language: word.language.clone(),
                    font: k,
                    word: Some(i),
                    line: None,
                });
                shows.push(Shows {
                    text: word.text.clone(),
                    alone: false,
                    phase,
                });
            }
        }
        for (i, line) in plan.lines.iter().enumerate() {
            for (p, phase) in phases(size).iter().enumerate() {
                pictures.push(Picture {
                    path: dir
                        .path()
                        .join(format!("f{k}-c{i}-p{p}-{}.png", named(&line.text))),
                    language: line.language.clone(),
                    font: k,
                    word: None,
                    line: Some(i),
                });
                shows.push(Shows {
                    text: line.text.clone(),
                    alone: true,
                    phase: *phase,
                });
            }
        }
    }
    // The font is read once per font for all the pictures: reading it
    // scans every glyph, and a line of characters read alone sets each
    // character on its own.
    let setters: Vec<Typesetter> = fonts
        .iter()
        .map(|(f, _)| Typesetter::with_features(f, features, None))
        .collect();
    let jobs: Vec<(&Picture, &Shows)> = pictures.iter().zip(&shows).collect();
    let drawn = in_parallel(&jobs, |(picture, shows)| {
        if stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        let f = fonts[picture.font].0;
        let setter = &setters[picture.font];
        let layout = if shows.alone {
            spaced(f, setter, &shows.text)
        } else {
            setter.layout(&shows.text)
        };
        draw(f, &layout, size, shows.phase, &picture.path)
    });
    drawn.into_iter().collect::<Result<Vec<()>>>()?;

    let read = read_pictures(&helper, &pictures, &|| stop.load(Ordering::Relaxed))?;

    let mut judged = Vec::new();
    for (k, (f, plan)) in fonts.iter().enumerate() {
        let mut word_readings: Vec<(String, String)> = Vec::new();
        let mut line_readings = Vec::new();
        // A word drawn at several phases keeps one reading: the one that
        // reads it, else the first.
        let mut read_as: Vec<Option<usize>> = vec![None; plan.words.len()];
        for (picture, text) in pictures.iter().zip(&read) {
            if picture.font != k {
                continue;
            }
            if let Some(i) = picture.word {
                let word = &plan.words[i].text;
                match read_as[i] {
                    None => {
                        read_as[i] = Some(word_readings.len());
                        word_readings.push((word.clone(), text.clone()));
                    }
                    Some(at) if word_readings[at].1 != *word && text == word => {
                        word_readings[at].1 = text.clone();
                    }
                    Some(_) => {}
                }
            }
            if let Some(i) = picture.line {
                line_readings.push((plan.lines[i].text.clone(), text.clone()));
            }
        }
        let (characters, confusables) = if rounds > 1 {
            judge_characters_by_majority(f, &line_readings, plan.left_out)
        } else {
            judge_characters(f, &line_readings, plan.left_out)
        };
        judged.push((word_readings, characters, confusables));
    }
    // The characters misread alone, read once more inside words of their
    // script, in one more batch for both fonts.
    let contexts: Vec<Vec<ContextWord>> = fonts
        .iter()
        .zip(&setters)
        .zip(&judged)
        .map(|(((f, plan), setter), (_, characters, _))| {
            context_words(&plan.lines, characters)
                .into_iter()
                .filter(|c| drawn_alike(f, setter, c))
                .collect()
        })
        .collect();
    let mut context_pictures: Vec<(Picture, ContextWord, (f64, f64))> = Vec::new();
    for (k, words) in contexts.iter().enumerate() {
        for (i, word) in words.iter().enumerate() {
            for (p, phase) in phases(size).iter().enumerate() {
                context_pictures.push((
                    Picture {
                        path: dir
                            .path()
                            .join(format!("f{k}-x{i}-p{p}-{}.png", named(&word.word.text))),
                        language: word.word.language.clone(),
                        font: k,
                        word: None,
                        line: None,
                    },
                    word.clone(),
                    *phase,
                ));
            }
        }
    }
    let drawn = in_parallel(&context_pictures, |(picture, word, phase)| {
        if stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        let f = fonts[picture.font].0;
        let layout = setters[picture.font].layout(&word.word.text);
        draw(f, &layout, size, *phase, &picture.path)
    });
    drawn.into_iter().collect::<Result<Vec<()>>>()?;
    let context_only: Vec<Picture> = context_pictures
        .iter()
        .map(|(p, _, _)| Picture {
            path: p.path.clone(),
            language: p.language.clone(),
            font: p.font,
            word: None,
            line: None,
        })
        .collect();
    let read_in_context = read_pictures(&helper, &context_only, &|| stop.load(Ordering::Relaxed))?;

    let mut judged: Vec<_> = judged
        .into_iter()
        .enumerate()
        .map(|(k, (word_readings, mut characters, confusables))| {
            let readings: Vec<(ContextWord, String)> = context_pictures
                .iter()
                .zip(&read_in_context)
                .filter(|((p, _, _), _)| p.font == k)
                .map(|((_, word, _), text)| (word.clone(), text.clone()))
                .collect();
            judge_in_context(&mut characters, &readings);
            (word_readings, characters, confusables)
        })
        .collect();
    // A character that the reader misreads in our font and in the system's
    // own font for its script as well is the reader's blind spot. The
    // `--against` font is not the check: it may be an earlier version of
    // this font, and a flaw that both share would hide.
    let mut misread: Vec<char> = judged
        .iter()
        .flat_map(|(_, characters, _)| characters.misread.iter().map(|m| m.character))
        .collect();
    misread.sort_unstable();
    misread.dedup();
    let blind = blind_spots(
        &helper,
        &ours,
        &misread,
        size,
        features,
        dir.path(),
        &|| stop.load(Ordering::Relaxed),
    )?;
    for (_, characters, _) in &mut judged {
        set_aside_blind_spots(characters, &blind);
    }

    let mut measured: Vec<Legibility> = Vec::new();
    for ((f, plan), (word_readings, characters, confusables)) in fonts.iter().zip(judged) {
        let mut l = judge_with(f, &word_readings, plan.not_set.clone(), features)
            .with_characters(characters, confusables);
        l.size = size;
        let mut languages: Vec<String> = plan
            .words
            .iter()
            .chain(&plan.lines)
            .flat_map(|w| w.language.split(',').map(|l| l.trim().to_owned()))
            .collect();
        languages.sort();
        languages.dedup();
        l.languages = languages;
        measured.push(l);
    }
    let mut theirs = measured.split_off(1).into_iter().next();
    let mut l = measured.remove(0);
    if !not_readable.is_empty() {
        let scripts: Vec<&str> = not_readable.iter().map(|n| n.script.as_str()).collect();
        l.next_step = format!(
            "{} The text recogniser here cannot read {} text, so those letters were left \
             out of the score.",
            l.next_step,
            scripts.join(" or ")
        );
    }
    if let Some(t) = theirs.as_mut() {
        t.not_readable.clone_from(&not_readable);
    }
    l.not_readable = not_readable;
    if let (Some(t), Some((_, _, name))) = (theirs.as_mut(), reference.as_ref()) {
        t.font.clone_from(name);
        l.next_step = compare(&l, t);
    }
    l.against = theirs.map(Box::new);
    Ok(l)
}

/// The system fonts that a character of `script` is checked against, by
/// file name, the first one found on the machine first. They are the faces
/// that the platform sets its text in, so the reader has learnt from text
/// set in them: macOS's first, then Linux's, then Windows' (whose files
/// have names in lower case).
fn check_font_names(script: Option<&str>) -> &'static [&'static str] {
    match script {
        Some("han") => &[
            "Hiragino Sans GB.ttc",
            "NotoSansCJK-Regular.ttc",
            "NotoSansCJKsc-Regular.otf",
            "msyh.ttc",
        ],
        Some("kana") => &[
            "ヒラギノ角ゴシック W3.ttc",
            "NotoSansCJK-Regular.ttc",
            "NotoSansCJKjp-Regular.otf",
            "YuGothR.ttc",
        ],
        Some("hangul") => &[
            "AppleSDGothicNeo.ttc",
            "NotoSansCJK-Regular.ttc",
            "malgun.ttf",
        ],
        _ => &[
            "Helvetica.ttc",
            "Arial.ttf",
            "DejaVuSans.ttf",
            "NotoSans-Regular.ttf",
            "segoeui.ttf",
            "arial.ttf",
        ],
    }
}

/// Which of `misread` the reader also misreads in a system font for its
/// script (see [`check_font_names`]). Each character is read there the way
/// it was read in our font: in its line of characters read alone, and then
/// in a word of its script when it is misread alone. A character that no
/// system font on the machine draws is not checked, and stays misread.
#[allow(clippy::too_many_arguments)]
fn blind_spots(
    helper: &Path,
    ours: &Plan,
    misread: &[char],
    size: u32,
    features: &[AlternateFeature],
    dir: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<char>> {
    if misread.is_empty() {
        return Ok(Vec::new());
    }
    let installed = crate::kern_reference::list_fonts(&crate::kern_reference::system_font_dirs());
    let find = |name: &str| {
        installed
            .iter()
            .find(|p| p.file_name().is_some_and(|n| n == name))
    };
    let wanted = misread_and_lines(ours, misread);
    // Every check font that some misread character's script names, read
    // once, and set once.
    let mut paths: Vec<&PathBuf> = Vec::new();
    for &c in misread {
        let script = loveletter_font::score::script_of_char(c);
        for path in check_font_names(script).iter().filter_map(|n| find(n)) {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    let checks: Vec<(&PathBuf, Font)> = paths
        .into_iter()
        .filter_map(|path| {
            let ttf = std::fs::read(path).ok()?;
            Some((path, crate::reference_font(&ttf, Some(&wanted)).ok()?))
        })
        .collect();
    let setters: Vec<Typesetter> = checks
        .iter()
        .map(|(_, f)| Typesetter::with_features(f, features, None))
        .collect();
    // Each character goes to the first check font of its script that draws it.
    let mut groups: Vec<(usize, Vec<char>)> = Vec::new();
    for &c in misread {
        let script = loveletter_font::score::script_of_char(c);
        let first = check_font_names(script).iter().find_map(|name| {
            let i = checks
                .iter()
                .position(|(p, _)| p.file_name().is_some_and(|n| n == *name))?;
            has_ink(&checks[i].1, &setters[i], c).then_some(i)
        });
        let Some(i) = first else {
            continue;
        };
        match groups.iter_mut().find(|(g, _)| *g == i) {
            Some((_, chars)) => chars.push(c),
            None => groups.push((i, vec![c])),
        }
    }
    let mut blind = Vec::new();
    for (g, (i, chars)) in groups.iter().enumerate() {
        let (check, setter) = (&checks[*i].1, &setters[*i]);
        let k = 2 + g;
        // The lines that hold these characters, as the check font draws them.
        let lines: Vec<TestWord> = ours
            .lines
            .iter()
            .filter(|l| l.text.chars().any(|c| chars.contains(&c)))
            .map(|l| TestWord {
                text: l
                    .text
                    .chars()
                    .filter(|c| has_ink(check, setter, *c))
                    .collect(),
                language: l.language.clone(),
            })
            .filter(|l| !l.text.is_empty())
            .collect();
        let mut pictures = Vec::new();
        let mut shown = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            for (p, phase) in phases(size).iter().enumerate() {
                pictures.push(Picture {
                    path: dir.join(format!("f{k}-c{i}-p{p}-{}.png", named(&line.text))),
                    language: line.language.clone(),
                    font: k,
                    word: None,
                    line: Some(i),
                });
                shown.push(*phase);
            }
        }
        let jobs: Vec<(&Picture, &(f64, f64))> = pictures.iter().zip(&shown).collect();
        in_parallel(&jobs, |(picture, phase)| {
            let line = &lines[picture.line.unwrap_or_default()];
            draw(
                check,
                &spaced(check, setter, &line.text),
                size,
                **phase,
                &picture.path,
            )
        })
        .into_iter()
        .collect::<Result<Vec<()>>>()?;
        let read = read_pictures(helper, &pictures, stop)?;
        let line_readings: Vec<(String, String)> = pictures
            .iter()
            .zip(read)
            .map(|(p, text)| (lines[p.line.unwrap_or_default()].text.clone(), text))
            .collect();
        let (mut reading, _) = judge_characters(check, &line_readings, 0);
        let words: Vec<ContextWord> = context_words(&lines, &reading)
            .into_iter()
            .filter(|w| chars.contains(&w.character) && drawn_alike(check, setter, w))
            .collect();
        let mut word_pictures = Vec::new();
        let mut word_of = Vec::new();
        for (i, word) in words.iter().enumerate() {
            for (p, phase) in phases(size).iter().enumerate() {
                word_pictures.push(Picture {
                    path: dir.join(format!("f{k}-x{i}-p{p}-{}.png", named(&word.word.text))),
                    language: word.word.language.clone(),
                    font: k,
                    word: None,
                    line: None,
                });
                word_of.push((word, *phase));
            }
        }
        let jobs: Vec<usize> = (0..word_pictures.len()).collect();
        in_parallel(&jobs, |&i| {
            let (word, phase) = word_of[i];
            let layout = setter.layout(&word.word.text);
            draw(check, &layout, size, phase, &word_pictures[i].path)
        })
        .into_iter()
        .collect::<Result<Vec<()>>>()?;
        let read = read_pictures(helper, &word_pictures, stop)?;
        let readings: Vec<(ContextWord, String)> = word_of
            .iter()
            .zip(read)
            .map(|((word, _), text)| ((*word).clone(), text))
            .collect();
        judge_in_context(&mut reading, &readings);
        blind.extend(
            chars
                .iter()
                .filter(|c| reading.misread.iter().any(|m| m.character == **c)),
        );
    }
    Ok(blind)
}

/// The characters that a check font is loaded with: every character of the
/// lines that hold `misread`, so a context word finds its neighbours.
fn misread_and_lines(ours: &Plan, misread: &[char]) -> Vec<char> {
    let mut chars: Vec<char> = ours
        .lines
        .iter()
        .filter(|l| l.text.chars().any(|c| misread.contains(&c)))
        .flat_map(|l| l.text.chars())
        .chain([' '])
        .collect();
    chars.sort_unstable();
    chars.dedup();
    chars
}

/// How legible one glyph is, for `glyph review`. It reads the test words that
/// set the glyph and the line of characters read alone that holds it. They
/// are drawn exactly as [`read_back`] draws them. Because the pictures are
/// the same, a reading that either function made is stored for the other,
/// and an unchanged glyph asks the reader for nothing. The result is scored
/// for that glyph alone. Where nothing can be read (no reader here, the
/// screen locked, no test word sets the glyph), the verdict reports that
/// instead of failing. The review never fails for lack of a reader.
pub fn read_glyph(font: &Font, glyph: &str) -> GlyphLegibility {
    read_glyph_unless(font, glyph, &AtomicBool::new(false))
}

/// [`read_glyph`], abandoned as soon as `stop` is set (the editor moved to
/// another glyph, or closed). The running reader ends, and the verdict
/// reports that the reading was cancelled.
pub fn read_glyph_unless(font: &Font, glyph: &str, stop: &AtomicBool) -> GlyphLegibility {
    match read_glyph_or_why(font, glyph, stop) {
        Ok(l) => l,
        Err(e) => GlyphLegibility::skipped(glyph, e.message, e.hint),
    }
}

fn read_glyph_or_why(font: &Font, glyph: &str, stop: &AtomicBool) -> Result<GlyphLegibility> {
    // Check this first: without a reader, nothing is worth drawing.
    let helper = reader().filter(|r| r.is_file()).ok_or_else(|| {
        Error::new(
            ErrorCode::Io,
            "no text recogniser is available: the letter reader `loveletter-ocr` is not here",
        )
        .with_hint(NEEDS_READER)
    })?;
    use loveletter_font::timing::timed;
    let (all_words, _) = timed("glyph legibility: test words", || test_words(font, &[]));
    let words = timed("glyph legibility: words with the glyph", || {
        words_with_glyph(font, glyph, &all_words)
    });
    let chars: Vec<char> = font
        .glyphs
        .get(glyph)
        .map(|g| g.unicodes.clone())
        .unwrap_or_default();
    let setter = Typesetter::with_features(font, &[], None);
    let (lines, _) = timed("glyph legibility: character lines", || {
        character_lines(
            font,
            &all_words,
            loveletter_font::legibility::MOST_CHARACTERS,
            |cs| {
                let inked = in_parallel(cs, |c| has_ink(font, &setter, *c));
                cs.iter()
                    .zip(inked)
                    .filter_map(|(c, ink)| ink.then_some(*c))
                    .collect()
            },
        )
    });
    let lines: Vec<TestWord> = lines
        .into_iter()
        .filter(|l| l.text.chars().any(|c| chars.contains(&c)))
        .collect();
    if words.is_empty() && lines.is_empty() {
        return Ok(GlyphLegibility::skipped(
            glyph,
            format!(
                "no test word sets `{glyph}` and it is no letter read alone, so there is nothing \
                 to read it in"
            ),
            Some("font legibility --words '<a word with it>' reads it in words of your own".into()),
        ));
    }
    let size = DEFAULT_SIZE;
    let dir = tempfile::tempdir().map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot make a folder for the test pictures: {e}"),
        )
    })?;
    let mut pictures: Vec<Picture> = Vec::new();
    let mut jobs: Vec<Shows> = Vec::new();
    for (i, word) in words.iter().enumerate() {
        pictures.push(Picture {
            path: dir.path().join(format!("w{i}-{}.png", named(&word.text))),
            language: word.language.clone(),
            font: 0,
            word: Some(i),
            line: None,
        });
        jobs.push(Shows {
            text: word.text.clone(),
            alone: false,
            phase: (0.0, 0.0),
        });
    }
    for (i, line) in lines.iter().enumerate() {
        for (p, phase) in phases(size).iter().enumerate() {
            pictures.push(Picture {
                path: dir
                    .path()
                    .join(format!("c{i}-p{p}-{}.png", named(&line.text))),
                language: line.language.clone(),
                font: 0,
                word: None,
                line: Some(i),
            });
            jobs.push(Shows {
                text: line.text.clone(),
                alone: true,
                phase: *phase,
            });
        }
    }
    let work: Vec<(&Picture, &Shows)> = pictures.iter().zip(&jobs).collect();
    in_parallel(&work, |(picture, shows)| {
        let layout = if shows.alone {
            spaced(font, &setter, &shows.text)
        } else {
            setter.layout(&shows.text)
        };
        draw(font, &layout, size, shows.phase, &picture.path)
    })
    .into_iter()
    .collect::<Result<Vec<()>>>()?;
    let read = timed("glyph legibility: read", || {
        read_pictures(&helper, &pictures, &|| stop.load(Ordering::Relaxed))
    })?;
    let mut word_readings = Vec::new();
    let mut line_readings = Vec::new();
    for (picture, text) in pictures.iter().zip(read) {
        if let Some(i) = picture.word {
            word_readings.push((words[i].text.clone(), text));
        } else if let Some(i) = picture.line {
            line_readings.push((lines[i].text.clone(), text));
        }
    }
    Ok(judge_glyph(
        font,
        glyph,
        &word_readings,
        &line_readings,
        size,
    ))
}

fn stopped() -> Error {
    Error::new(ErrorCode::Io, "the legibility reading was called off").with_hint(format!(
        "Open Join Check again to read the font. {STARTS_OVER}"
    ))
}

/// The next step once both fonts are read: how our font compares with the
/// reference, then what to fix.
fn compare(ours: &Legibility, theirs: &Legibility) -> String {
    let pct = |x: f64| format!("{:.1}%", x * 100.0);
    format!(
        "Read alone, {} of the characters read right in {} and {} in {} at {} px. {}",
        pct(ours.characters.score),
        ours.font,
        pct(theirs.characters.score),
        theirs.font,
        ours.size,
        ours.next_step
    )
}

/// The reference font for `--against`, read from its file, and which of the
/// texts that our font is tested on it can set.
fn reference_plan(
    path: &Path,
    ours: &Plan,
    features: &[AlternateFeature],
) -> Result<(Font, Plan, String)> {
    let ttf = std::fs::read(path).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", path.display()),
        )
        .with_hint("Give --against a built font file: .ttf, .otf or .ttc.")
    })?;
    let mut chars: Vec<char> = ours
        .words
        .iter()
        .chain(&ours.lines)
        .flat_map(|w| w.text.chars())
        .chain([' '])
        .collect();
    chars.sort_unstable();
    chars.dedup();
    let reference = crate::reference_font(&ttf, Some(&chars))?;
    let mut words = Vec::new();
    let mut not_set = Vec::new();
    for w in &ours.words {
        let missing = layout_text(&reference, &w.text).missing;
        if missing.is_empty() {
            words.push(w.clone());
        } else {
            not_set.push(Unset {
                word: w.text.clone(),
                missing,
            });
        }
    }
    let setter = Typesetter::with_features(&reference, features, None);
    let lines = ours
        .lines
        .iter()
        .filter_map(|l| {
            let text: String = l
                .text
                .chars()
                .filter(|c| has_ink(&reference, &setter, *c))
                .collect();
            (!text.is_empty()).then(|| TestWord {
                text,
                language: l.language.clone(),
            })
        })
        .collect();
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    Ok((
        reference,
        Plan {
            words,
            not_set,
            lines,
            left_out: ours.left_out,
        },
        name,
    ))
}

/// The languages of `asked` that the reader at `helper` can read, from its
/// answer to `--can-read`. A reader that cannot answer (one built before
/// the question existed, or one too slow on a busy machine) is taken to
/// read them all for this reading only. That guess is never kept: a kept
/// guess once had Greek read as Cyrillic and scored for 60 days.
///
/// On a Mac the answer is kept with the readings, so an unchanged reader is
/// asked once. Apple Vision's languages come with macOS, and the readings
/// memory keys every answer by the macOS build as well as by the reader, so
/// a kept answer lasts exactly as long as it is true. Elsewhere the answer
/// can change while the reader and the system stay the same: a language
/// added in Windows Settings brings its recogniser at once. There the
/// question costs a few milliseconds, so the reader is asked every time.
fn can_read(helper: &Path, asked: &[String]) -> Vec<String> {
    if asked.is_empty() {
        return Vec::new();
    }
    // The key names the second form of the question: answers kept under the
    // first form may be guesses, so they are asked again.
    let question = format!("--can-read 2 {}", asked.join(","));
    let memory = if cfg!(target_os = "macos") {
        Readings::open(helper)
    } else {
        None
    };
    let parse = |line: &str| -> Option<Vec<String>> {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        v.get("can_read")?
            .as_array()?
            .iter()
            .map(|l| l.as_str().map(str::to_owned))
            .collect()
    };
    if let Some(known) = memory
        .as_ref()
        .and_then(|m| m.recall_answer(&question))
        .and_then(|line| parse(&line))
    {
        return known;
    }
    // The real reader answers at once. One that does not answer within the
    // limit is taken to read every language, and the reading that follows
    // reports it as not answering.
    let Ok(mut child) = loveletter_process::window::without_a_window(&mut Command::new(helper))
        .args(["--can-read", &asked.join(",")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return asked.to_vec();
    };
    let limit = Instant::now() + timeout().min(Duration::from_secs(30));
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return asked.to_vec();
            }
        }
    };
    let answered = status.filter(|s| s.success()).and_then(|_| {
        let mut out = String::new();
        std::io::Read::read_to_string(child.stdout.as_mut()?, &mut out).ok()?;
        out.lines().find_map(parse)
    });
    let Some(known) = answered else {
        return asked.to_vec();
    };
    if let Some(m) = &memory {
        m.keep_answer(
            &question,
            &serde_json::json!({ "can_read": known }).to_string(),
        );
    }
    known
}

/// Run `work` on every item, on half the machine's cores, and return the
/// results in the order of the items. Using half the cores keeps a window
/// that waits on the reading responsive, and the rest of the machine too.
fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1));
    let per_thread = items.len().div_ceil(threads).max(1);
    let work = &work;
    std::thread::scope(|scope| {
        let running: Vec<_> = items
            .chunks(per_thread)
            .map(|chunk| scope.spawn(move || chunk.iter().map(work).collect::<Vec<R>>()))
            .collect();
        running
            .into_iter()
            .flat_map(|t| match t.join() {
                Ok(done) => done,
                // A drawing thread that panicked takes the process down
                // the same way a panic on this thread would.
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    })
}

/// Check that the font has alternates (or a rule) under each feature asked
/// for. A feature that switches nothing in would read the default forms and
/// report them as the feature's forms.
fn switches_something(font: &Font, features: &[AlternateFeature]) -> Result<()> {
    let has: Vec<String> = loveletter_font::alternates::features(font)
        .into_iter()
        .map(|f| f.tag)
        .collect();
    match features.iter().find(|f| !has.contains(&f.tag())) {
        None => Ok(()),
        Some(f) => Err(Error::new(
            ErrorCode::Validation,
            format!("the font has no alternates under `{}`", f.tag()),
        )
        .with_hint(if has.is_empty() {
            "The font has no features yet: `font features` says how to make them.".to_owned()
        } else {
            let mut tags = has.clone();
            tags.dedup();
            format!(
                "Its features are: {}. Run `font features` to see what each switches in.",
                tags.join(", ")
            )
        })),
    }
}

/// Whether the font draws something for `c`, as `setter` sets it (with its
/// features on): a character with an empty glyph cannot be read, so it is
/// not tried.
fn has_ink(font: &Font, setter: &Typesetter<'_>, c: char) -> bool {
    let layout = setter.layout(&c.to_string());
    layout.missing.is_empty()
        && text_scene(font, &layout, &SceneOptions::SHAPE)
            .is_ok_and(|scene| scene_bounds(&scene).is_some())
}

/// A line of characters read alone, laid out one by one:
///
/// - ideographs side by side, each on its own em, as Han text is set;
/// - letters of an alphabet half an em apart, so that no two read as a word
///   (or join, in a joining script);
/// - the characters of a right-to-left script from the right.
fn spaced(font: &Font, setter: &Typesetter<'_>, text: &str) -> Layout {
    let gap = f64::from(font.metrics.upm) * 0.5;
    let mut glyphs: Vec<LaidOutGlyph> = Vec::new();
    let mut x = 0.0;
    // A right-to-left script's line starts at the right, as it is read.
    let mut order: Vec<char> = text.chars().collect();
    if loveletter_font::line_direction(text) == loveletter_font::Direction::RightToLeft {
        order.reverse();
    }
    for (k, c) in order.into_iter().enumerate() {
        let solid = loveletter_font::score::script_of_char(c) == Some("han");
        if k > 0 && !solid {
            x += gap;
        }
        let one = setter.layout(&c.to_string());
        for g in one.glyphs {
            glyphs.push(LaidOutGlyph { x: g.x + x, ..g });
        }
        x += one.width;
    }
    Layout {
        text: text.to_owned(),
        glyphs,
        width: x,
        missing: Vec::new(),
    }
}

/// A picture's name for the text that it shows, so that a reader's log (or
/// a stand-in reader) can tell the pictures apart. The stored readings are
/// keyed by the pixels, not the name.
fn named(text: &str) -> String {
    text.chars()
        .map(|c| if c == '/' || c == '\\' { '_' } else { c })
        .collect()
}

/// Whether the word of `context` draws its character with the glyph that
/// draws it alone. In a font whose letters join, or form a ligature, the
/// word would read another drawing, so it is left out.
fn drawn_alike(font: &Font, setter: &Typesetter<'_>, context: &ContextWord) -> bool {
    let glyphs = |text: &str| -> Vec<Option<String>> {
        setter
            .layout(text)
            .glyphs
            .into_iter()
            .filter(|g| {
                !g.glyph
                    .as_ref()
                    .and_then(|n| font.glyphs.get(n))
                    .is_some_and(|g| g.is_mark())
            })
            .map(|g| g.glyph)
            .collect()
    };
    let alone = glyphs(&context.character.to_string());
    let within = glyphs(&context.word.text);
    alone.len() == 1 && within.len() == 3 && within[1] == alone[0]
}

/// The pixel phases that a line is drawn at: one phase at a size large
/// enough for the phase not to matter, and three across both axes below
/// that size.
fn phases(size: u32) -> Vec<(f64, f64)> {
    if size >= PHASED_BELOW {
        vec![(0.0, 0.0)]
    } else {
        vec![(0.0, 0.0), (1.0 / 3.0, 2.0 / 3.0), (2.0 / 3.0, 1.0 / 3.0)]
    }
}

/// Draw a laid-out line at `size` pixels per em, with its origin `phase`
/// pixels right of and below a pixel corner. Leave paper around it: half an
/// em, and never less than [`PAPER_PX`] pixels, because a reader finds no
/// text at all in a small picture cropped close to its ink.
/// The rasteriser gives every pixel its true coverage, so the picture is
/// drawn at its own size, as `render text --size` draws it.
fn draw(font: &Font, layout: &Layout, size: u32, phase: (f64, f64), out: &Path) -> Result<()> {
    let scene = text_scene(font, layout, &SceneOptions::SHAPE)?;
    let em = f64::from(font.metrics.upm.max(1));
    let k = f64::from(size) / em;
    let pad = (em * 0.5).max(f64::from(PAPER_PX) / k);
    let band = scene.frame;
    let ink = scene_bounds(&scene).map_or(band, |ink| band.union(ink));
    let frame = kurbo::Rect::new(ink.x0 - pad, ink.y0 - pad, ink.x1 + pad, ink.y1 + pad);
    let picture = rasterize_scaled(
        &Scene { frame, ..scene },
        k as f32,
        0,
        true,
        (phase.0 as f32, phase.1 as f32),
    )?;
    let png = picture
        .encode_png()
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot encode PNG: {e}")))?;
    std::fs::write(out, png).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", out.display()),
        )
    })
}

/// Read each of `texts` set in its font, laid out as running text, at
/// `size` pixels per em: one reader at a time, never two in parallel. Each
/// text comes with its language and a label. A picture is named
/// `<n>-<label>-<text>.png`, so its name tells what a reader was shown.
/// Abandoned as soon as `stop` is set.
pub(crate) fn read_texts(
    helper: &Path,
    texts: &[(&Font, String, String, String)],
    size: u32,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<String>> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let dir = tempfile::tempdir().map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot make a folder for the test pictures: {e}"),
        )
    })?;
    let mut pictures = Vec::new();
    for (i, (font, text, language, label)) in texts.iter().enumerate() {
        let path = dir.path().join(format!("{i}-{label}-{text}.png"));
        draw(font, &layout_text(font, text), size, (0.0, 0.0), &path)?;
        pictures.push(Picture {
            path,
            language: language.clone(),
            font: 0,
            word: Some(i),
            line: None,
        });
    }
    // One reader on the machine at a time: the reader takes its turn itself.
    // It waits for another `join on`, an app or a test that is reading,
    // instead of racing it.
    read_pictures(helper, &pictures, stop)
}

/// The smallest margin of paper around a picture, in pixels.
const PAPER_PX: u32 = 16;

/// How long a reader may go without reading a picture.
fn timeout() -> Duration {
    let seconds = std::env::var("LOVELETTER_OCR_TIMEOUT")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(DEFAULT_TIMEOUT);
    Duration::from_secs_f64(seconds)
}

/// What one reader process reports as it reads.
enum Said {
    /// One picture's reading, as the JSON line the reader wrote.
    Read(usize, String),
    /// It is waiting for another reader on the machine to finish.
    Waiting(usize),
    /// Its turn came, or its preparation ended: it is reading now.
    Turn(usize),
    /// Its recogniser took a step in preparing its text model.
    Preparing(usize),
    /// Its output ended (it finished, or died).
    Ended(usize),
}

/// A state that the reader states on stderr, beside its words for people.
/// `loveletter-ocr` writes each as one JSON object on a line of its own
/// (`{"state":"waiting"}`). The measure concludes from these and never from
/// the words, so rewording a message changes no conclusion.
#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// Another reader holds the machine's single reading turn. The wait
    /// counts as that reading's time, not this one's.
    Waiting,
    /// The turn came, or a preparation of the model ended, and the reader
    /// reads.
    Reading,
    /// Apple Vision took a step in preparing its text model for this reader.
    /// The reading then gets the long time limit, from this step.
    Preparing,
    /// The reader gave up, for the reason that the code names: `locked`,
    /// `preparing`, `compiler_runs`, `busy` or `unknown`.
    Stopped(String),
    /// A state that this build does not know.
    Other,
}

/// The state that a line of the reader's stderr states, or `None` for a line
/// of words.
fn state_of(line: &str) -> Option<State> {
    let line = line.trim();
    if !line.starts_with('{') {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    Some(match v.get("state")?.as_str()? {
        "waiting" => State::Waiting,
        "reading" => State::Reading,
        "preparing" => State::Preparing,
        "stopped" => State::Stopped(
            v.get("reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown")
                .to_owned(),
        ),
        _ => State::Other,
    })
}

/// The words for people in what the reader wrote on stderr, without the
/// lines that state its state.
pub fn reader_words(stderr: &str) -> String {
    stderr
        .lines()
        .filter(|line| state_of(line).is_none())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// The reason that the reader stated on stderr when it gave up, if it did.
pub fn reader_stopped(stderr: &str) -> Option<String> {
    stderr.lines().find_map(|line| match state_of(line) {
        Some(State::Stopped(reason)) => Some(reason),
        _ => None,
    })
}

/// What a reader wrote on stderr, once its output ended: its words for
/// people, and the reason that it stated if it gave up.
#[derive(Debug, Default)]
struct Heard {
    words: String,
    stopped: Option<String>,
}

/// One reader process at work: preparing the recogniser (`warm`), or
/// reading some of the pictures.
struct Run {
    child: Child,
    warm: bool,
    pictures: Vec<usize>,
    read: usize,
    since: Instant,
    /// Waiting for another reader's turn to end: not on the clock.
    waiting: bool,
    /// Its recogniser is preparing its text model: on the long clock.
    preparing: bool,
    ended: bool,
    /// Its exit status, once it ended.
    code: Option<i32>,
    errors: Option<std::thread::JoinHandle<Heard>>,
}

/// Read every picture, each in its own language, and return what was read
/// in each, in order. A picture that this machine has read before, in that
/// language, by this reader, is stored (see [`crate::readings`]) and not
/// read again. Only the rest go to the reader, and with nothing left the
/// reader does not start at all. Only one reader process runs at a time, as
/// the reader itself requires (one reading turn on the machine). The first is
/// `--warm`, which prepares the recogniser under the long time limit of a
/// first reading (Apple Vision compiles its text model once, in minutes).
/// Then one process runs per language, and each reads all the pictures of
/// that language with the model loaded once. A reader that does not know
/// `--warm` reads without a warm-up.
fn read_pictures(
    helper: &Path,
    pictures: &[Picture],
    stop: &dyn Fn() -> bool,
) -> Result<Vec<String>> {
    let memory = Readings::open(helper);
    let mut texts: Vec<Option<String>> = vec![None; pictures.len()];
    let mut missing: Vec<usize> = Vec::new();
    for (i, p) in pictures.iter().enumerate() {
        // A stored reply that can no longer be parsed is read again and
        // replaced, as if it had never been stored.
        let remembered = memory
            .as_ref()
            .and_then(|m| m.recall(&p.path, &p.language))
            .and_then(|line| text_of(&line).ok());
        match remembered {
            Some(text) => texts[i] = Some(text),
            None => missing.push(i),
        }
    }
    if !missing.is_empty() {
        let lines = read_fresh(helper, pictures, &missing, stop)?;
        for (&i, line) in missing.iter().zip(&lines) {
            // A picture that the reader reported nothing about counts as
            // read as nothing, and nothing is stored for it. The same goes
            // for a reply with no text in it. A reader under load gives up on
            // a picture, and a stored reading of that would count for every
            // later run, on a quiet machine too.
            if line.is_empty() {
                continue;
            }
            let text = text_of(line)?;
            if !text.trim().is_empty()
                && let Some(m) = &memory
            {
                m.keep(&pictures[i].path, &pictures[i].language, line);
            }
            texts[i] = Some(text);
        }
    }
    Ok(texts.into_iter().map(Option::unwrap_or_default).collect())
}

/// Ask the reader for the pictures at `asked` (indices into `pictures`),
/// and return its reply line for each, in that order. Every line has been
/// checked to parse as a reply.
fn read_fresh(
    helper: &Path,
    pictures: &[Picture],
    asked: &[usize],
    stop: &dyn Fn() -> bool,
) -> Result<Vec<String>> {
    let mut by_language: Vec<(&str, Vec<usize>)> = Vec::new();
    for &i in asked {
        let p = &pictures[i];
        match by_language.iter_mut().find(|(l, _)| *l == p.language) {
            Some((_, v)) => v.push(i),
            None => by_language.push((&p.language, vec![i])),
        }
    }
    // `None` is the warm-up, in the first language read.
    let mut queue: VecDeque<(&str, Option<Vec<usize>>)> = VecDeque::new();
    if let Some((first, _)) = by_language.first() {
        queue.push_back((first, None));
    }
    for (language, indices) in by_language {
        for run in runs_that_fit(pictures, indices, PATHS_PER_RUN) {
            queue.push_back((language, Some(run)));
        }
    }
    let wait = timeout();
    // The reader's own watchdog reports first, with its reason. This one is
    // for a reader that has no watchdog.
    let grace = (wait.as_secs_f64() * 0.25).clamp(0.5, 10.0);
    let deadline = wait + Duration::from_secs_f64(grace);
    let (tell, heard) = mpsc::channel::<Said>();
    let mut runs: Vec<Run> = Vec::new();
    let kill_all = |runs: &mut Vec<Run>| {
        for r in runs.iter_mut().filter(|r| !r.ended) {
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
    };
    let mut read: Vec<Option<String>> = vec![None; pictures.len()];
    // Whether the recogniser is ready (warmed, or a picture read): a
    // reader then gets the usual time limit.
    let mut warmed = false;
    // The reading's progress, for a person or an agent who waits on it: each
    // state of the reader, and the pictures read, at most once a second.
    let mut got = 0;
    let mut told: Option<Instant> = None;
    let say = |got: usize, detail: &str| {
        progress::tell(&Progress {
            what: "text recogniser",
            done: got,
            of: asked.len(),
            detail: detail.to_owned(),
        });
    };
    loop {
        if stop() {
            kill_all(&mut runs);
            return Err(stopped());
        }
        if runs.iter().all(|r| r.ended)
            && let Some((language, chunk)) = queue.pop_front()
        {
            match start_reader(helper, pictures, language, chunk, wait, runs.len(), &tell) {
                Ok(run) => {
                    say(got, if run.warm { "getting ready" } else { "reading" });
                    runs.push(run);
                }
                Err(e) => {
                    kill_all(&mut runs);
                    return Err(e);
                }
            }
        }
        if runs.iter().all(|r| r.ended) && queue.is_empty() {
            break;
        }
        match heard.recv_timeout(Duration::from_millis(100)) {
            Ok(Said::Read(id, line)) => {
                let run = &mut runs[id];
                if run.warm {
                    // The warm-up's own line reports that it is ready. Its
                    // exit status reports the same, and the exit status is
                    // what counts.
                    run.since = Instant::now();
                    say(got, "ready");
                    continue;
                }
                if let Some(&i) = run.pictures.get(run.read) {
                    // A reply that cannot be parsed is the reader's fault.
                    // Report it at once, not after every other picture.
                    if let Err(e) = text_of(&line) {
                        kill_all(&mut runs);
                        return Err(e);
                    }
                    read[i] = Some(line);
                }
                run.read += 1;
                run.since = Instant::now();
                warmed = true;
                got += 1;
                if got == asked.len() || told.is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
                {
                    told = Some(Instant::now());
                    say(got, "reading");
                }
            }
            Ok(Said::Waiting(id)) => {
                runs[id].waiting = true;
                say(got, "waiting for another reading to finish");
            }
            Ok(Said::Turn(id)) => {
                let run = &mut runs[id];
                run.waiting = false;
                run.preparing = false;
                run.since = Instant::now();
                say(got, "reading");
            }
            Ok(Said::Preparing(id)) => {
                let run = &mut runs[id];
                run.preparing = true;
                run.since = Instant::now();
                say(got, PREPARING);
            }
            Ok(Said::Ended(id)) => {
                let run = &mut runs[id];
                run.ended = true;
                match finished(helper, run, wait) {
                    Ok(()) => warmed |= run.warm,
                    // A reader that cannot warm up but did respond (one that
                    // does not know `--warm`) reads without a warm-up. A
                    // reader that did not respond is not asked again.
                    Err(_) if run.warm && run.code != Some(3) => {}
                    Err(e) => {
                        kill_all(&mut runs);
                        return Err(e);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // A reader that is preparing its model, and the first reading, with
        // nothing read yet, which may start the preparation, get the long
        // time limit. Each step of the preparation starts the clock again.
        let allowed = |r: &Run| {
            if (warmed || r.read > 0) && !r.preparing {
                deadline
            } else {
                wait * WARM_UP_FACTOR + (deadline - wait)
            }
        };
        if let Some(late) = runs
            .iter()
            .find(|r| !r.ended && !r.waiting && r.since.elapsed() > allowed(r))
        {
            let preparing = late.preparing;
            kill_all(&mut runs);
            return Err(if preparing {
                Error::new(
                    ErrorCode::Io,
                    "the text recogniser is not ready: it is still preparing its text model for \
                     this Mac, which happens once",
                )
                .with_hint(format!("{NO_ANSWER} {STARTS_OVER}"))
                .with_detail("recogniser", "preparing")
            } else if warmed {
                Error::new(
                    ErrorCode::Io,
                    format!(
                        "the text recogniser did not answer within {} s",
                        wait.as_secs()
                    ),
                )
                .with_hint(NO_ANSWER)
            } else {
                Error::new(
                    ErrorCode::Io,
                    format!(
                        "the text recogniser did not answer within {} s, its first reading",
                        (wait * WARM_UP_FACTOR).as_secs()
                    ),
                )
                .with_hint(format!("{NO_ANSWER} {STARTS_OVER}"))
            });
        }
    }
    say(got, "done");
    Ok(asked
        .iter()
        .map(|&i| read[i].take().unwrap_or_default())
        .collect())
}

/// What the progress line says while the recogniser prepares its model.
const PREPARING: &str = "preparing its text model (once on this Mac; minutes when it is busy)";

/// How many characters the picture paths of one reader run may take on its
/// command line. Windows ends a command line at 32,767 characters, so there a
/// large read goes to several runs, each with room left for the reader's own
/// path and options. Elsewhere the system allows far more than any read needs.
const PATHS_PER_RUN: usize = if cfg!(windows) { 30_000 } else { usize::MAX };

/// `indices` (into `pictures`) cut into runs in their order, so that the
/// paths of each run, with a quote at each end and a space between, take at
/// most `limit` characters. A path longer than `limit` gets a run of its own.
fn runs_that_fit(pictures: &[Picture], indices: Vec<usize>, limit: usize) -> Vec<Vec<usize>> {
    let mut runs = Vec::new();
    let mut run: Vec<usize> = Vec::new();
    let mut taken = 0usize;
    for i in indices {
        let needs = pictures[i].path.as_os_str().len().saturating_add(3);
        if !run.is_empty() && taken.saturating_add(needs) > limit {
            runs.push(std::mem::take(&mut run));
            taken = 0;
        }
        run.push(i);
        taken = taken.saturating_add(needs);
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

/// Start one reader on `chunk` (indices into `pictures`) in `language`, or
/// the warm-up in that language when there is no chunk. The reader's
/// readings, and its waits for a turn, go to `tell` as they happen, tagged
/// `id`.
fn start_reader(
    helper: &Path,
    pictures: &[Picture],
    language: &str,
    chunk: Option<Vec<usize>>,
    wait: Duration,
    id: usize,
    tell: &mpsc::Sender<Said>,
) -> Result<Run> {
    let warm = chunk.is_none();
    let chunk = chunk.unwrap_or_default();
    let mut child = loveletter_process::window::without_a_window(&mut Command::new(helper))
        .args(chunk.iter().map(|&i| pictures[i].path.as_os_str()))
        .args(warm.then_some("--warm"))
        .args(["--languages", language])
        .env("LOVELETTER_OCR_TIMEOUT", format!("{}", wait.as_secs_f64()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot run the text recogniser {}: {e}", helper.display()),
            )
            .with_hint(NEEDS_READER)
        })?;
    if let Some(out) = child.stdout.take() {
        let tell = tell.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if !line.trim().is_empty() && tell.send(Said::Read(id, line)).is_err() {
                    return;
                }
            }
            let _ = tell.send(Said::Ended(id));
        });
    }
    let err = child.stderr.take();
    let tell = tell.clone();
    let errors = std::thread::spawn(move || {
        let mut heard = Heard::default();
        for line in err.into_iter().flat_map(|e| BufReader::new(e).lines()) {
            let Ok(line) = line else { break };
            // Its turn matters to the clock; it is not a reason for failure.
            match state_of(&line) {
                Some(State::Waiting) => {
                    let _ = tell.send(Said::Waiting(id));
                }
                Some(State::Reading) => {
                    let _ = tell.send(Said::Turn(id));
                }
                Some(State::Preparing) => {
                    let _ = tell.send(Said::Preparing(id));
                }
                Some(State::Stopped(reason)) => heard.stopped = Some(reason),
                Some(State::Other) => {}
                None => {
                    heard.words.push_str(&line);
                    heard.words.push('\n');
                }
            }
        }
        heard
    });
    Ok(Run {
        child,
        warm,
        pictures: chunk,
        read: 0,
        since: Instant::now(),
        waiting: false,
        preparing: false,
        ended: false,
        code: None,
        errors: Some(errors),
    })
}

/// Check a reader whose output ended: whether it read all its pictures, and
/// if not, why not, in words that a person can act on.
fn finished(helper: &Path, run: &mut Run, wait: Duration) -> Result<()> {
    let status = run.child.wait().map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("the text recogniser {} stopped: {e}", helper.display()),
        )
    })?;
    run.code = status.code();
    let heard = run
        .errors
        .take()
        .and_then(|t| t.join().ok())
        .unwrap_or_default();
    let said = heard.words.trim().to_owned();
    if status.code() == Some(3) || heard.stopped.is_some() {
        // The reader gave up, or its own watchdog ended it, and it stated
        // why. A reader that stated nothing does not know why.
        let reason = heard.stopped.unwrap_or_else(|| "unknown".to_owned());
        let message = match reason.as_str() {
            "locked" => {
                "the text recogniser does not read while this Mac's screen is locked".to_owned()
            }
            "preparing" => "the text recogniser is not ready: it is still preparing its text \
                            model for this Mac, which happens once"
                .to_owned(),
            _ => format!(
                "the text recogniser did not answer within {} s",
                wait.as_secs()
            ),
        };
        return Err(Error::new(ErrorCode::Io, message)
            .with_hint(format!("{said} {NO_ANSWER}"))
            .with_detail("recogniser", reason));
    }
    if !status.success() || run.read < run.pictures.len() {
        let why = if said.is_empty() {
            format!(
                "it stopped after {} of {} pictures",
                run.read,
                run.pictures.len()
            )
        } else {
            said
        };
        return Err(Error::new(
            ErrorCode::Io,
            format!("the text recogniser could not read the test words: {why}"),
        )
        .with_hint(NEEDS_READER));
    }
    Ok(())
}

/// What the reader read in one picture: its lines in reading order (rows
/// top to bottom, each left to right, or right to left for a row of a
/// right-to-left script), one space between them.
fn text_of(json: &str) -> Result<String> {
    #[derive(serde::Deserialize)]
    struct Reading {
        lines: Vec<Line>,
    }
    #[derive(serde::Deserialize)]
    struct Line {
        text: String,
        #[serde(rename = "box")]
        bounds: [f64; 4],
    }
    let reading: Reading = serde_json::from_str(json).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("the text recogniser's reply is not readable: {e}"),
        )
    })?;
    let mut lines = reading.lines;
    // A line joins a row when its middle lies within the row's first line:
    // letters read one by one have tops at their own heights (`b` above
    // `a`), and ordering by top alone would shuffle them.
    lines.sort_by(|a, b| {
        (a.bounds[1] + a.bounds[3] / 2.0).total_cmp(&(b.bounds[1] + b.bounds[3] / 2.0))
    });
    let mut rows: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        let middle = line.bounds[1] + line.bounds[3] / 2.0;
        match rows.last_mut() {
            Some(row) if middle <= row[0].bounds[1] + row[0].bounds[3] => row.push(line),
            _ => rows.push(vec![line]),
        }
    }
    Ok(rows
        .into_iter()
        .flat_map(|mut row| {
            row.sort_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]));
            // A row of a right-to-left script is read from its right end.
            let right_to_left = row
                .iter()
                .map(|l| loveletter_font::line_direction(&l.text))
                .filter(|d| *d == loveletter_font::Direction::RightToLeft)
                .count()
                * 2
                > row.len();
            if right_to_left {
                row.reverse();
            }
            row.into_iter().map(|l| l.text)
        })
        .collect::<Vec<_>>()
        .join(" "))
}

/// Legibility read off the main thread, for a window that follows the font.
/// When it is asked again while a reading runs, it does not pile up
/// readings. It reads the latest font once the running reading ends, and
/// drops the stale result.
#[derive(Debug, Default)]
pub struct LegibilityReading {
    running: Option<BackgroundTask<Result<Legibility>>>,
    next: Option<Font>,
}

impl Drop for LegibilityReading {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl LegibilityReading {
    /// Read this font: now, or after the running reading.
    pub fn ask(&mut self, font: Font) {
        if self.running.is_some() {
            self.next = Some(font);
        } else {
            self.start(font);
        }
    }

    fn start(&mut self, font: Font) {
        self.running = Some(BackgroundTask::start(move |stop| {
            read_back_unless(&font, &[], &ReadOptions::default(), stop)
        }));
    }

    /// Cancel the reading: the running recognisers end, and no reading waits
    /// to start. A window that closes, or an app that quits, calls this.
    pub fn cancel(&mut self) {
        self.next = None;
        if let Some(task) = self.running.take() {
            task.cancel();
        }
        // No step of the reader is under way any more.
        loveletter_font::progress::clear_beside();
    }

    /// Whether a reading is under way, so that the window can say so.
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// The result, once the reading of the latest font is done.
    pub fn poll(&mut self) -> Option<Result<Legibility>> {
        let polled = self.running.as_ref()?.poll();
        let done = match polled {
            Polled::Running => return None,
            Polled::Done(done) => Some(done),
            Polled::Stopped => None,
        };
        self.running = None;
        if let Some(font) = self.next.take() {
            self.start(font);
            return None;
        }
        // The reading ended: the window stops saying what the reader was
        // doing.
        loveletter_font::progress::clear_beside();
        done
    }
}

/// How legible one glyph is, worked out off the main thread for an editor
/// that shows `glyph review`. It runs one reading at a time, because a
/// recogniser started cold beside another one may never respond. The latest
/// glyph asked for is read next. An older glyph's verdict is never shown over
/// a newer one's.
#[derive(Debug, Default)]
pub struct GlyphReading {
    running: Option<(String, BackgroundTask<GlyphLegibility>)>,
    next: Option<(Font, String)>,
}

impl Drop for GlyphReading {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl GlyphReading {
    /// Read `glyph` of `font`: now, or once the running reading is done.
    pub fn ask(&mut self, font: Font, glyph: &str) {
        if self.running.is_some() {
            self.next = Some((font, glyph.to_owned()));
        } else {
            self.start(font, glyph.to_owned());
        }
    }

    fn start(&mut self, font: Font, glyph: String) {
        let name = glyph.clone();
        // Its pictures are drawn on a thread pool of their own, so an edit
        // that the window makes meanwhile is never queued behind them.
        let task = BackgroundTask::start_apart(move |stop| read_glyph_unless(&font, &name, stop));
        self.running = Some((glyph, task));
    }

    /// Cancel the reading, when the window closes or the app quits.
    pub fn cancel(&mut self) {
        self.next = None;
        if let Some((_, task)) = self.running.take() {
            task.cancel();
        }
    }

    /// Whether a reading is under way or waits to start.
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.next.is_some()
    }

    /// The verdict, once the latest glyph asked for is read.
    pub fn poll(&mut self) -> Option<GlyphLegibility> {
        let (_, task) = self.running.as_ref()?;
        let done = match task.poll() {
            Polled::Running => return None,
            Polled::Done(done) => Some(done),
            Polled::Stopped => None,
        };
        self.running = None;
        if let Some((font, glyph)) = self.next.take() {
            self.start(font, glyph);
            return None;
        }
        done
    }
}

// Why not the CLI or the UI: the recogniser decides where its boxes fall, so only a
// reply written by hand can set two letters of one row at different heights. The CLI
// e2e tests cover the real reading. A read splits only past 32,767 characters of
// picture paths on Windows, which no CLI test reads.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn letters_read_one_by_one_keep_their_order_on_the_line() {
        // `b` is taller than `a`, so its box starts higher. Both are on one row
        // and are read left to right. A second row comes after.
        let json = r#"{"width":100,"height":60,"lines":[
            {"text":"a","box":[10,12,8,8]},
            {"text":"b","box":[30,6,8,14]},
            {"text":"c","box":[5,40,8,8]}]}"#;
        assert_eq!(text_of(json).unwrap(), "a b c");
    }

    #[test]
    fn a_read_too_long_for_one_command_line_goes_to_several_runs() {
        let pictures: Vec<Picture> = ["a", "bb", "ccc", "dddd"]
            .iter()
            .map(|name| Picture {
                path: PathBuf::from(format!("{name}.png")),
                language: "en-US".to_owned(),
                font: 0,
                word: None,
                line: None,
            })
            .collect();
        // Each path takes its length and 3 more: 8, 9, 10 and 11 characters.
        assert_eq!(
            runs_that_fit(&pictures, vec![0, 1, 2, 3], 20),
            vec![vec![0, 1], vec![2], vec![3]]
        );
        assert_eq!(
            runs_that_fit(&pictures, vec![3, 0], 5),
            vec![vec![3], vec![0]]
        );
        assert_eq!(
            runs_that_fit(&pictures, vec![0, 1, 2, 3], usize::MAX),
            vec![vec![0, 1, 2, 3]]
        );
        assert!(runs_that_fit(&pictures, Vec::new(), 20).is_empty());
    }

    #[test]
    fn small_sizes_are_read_at_several_phases() {
        assert_eq!(phases(12).len(), 3);
        assert_eq!(phases(DEFAULT_SIZE).len(), 1);
    }
}
