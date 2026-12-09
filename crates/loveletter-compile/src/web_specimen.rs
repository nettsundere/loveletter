//! A web specimen: a folder that a browser opens to show the font as readers
//! will see it. The browser's own text engine sets the text from the real
//! built files, not loveletter's layout. The folder holds:
//! - the font (WOFF2, WOFF, and the TrueType that they were made from);
//! - a stylesheet with the `@font-face` rule and the CSS that a joined
//!   script needs;
//! - a page of samples for each script that the font covers.
//!
//! The page has a self-check. It shows a warning on the page when the
//! page's CSS spaces the joined letters apart.
//!
//! A family gets every style in one folder. The stylesheet has an
//! `@font-face` rule for each style, with the weight and style that a
//! browser uses to pick it. Each style has its own page. One more page sets
//! the family together and checks that every style loaded.
//!
//! `font specimen --web` and the apps' Export Web Specimen… write the same
//! folder: both call [`write_specimen`].
//!
//! [`check_css`] checks the site's side of letter-spacing. It reads a
//! stylesheet or page and reports every declaration that would open, cross
//! or undo the joins.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use loveletter_font::cursive::{ENTRY, EXIT};
use loveletter_font::session::FontStore;
use loveletter_font::{Error, ErrorCode, Font, Problem, Result};
use loveletter_format::UfoStore;
use read_fonts::types::Tag;
use read_fonts::{FontRef, TableProvider};
use schemars::JsonSchema;
use serde::Serialize;

pub use crate::web_font::{woff, woff2};

/// The page a browser opens.
pub const PAGE: &str = "index.html";
/// The stylesheet that the page links to, and the one to copy into a site.
pub const STYLESHEET: &str = "specimen.css";

/// The features that a browser applies by itself and that a joined or
/// ligated script relies on. The samples name them in
/// `font-feature-settings`, so a site rule that turns ligatures off
/// (`font-variant-ligatures: none`) cannot take them away.
const ON_BY_DEFAULT: [&str; 4] = ["liga", "calt", "curs", "kern"];

/// How far apart, in font units, the shaper may place the two ends of a
/// join while they still count as meeting. The tolerance exists because
/// each anchor and advance is rounded to a whole unit.
const MEETS_WITHIN: f64 = 2.0;

/// What a specimen folder holds, and what writing it found.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct WebSpecimen {
    /// The folder that was written.
    pub dir: PathBuf,
    /// The page to open in a browser.
    pub page: PathBuf,
    /// The stylesheet that the page uses: `@font-face`, the samples'
    /// features, and the rules that joined letters need.
    pub stylesheet: PathBuf,
    /// The font files, starting with the one that the page loads first.
    pub fonts: Vec<SpecimenFont>,
    /// The CSS family name that the stylesheet gives the font. This is the
    /// family's name, except for a style that weight and slant cannot tell
    /// apart (Mono). That style gets the family's name plus the rest of the
    /// style's name (`Demo Mono`).
    pub family: String,
    /// The `font-weight` that its `@font-face` rule gives it (Bold 700).
    pub weight: u16,
    /// Whether its `@font-face` rule sets `font-style: italic`.
    pub italic: bool,
    /// The style's name, as the family names it.
    pub style: String,
    /// Every OpenType feature that the built font carries (GSUB and GPOS),
    /// sorted.
    pub features: Vec<String>,
    /// Whether the font's letters join. If they do, the samples are set
    /// with the CSS that joined letters need, and the page checks that CSS.
    pub joined: bool,
    /// The samples, a script at a time.
    pub samples: Vec<Sample>,
    /// Text in each language that the font has forms for (`locl`).
    pub languages: Vec<LanguageSample>,
    /// The features that a person turns on (stylistic sets, small
    /// capitals, fractions…), each with the text that shows it.
    pub feature_samples: Vec<FeatureSample>,
    /// Text set down a column (`vert`), when the font sets vertically.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertical: Option<String>,
    /// How the joined samples join when a real shaper sets them from the
    /// built file. The shaper is HarfBuzz, which Chrome and Firefox use to
    /// set text. `None` for a font that does not join.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joins: Option<ShapedJoins>,
    /// The things in the font itself that letter-space its joins, as
    /// `check` reports them: kerning on a joined pair, or a spacing axis.
    pub letter_spacing: Vec<Problem>,
    /// Why the files are in these formats.
    pub note: String,
}

/// One font file of the specimen.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SpecimenFont {
    pub path: PathBuf,
    /// `woff2`, `woff` or `truetype`: the name that `@font-face` uses for
    /// the format.
    pub format: String,
    pub bytes: u64,
}

/// The samples of one script.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Sample {
    /// The script, by the name that `score` uses: `latin`, `cyrillic`,
    /// `han`…
    pub script: String,
    /// The BCP 47 language tag of the text: `en-US`, `ru-RU`, `zh-Hans`.
    pub language: String,
    /// The test words of the script that the font can set (the same words
    /// that `font legibility` reads).
    pub words: Vec<String>,
    /// The characters of the script that the font draws, in code point
    /// order. A mark among them has no letter to sit on, so it stands on a
    /// carrier ([`on_carriers`]).
    pub characters: String,
    /// Whether the script's letters join in this font.
    pub joined: bool,
}

/// Text in one language with forms of its own.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct LanguageSample {
    /// The BCP 47 language tag of the text (`bg`, `tr`, `ja`).
    pub locale: String,
    /// The OpenType language that the forms are listed under (`BGR`).
    pub language: String,
    /// The characters that have a form of their own in this language.
    pub text: String,
}

/// Text that shows one feature, set without it and with it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct FeatureSample {
    pub tag: String,
    /// The name that a person sees (for a stylistic set, its own name).
    pub name: String,
    pub text: String,
}

/// The joined samples as a shaper set them.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ShapedJoins {
    /// The engine: HarfBuzz (through harfrust), which Chrome, Firefox and
    /// Android use to set text.
    pub engine: String,
    pub words: usize,
    /// The number of pairs where one letter exits and the next letter is
    /// entered.
    pub pairs: usize,
    /// The pairs whose ends did not meet, the widest gap first (ten at
    /// most).
    pub open: Vec<OpenJoin>,
}

/// A join that did not close in the shaper.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct OpenJoin {
    pub word: String,
    pub left: String,
    pub right: String,
    /// How far apart the shaper placed the exit and the entry, in font
    /// units.
    pub gap: f64,
}

/// Build `font` (its source at `source`) and write its web specimen into
/// `dir`, which is created if missing. The specimen is `index.html`,
/// `specimen.css`, the WOFF2, the WOFF and the TrueType that they were
/// compressed from. The font is built and hinted the same way that `font
/// build` does it. Files with the same names are replaced, and nothing
/// else in the folder is touched.
pub fn write_web_specimen(font: &Font, source: &Path, dir: &Path) -> Result<WebSpecimen> {
    std::fs::create_dir_all(dir).map_err(|e| io_error(dir, &e))?;
    let built = build_style(font, source, dir)?;
    let css = stylesheet(std::slice::from_ref(&built));
    let s = &built.specimen;
    std::fs::write(&s.stylesheet, css).map_err(|e| io_error(&s.stylesheet, &e))?;
    let html = page(font, s, None, None);
    std::fs::write(&s.page, html).map_err(|e| io_error(&s.page, &e))?;
    Ok(built.specimen)
}

/// A family's web specimen. Every style is built into one folder, and one
/// stylesheet holds an `@font-face` rule for each style. Each style has its
/// own page, and one more page sets the styles together.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct FamilySpecimen {
    /// The folder that was written.
    pub dir: PathBuf,
    /// The page to open in a browser: the one that sets the family
    /// together.
    pub page: PathBuf,
    /// The stylesheet that every page uses. It has an `@font-face` rule for
    /// each style, with the weight and style that a browser uses to pick it.
    pub stylesheet: PathBuf,
    /// The family's CSS name. A style that weight and style alone cannot
    /// tell apart, such as Mono, has a CSS family of its own.
    pub family: String,
    /// Each style as `font specimen --web --style <name>` describes it.
    /// Its `page` is its own page in the folder.
    pub styles: Vec<WebSpecimen>,
    /// Why the files are in these formats.
    pub note: String,
}

/// What `font specimen --web` wrote: one style's specimen, or the family's.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Specimen {
    Style(Box<WebSpecimen>),
    Family(FamilySpecimen),
}

impl Specimen {
    /// The folder that was written.
    pub fn dir(&self) -> &Path {
        match self {
            Specimen::Style(s) => &s.dir,
            Specimen::Family(f) => &f.dir,
        }
    }

    /// The page to open first.
    pub fn page(&self) -> &Path {
        match self {
            Specimen::Style(s) => &s.page,
            Specimen::Family(f) => &f.page,
        }
    }

    /// Every style that the folder holds.
    pub fn styles(&self) -> Vec<&WebSpecimen> {
        match self {
            Specimen::Style(s) => vec![s.as_ref()],
            Specimen::Family(f) => f.styles.iter().collect(),
        }
    }
}

/// The web specimen that `font specimen --web` and the apps' Export Web
/// Specimen… write for the font that is open in `store`. It covers:
/// - every style of the family, when `style` is `None` and the family has
///   more than one style;
/// - else the one style named by `style` (in any case);
/// - else the open font alone.
///
/// `open` is the open style's font as the session holds it.
pub fn write_specimen(
    store: &UfoStore,
    open: &Font,
    style: Option<&str>,
    dir: &Path,
) -> Result<Specimen> {
    let styles = match store.designspace_path() {
        Some(ds) => UfoStore::family_styles(ds)?,
        None => Vec::new(),
    };
    let is_open = |s: &loveletter_format::FamilyStyle| s.ufo == store.ufo_path();
    if styles.len() < 2 || style.is_some() {
        let Some(name) = style else {
            return write_web_specimen(open, store.build_path(), dir)
                .map(|s| Specimen::Style(Box::new(s)));
        };
        let Some(ds) = store.designspace_path() else {
            // A lone font: write its own style, or refuse in plain words
            // and name the style.
            UfoStore::open_style(store.ufo_path(), Some(name))?;
            return write_web_specimen(open, store.build_path(), dir)
                .map(|s| Specimen::Style(Box::new(s)));
        };
        // When there is no such style, this refuses in plain words and
        // lists the family's style names.
        let other = UfoStore::open_style(ds, Some(name))?;
        if other.ufo_path() == store.ufo_path() {
            return write_web_specimen(open, store.build_path(), dir)
                .map(|s| Specimen::Style(Box::new(s)));
        }
        let font = other.load()?;
        return write_web_specimen(&font, other.build_path(), dir)
            .map(|s| Specimen::Style(Box::new(s)));
    }
    let ds = store.designspace_path().unwrap_or(store.ufo_path());
    let mut fonts: Vec<(Font, PathBuf)> = Vec::with_capacity(styles.len());
    for s in &styles {
        if is_open(s) {
            fonts.push((open.clone(), store.build_path().to_path_buf()));
        } else {
            let other = UfoStore::open_style(ds, Some(&s.name))?;
            fonts.push((other.load()?, other.build_path().to_path_buf()));
        }
    }
    let family: Vec<(&Font, &Path)> = fonts.iter().map(|(f, p)| (f, p.as_path())).collect();
    write_family_specimen(&family, dir).map(Specimen::Family)
}

/// Write the web specimen of a family. Each entry of `styles` is a style's
/// font and its source, the first style first. The folder gets:
/// - each style, built and hinted the same way that `font build` does it;
/// - a page for each style (`<Family>-<Style>.html`);
/// - one stylesheet with an `@font-face` rule for each style;
/// - `index.html`, which sets the family together and whose self-check
///   covers every style.
///
/// Each `@font-face` rule gives the weight and style that a browser uses
/// to pick the style. Both are read from the style's name: Bold is 700,
/// Italic is italic. A style that these cannot tell apart, such as Mono,
/// gets a CSS family of its own, `"<Family> Mono"`.
pub fn write_family_specimen(styles: &[(&Font, &Path)], dir: &Path) -> Result<FamilySpecimen> {
    std::fs::create_dir_all(dir).map_err(|e| io_error(dir, &e))?;
    let mut built = Vec::with_capacity(styles.len());
    for (font, source) in styles {
        built.push(build_style(font, source, dir)?);
    }
    tell_faces_apart(&mut built);
    for b in &mut built {
        b.specimen.page = dir.join(format!("{}.html", b.stem));
    }
    let css = stylesheet(&built);
    let stylesheet_path = dir.join(STYLESHEET);
    std::fs::write(&stylesheet_path, css).map_err(|e| io_error(&stylesheet_path, &e))?;
    for (b, (font, _)) in built.iter().zip(styles) {
        let html = page(
            font,
            &b.specimen,
            Some(&style_class(&b.specimen.style)),
            Some(PAGE),
        );
        std::fs::write(&b.specimen.page, html).map_err(|e| io_error(&b.specimen.page, &e))?;
    }
    let family_name = styles
        .first()
        .map_or_else(String::new, |(f, _)| f.info.family.clone());
    let index = dir.join(PAGE);
    std::fs::write(&index, family_page(&family_name, &built)).map_err(|e| io_error(&index, &e))?;
    let specimens: Vec<WebSpecimen> = built.into_iter().map(|b| b.specimen).collect();
    Ok(FamilySpecimen {
        dir: dir.to_path_buf(),
        page: index,
        stylesheet: stylesheet_path,
        family: specimens
            .first()
            .map_or_else(|| css_family(&family_name), |s| s.family.clone()),
        styles: specimens,
        note: NOTE.into(),
    })
}

const NOTE: &str = "The page loads the WOFF2 (Brotli-compressed, the smallest; read by every browser since 2016), else the WOFF (zlib, every browser since 2012), else the TrueType they were made from. The WOFF carries the TrueType's tables byte for byte; the WOFF2 packs the outlines with its glyph transform, every glyph rebuilt exactly and every other table byte for byte.";

/// One style built into the folder, with the content that its page shows.
struct Built {
    specimen: WebSpecimen,
    /// `<Family>-<Style>`: the base name of its font files and its page.
    stem: String,
}

/// Build one style into `dir` (its WOFF2, WOFF and TrueType), and gather
/// the content that its page shows. Its `page` is `index.html` until the
/// caller changes it.
fn build_style(font: &Font, source: &Path, dir: &Path) -> Result<Built> {
    let stem = format!(
        "{}-{}",
        file_part(&font.info.family),
        file_part(&font.info.style_name)
    );
    let ttf_path = dir.join(format!("{stem}.ttf"));
    let has_colour = font.glyphs.values().any(|g| !g.layers.is_empty());
    if has_colour {
        crate::compile_color(font, &ttf_path)?;
    } else {
        crate::compile(source, &ttf_path)?;
    }
    crate::hinting::hint_file(font, &ttf_path)?;
    let ttf = std::fs::read(&ttf_path).map_err(|e| io_error(&ttf_path, &e))?;
    let woff2_bytes = woff2(&ttf)?;
    let woff2_path = dir.join(format!("{stem}.woff2"));
    std::fs::write(&woff2_path, &woff2_bytes).map_err(|e| io_error(&woff2_path, &e))?;
    let woff_bytes = woff(&ttf)?;
    let woff_path = dir.join(format!("{stem}.woff"));
    std::fs::write(&woff_path, &woff_bytes).map_err(|e| io_error(&woff_path, &e))?;

    let built = FontRef::new(&ttf).map_err(read_error)?;
    let features = built_features(&built);
    let (built_weight, built_italic) = match built.os2() {
        Ok(os2) => (
            os2.us_weight_class(),
            os2.fs_selection()
                .contains(read_fonts::tables::os2::SelectionFlags::ITALIC),
        ),
        Err(_) => (400, false),
    };
    let face = face_of(
        &font.info.family,
        &font.info.style_name,
        built_weight,
        built_italic,
    );
    let joined = loveletter_font::cursive::is_joined(font);
    let samples = samples(font);
    let languages = language_samples(font);
    let feature_samples = feature_samples(font);
    let vertical = features
        .iter()
        .any(|f| f == "vert")
        .then(|| vertical_text(font, &samples))
        .filter(|t| !t.is_empty());
    let joins = joined.then(|| shaped_joins(font, &ttf, &samples));
    let fonts = vec![
        SpecimenFont {
            path: woff2_path.clone(),
            format: "woff2".into(),
            bytes: woff2_bytes.len() as u64,
        },
        SpecimenFont {
            path: woff_path.clone(),
            format: "woff".into(),
            bytes: woff_bytes.len() as u64,
        },
        SpecimenFont {
            path: ttf_path.clone(),
            format: "truetype".into(),
            bytes: ttf.len() as u64,
        },
    ];
    let specimen = WebSpecimen {
        dir: dir.to_path_buf(),
        page: dir.join(PAGE),
        stylesheet: dir.join(STYLESHEET),
        fonts,
        family: face.0,
        weight: face.1,
        italic: face.2,
        style: font.info.style_name.clone(),
        features,
        joined,
        samples,
        languages,
        feature_samples,
        vertical,
        joins,
        letter_spacing: loveletter_font::join_spacing::letter_spacing_risks(font),
        note: NOTE.into(),
    };
    Ok(Built { specimen, stem })
}

/// The words of a style name that give its weight or slant. CSS gives
/// these with `font-weight` and `font-style` instead of a family name. The
/// two-word weights come first, so `ExtraBold` is removed whole.
const WEIGHT_AND_SLANT_WORDS: [&str; 24] = [
    "extralight",
    "ultralight",
    "extrabold",
    "ultrabold",
    "semibold",
    "demibold",
    "hairline",
    "regular",
    "normal",
    "medium",
    "black",
    "heavy",
    "thin",
    "light",
    "book",
    "roman",
    "bold",
    "plain",
    "italic",
    "oblique",
    "extra",
    "ultra",
    "semi",
    "demi",
];

/// The values that CSS uses to pick a style: its family name, its weight,
/// and whether it is italic. The weight and the slant are read from the
/// style's name (Bold 700, Light 300; Italic, Oblique), else from the built
/// font. Weight and slant cannot express the rest of the name (Mono,
/// Condensed), so the rest goes into the family name: `"<Family> Mono"`.
pub(crate) fn face_of(
    family: &str,
    style: &str,
    built_weight: u16,
    built_italic: bool,
) -> (String, u16, bool) {
    let named = loveletter_font::weight::weight_of_name(style);
    let weight = if named != 400 || built_weight == 0 {
        named
    } else {
        built_weight
    };
    let lower = style.to_ascii_lowercase();
    let italic = built_italic || lower.contains("italic") || lower.contains("oblique");
    // ASCII lowercasing keeps every byte in its place, so a word found in
    // `lower` is cut from `style` at the same offsets.
    let mut keep: Vec<bool> = vec![true; style.len()];
    for word in WEIGHT_AND_SLANT_WORDS {
        let mut from = 0;
        while let Some(at) = lower[from..].find(word) {
            let start = from + at;
            let end = start + word.len();
            if keep[start..end].iter().all(|k| *k) {
                keep[start..end].iter_mut().for_each(|k| *k = false);
            }
            from = end;
        }
    }
    let rest: String = style
        .char_indices()
        .map(|(i, c)| if keep[i] { c } else { ' ' })
        .collect();
    let rest = rest
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let family = css_family(family);
    let family = if rest.is_empty() {
        family
    } else {
        format!("{family} {}", css_family(&rest))
    };
    (family, weight, italic)
}

/// Give every style a face of its own. When CSS would pick two styles by
/// the same family, weight and style (Regular and Book), the later style
/// gets a CSS family named after it, so neither hides the other.
fn tell_faces_apart(built: &mut [Built]) {
    let mut seen: Vec<(String, u16, bool)> = Vec::new();
    for b in built.iter_mut() {
        let s = &mut b.specimen;
        if seen.contains(&(s.family.clone(), s.weight, s.italic)) {
            s.family = format!("{} {}", s.family, css_family(&s.style));
        }
        seen.push((s.family.clone(), s.weight, s.italic));
    }
}

/// The class that sets text in one style of the family: `style-bold-italic`.
fn style_class(style: &str) -> String {
    let mut class = String::from("style-");
    let mut dash = false;
    for c in style.chars() {
        if c.is_alphanumeric() {
            if dash && !class.ends_with('-') {
                class.push('-');
            }
            class.extend(c.to_lowercase());
            dash = false;
        } else {
            dash = true;
        }
    }
    class
}

/// Every feature tag that the built font's GSUB and GPOS tables list,
/// sorted, each once.
fn built_features(built: &FontRef<'_>) -> Vec<String> {
    let mut tags: BTreeSet<String> = BTreeSet::new();
    let mut add = |tag: Tag| {
        tags.insert(tag.to_string());
    };
    if let Ok(gsub) = built.gsub()
        && let Ok(list) = gsub.feature_list()
    {
        list.feature_records()
            .iter()
            .for_each(|r| add(r.feature_tag()));
    }
    if let Ok(gpos) = built.gpos()
        && let Ok(list) = gpos.feature_list()
    {
        list.feature_records()
            .iter()
            .for_each(|r| add(r.feature_tag()));
    }
    tags.into_iter().collect()
}

/// The script that a word is written in: the script of its first letter
/// that has one.
fn script_of_word(word: &str) -> Option<&'static str> {
    word.chars()
        .find_map(loveletter_font::score::script_of_char)
}

/// The samples, one script at a time, in the order of the font's
/// characters. Each sample has the test words that the font can set and
/// the font's characters of that script.
fn samples(font: &Font) -> Vec<Sample> {
    let joined_scripts: BTreeSet<&str> = loveletter_font::cursive::joined_letters(font)
        .iter()
        .filter_map(|l| font.glyphs.get(l.letter))
        .flat_map(|g| g.unicodes.iter().copied())
        .filter_map(loveletter_font::score::script_of_char)
        .collect();
    let mut chars: Vec<char> = font
        .ordered_glyphs()
        .flat_map(|g| g.unicodes.iter().copied())
        .filter(|c| c.is_alphanumeric())
        .collect();
    chars.sort_unstable();
    chars.dedup();
    let mut by_script: Vec<(&'static str, Vec<char>)> = Vec::new();
    for c in chars {
        let Some(script) = loveletter_font::score::script_of_char(c) else {
            continue;
        };
        match by_script.iter_mut().find(|(s, _)| *s == script) {
            Some((_, list)) => list.push(c),
            None => by_script.push((script, vec![c])),
        }
    }
    let (words, _) = loveletter_font::legibility::test_words(font, &[]);
    by_script
        .into_iter()
        .map(|(script, list)| {
            // A Han font may draw thousands of characters, but one line of
            // them is enough.
            let characters: String = list.into_iter().take(160).collect();
            let shown = on_carriers(font, &characters);
            let words: Vec<String> = words
                .iter()
                .filter(|w| script_of_word(&w.text) == Some(script))
                .map(|w| w.text.clone())
                .collect();
            Sample {
                script: script.to_owned(),
                language: loveletter_font::legibility::language_in(font, &characters).to_owned(),
                words,
                characters: shown,
                joined: joined_scripts.contains(script),
            }
        })
        .collect()
}

/// `characters`, with each mark that the font draws as a mark (a Thai
/// vowel, a Devanagari matra, an Arabic haraka) put on a carrier of its
/// own. This keeps a row of marks from piling onto the letter before them
/// or onto each other. The carrier is the dotted circle U+25CC when the
/// font draws it. Otherwise it is a no-break space on either side, which
/// gives the mark its own room. `render text` and the proof place a carrier
/// in the same way.
fn on_carriers(font: &Font, characters: &str) -> String {
    use loveletter_font::layout::MARK_CARRIER;
    let wanted: BTreeSet<char> = characters.chars().chain([MARK_CARRIER]).collect();
    let mut mark: BTreeMap<char, bool> = BTreeMap::new();
    for g in font.ordered_glyphs() {
        for c in g.unicodes.iter().filter(|c| wanted.contains(c)) {
            mark.entry(*c).or_insert_with(|| g.is_mark());
        }
    }
    let circle = mark.get(&MARK_CARRIER) == Some(&false);
    let mut out = String::with_capacity(characters.len());
    for c in characters.chars() {
        match (mark.get(&c) == Some(&true), circle) {
            (true, true) => {
                out.push(MARK_CARRIER);
                out.push(c);
            }
            (true, false) => {
                out.push('\u{A0}');
                out.push(c);
                out.push('\u{A0}');
            }
            (false, _) => out.push(c),
        }
    }
    out
}

/// The characters of the glyphs that a feature's alternates replace.
fn characters_of(font: &Font, pairs: &[loveletter_font::alternates::AlternatePair]) -> String {
    let mut seen = BTreeSet::new();
    pairs
        .iter()
        .filter_map(|p| font.glyphs.get(&p.of)?.unicodes.first().copied())
        .filter(|c| seen.insert(*c))
        .take(48)
        .collect()
}

fn language_samples(font: &Font) -> Vec<LanguageSample> {
    loveletter_font::alternates::features(font)
        .into_iter()
        .filter(|f| f.tag == "locl")
        .filter_map(|f| {
            let text = characters_of(font, &f.alternates);
            Some(LanguageSample {
                locale: f.locale?,
                language: f.language?,
                text,
            })
        })
        .filter(|l| !l.text.is_empty())
        .collect()
}

fn feature_samples(font: &Font) -> Vec<FeatureSample> {
    let mut seen = BTreeSet::new();
    loveletter_font::alternates::features(font)
        .into_iter()
        .filter(|f| f.tag != "locl" && seen.insert(f.tag.clone()))
        .filter_map(|f| {
            let text = match f.tag.as_str() {
                "frac" => "1/2 3/4 5/8".to_owned(),
                "ordn" => "1a 2o 3a".to_owned(),
                _ => characters_of(font, &f.alternates),
            };
            (!text.is_empty()).then_some(FeatureSample {
                tag: f.tag,
                name: f.name,
                text,
            })
        })
        .collect()
}

/// Text for a vertical column: the characters that have a vertical form,
/// then the Han or kana test words.
fn vertical_text(font: &Font, samples: &[Sample]) -> String {
    let mut text: String = font
        .ordered_glyphs()
        .filter_map(|g| g.name.strip_suffix(".vert"))
        .filter_map(|base| font.glyphs.get(base)?.unicodes.first().copied())
        .collect();
    for s in samples
        .iter()
        .filter(|s| s.script == "han" || s.script == "kana")
    {
        for w in s.words.iter().take(3) {
            text.push_str(w);
        }
    }
    text
}

/// Shape every joined sample word from the built file and measure each
/// join: where the exiting letter ends and where the next letter begins.
fn shaped_joins(font: &Font, ttf: &[u8], samples: &[Sample]) -> ShapedJoins {
    let anchor = |name: &str, which: &str| {
        font.glyphs
            .get(name)?
            .anchors
            .iter()
            .find(|a| a.name == which)
            .map(|a| (a.x, a.y))
    };
    let mut words = 0;
    let mut pairs = 0;
    let mut open = Vec::new();
    // The built font names a glyph PostScript refuses by its code point;
    // the anchors are read from the source by its own names.
    let built_names = crate::built_names::BuiltNames::of(font);
    for word in samples.iter().filter(|s| s.joined).flat_map(|s| &s.words) {
        let Ok(glyphs) = crate::shape(ttf, word) else {
            continue;
        };
        words += 1;
        let mut pen = 0.0;
        let mut placed: Vec<(&str, f64, f64)> = Vec::new();
        for g in &glyphs {
            placed.push((
                built_names.source(&g.glyph),
                pen + f64::from(g.x_offset),
                f64::from(g.y_offset),
            ));
            pen += f64::from(g.x_advance);
        }
        for w in placed.windows(2) {
            let (left, lx, ly) = w[0];
            let (right, rx, ry) = w[1];
            let (Some(exit), Some(entry)) = (anchor(left, EXIT), anchor(right, ENTRY)) else {
                continue;
            };
            pairs += 1;
            let gap = ((rx + entry.0) - (lx + exit.0)).hypot((ry + entry.1) - (ly + exit.1));
            if gap > MEETS_WITHIN {
                open.push(OpenJoin {
                    word: word.clone(),
                    left: left.to_owned(),
                    right: right.to_owned(),
                    gap: (gap * 10.0).round() / 10.0,
                });
            }
        }
    }
    open.sort_by(|a, b| b.gap.total_cmp(&a.gap));
    open.truncate(10);
    ShapedJoins {
        engine: "HarfBuzz".into(),
        words,
        pairs,
        open,
    }
}

/// A family or style name as it goes into a file name. Only letters and
/// digits are kept (`Bold Italic` → `BoldItalic`).
pub(crate) fn file_part(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    if kept.is_empty() { "Font".into() } else { kept }
}

/// The family name, escaped so that a CSS string can hold it.
fn css_family(name: &str) -> String {
    name.chars().filter(|c| *c != '"' && *c != '\\').collect()
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// `"liga" 1, "calt" 1` for each feature that a browser applies by itself
/// and that the font has, followed by `extra`.
fn feature_settings(features: &[String], extra: &[&str]) -> String {
    ON_BY_DEFAULT
        .iter()
        .filter(|t| features.iter().any(|f| f == *t))
        .chain(extra)
        .map(|t| format!("\"{t}\" 1"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The stylesheet of the folder. It holds:
/// - an `@font-face` rule for each style;
/// - the samples' features, for every style;
/// - a rule for each style, when there are several;
/// - the rule for joined text;
/// - the language, vertical and feature rules.
fn stylesheet(built: &[Built]) -> String {
    let mut features: Vec<String> = built
        .iter()
        .flat_map(|b| b.specimen.features.iter().cloned())
        .collect();
    features.sort();
    features.dedup();
    let joined = built.iter().any(|b| b.specimen.joined);
    let mut languages: Vec<&LanguageSample> = Vec::new();
    let mut feature_samples: Vec<&FeatureSample> = Vec::new();
    for b in built {
        for l in &b.specimen.languages {
            if !languages.iter().any(|x| x.locale == l.locale) {
                languages.push(l);
            }
        }
        for f in &b.specimen.feature_samples {
            if !feature_samples.iter().any(|x| x.tag == f.tag) {
                feature_samples.push(f);
            }
        }
    }
    let vertical = built.iter().any(|b| b.specimen.vertical.is_some());
    let base = feature_settings(&features, &[]);
    let with = |extra: &str| feature_settings(&features, &[extra]);
    let mut css = String::new();
    css.push_str("/* The web specimen's stylesheet, written by loveletter (`font specimen --web`).\n   Copy the @font-face ");
    css.push_str(if built.len() > 1 { "rules" } else { "rule" });
    css.push_str(" into a site");
    css.push_str(if joined {
        ", and the rule for joined text below. */\n\n"
    } else {
        ". */\n\n"
    });
    for b in built {
        let s = &b.specimen;
        css.push_str(&format!(
            "@font-face {{\n  font-family: \"{family}\";\n  src: url(\"{stem}.woff2\") format(\"woff2\"),\n       url(\"{stem}.woff\") format(\"woff\"),\n       url(\"{stem}.ttf\") format(\"truetype\");\n  font-weight: {weight};\n  font-style: {style};\n  font-display: block;\n}}\n\n",
            family = s.family,
            stem = b.stem,
            weight = s.weight,
            style = if s.italic { "italic" } else { "normal" },
        ));
    }
    let first = built.first().map_or("", |b| b.specimen.family.as_str());
    css.push_str(&format!(
        ".specimen {{\n  font-family: \"{first}\";\n  font-kerning: normal;\n"
    ));
    if !base.is_empty() {
        css.push_str(&format!("  font-feature-settings: {base};\n"));
    }
    css.push_str("}\n\n");
    if built.len() > 1 {
        css.push_str("/* Each style, as a site picks it: by weight and style within the family,\n   or by a family of its own where those cannot tell it apart. */\n");
        for b in built {
            let s = &b.specimen;
            css.push_str(&format!(
                ".{} {{\n  font-family: \"{}\";\n  font-weight: {};\n  font-style: {};\n}}\n",
                style_class(&s.style),
                s.family,
                s.weight,
                if s.italic { "italic" } else { "normal" },
            ));
        }
        css.push('\n');
    }
    if joined {
        css.push_str("/* Joined letters meet at the edge of each letter. Anything added between\n   letters opens every join, and a browser stops applying calt (which picks\n   the joined forms) to spaced text, so letter-spacing stays normal. */\n");
        css.push_str(".joined {\n  letter-spacing: normal;\n  word-spacing: normal;\n  font-variant-ligatures: normal;\n  text-rendering: optimizeLegibility;\n}\n\n");
    }
    if !languages.is_empty() {
        css.push_str("/* Language forms (locl) follow the lang attribute of the text. */\n");
        for l in &languages {
            css.push_str(&format!(
                ".specimen:lang({}) {{\n  font-feature-settings: {};\n}}\n",
                l.locale,
                with("locl")
            ));
        }
        css.push('\n');
    }
    if vertical {
        css.push_str(&format!(
            ".vertical {{\n  writing-mode: vertical-rl;\n  text-orientation: mixed;\n  font-feature-settings: {};\n}}\n\n",
            with("vert")
        ));
    }
    for f in &feature_samples {
        css.push_str(&format!(
            ".feature-{} {{\n  font-feature-settings: {};\n}}\n",
            f.tag,
            with(&f.tag)
        ));
    }
    if !feature_samples.is_empty() {
        css.push('\n');
    }
    css.push_str(PAGE_CSS);
    css
}

/// The page's own look, in light and dark: the system's UI font for the
/// words about the font.
const PAGE_CSS: &str = "/* The page around the samples. */
:root { color-scheme: light dark; --ink: #1d1d1f; --quiet: #6e6e73; --paper: #ffffff; --rule: #d2d2d7; --warn: #b3261e; --warn-paper: #fdecea; --ok: #1b5e20; --ok-paper: #e8f5e9; }
@media (prefers-color-scheme: dark) { :root { --ink: #f5f5f7; --quiet: #a1a1a6; --paper: #1c1c1e; --rule: #3a3a3c; --warn: #ffb4ab; --warn-paper: #410e0b; --ok: #a5d6a7; --ok-paper: #0f2a12; } }
body { margin: 0; background: var(--paper); color: var(--ink); font: 15px/1.5 system-ui, -apple-system, \"Segoe UI\", sans-serif; }
main { max-width: 960px; margin: 0 auto; padding: 24px 16px 48px; }
h1 { font-size: 22px; margin: 0 0 4px; }
h2 { font-size: 15px; margin: 32px 0 8px; color: var(--quiet); font-weight: 600; text-transform: uppercase; }
.about { color: var(--quiet); margin: 0 0 16px; }
.self-check { padding: 10px 14px; border-radius: 8px; border: 1px solid var(--rule); margin: 16px 0; }
.self-check[data-state=ok] { background: var(--ok-paper); color: var(--ok); }
.self-check[data-state=warning] { background: var(--warn-paper); color: var(--warn); border-color: var(--warn); font-weight: 600; }
.self-check ul { margin: 6px 0 0; padding-left: 20px; }
.specimen.words { font-size: 44px; line-height: 1.35; margin: 0 0 8px; overflow-wrap: anywhere; }
.specimen.characters { font-size: 28px; line-height: 1.4; margin: 0; overflow-wrap: anywhere; }
.pair { display: grid; grid-template-columns: 7em 1fr 1fr; gap: 12px; align-items: baseline; border-top: 1px solid var(--rule); padding: 6px 0; }
.pair .label { color: var(--quiet); font-size: 13px; }
.pair > * { min-width: 0; overflow-wrap: anywhere; }
.pair .specimen { font-size: 32px; }
.vertical { font-size: 36px; height: 9em; }
.face { display: grid; grid-template-columns: 12em 1fr; gap: 12px; align-items: baseline; border-top: 1px solid var(--rule); padding: 8px 0; }
.face > * { min-width: 0; overflow-wrap: anywhere; }
.face .label { color: var(--quiet); font-size: 13px; }
.face .label a { color: var(--ink); font-size: 15px; font-weight: 600; }
.face .specimen.words { font-size: 36px; margin: 0; }
.specimen.text { font-size: 28px; line-height: 1.5; margin: 0; }
@media (max-width: 600px) { .face { grid-template-columns: 1fr; } }
";

/// The faces that a page sets, in the form that its self-check reads: each
/// style's name, and the family, weight and style that its `@font-face`
/// rule gives it.
fn faces_attribute(specimens: &[&WebSpecimen]) -> String {
    let faces: Vec<serde_json::Value> = specimens
        .iter()
        .map(|s| {
            serde_json::json!({
                "name": s.style,
                "family": s.family,
                "weight": s.weight,
                "style": if s.italic { "italic" } else { "normal" },
                "file": s.fonts.first().and_then(|f| f.path.file_name()).map(|n| n.to_string_lossy().into_owned()),
            })
        })
        .collect();
    escape(&serde_json::Value::Array(faces).to_string())
}

/// The self-check box. Its attributes hold what the self-check checks.
fn self_check_box(faces: &str) -> String {
    format!(
        "<div id=\"self-check\" class=\"self-check\" role=\"status\" data-state=\"pending\" data-faces=\"{faces}\">Checking how this browser sets the font\u{2026}</div>\n<noscript><p class=\"self-check\">The self-check needs JavaScript.</p></noscript>\n"
    )
}

/// A page: what the font is, the self-check, then the samples. In a
/// family, every sample carries its style's class (`style`), and the page
/// links `back` to the family's page.
fn page(font: &Font, s: &WebSpecimen, style: Option<&str>, back: Option<&str>) -> String {
    let in_style = |class: &str| match style {
        Some(style) => format!("{class} {style}"),
        None => class.to_owned(),
    };
    let mut body = String::new();
    if let Some(back) = back {
        body.push_str(&format!(
            "<nav class=\"about\"><a href=\"{}\">\u{2190} {}, every style</a></nav>\n",
            escape(back),
            escape(&font.info.family)
        ));
    }
    body.push_str(&format!(
        "<h1>{} {}</h1>\n<p class=\"about\">A web specimen: every sample below is set by this browser from the font files beside this page, as a site's readers will see it.</p>\n",
        escape(&font.info.family),
        escape(&s.style)
    ));
    body.push_str(&self_check_box(&faces_attribute(&[s])));
    for sample in &s.samples {
        let class = if sample.joined {
            in_style("specimen words joined")
        } else {
            in_style("specimen words")
        };
        body.push_str(&format!(
            "<section>\n<h2>{}{}</h2>\n",
            escape(&title_case(&sample.script)),
            if sample.joined { ", joined" } else { "" }
        ));
        if !sample.words.is_empty() {
            let words: Vec<&str> = sample.words.iter().take(16).map(String::as_str).collect();
            body.push_str(&format!(
                "<p class=\"{class}\" lang=\"{}\">{}</p>\n",
                escape(&sample.language),
                escape(&words.join(" "))
            ));
        }
        body.push_str(&format!(
            "<p class=\"{}\" lang=\"{}\">{}</p>\n</section>\n",
            in_style(if sample.joined {
                "specimen characters joined"
            } else {
                "specimen characters"
            }),
            escape(&sample.language),
            escape(&sample.characters)
        ));
    }
    if !s.languages.is_empty() {
        body.push_str("<section>\n<h2>Language forms</h2>\n");
        for l in &s.languages {
            body.push_str(&format!(
                "<div class=\"pair\"><span class=\"label\">{locale} ({language})</span><span class=\"{class}\" lang=\"und\">{text}</span><span class=\"{class}\" lang=\"{locale}\">{text}</span></div>\n",
                locale = escape(&l.locale),
                language = escape(&l.language),
                text = escape(&l.text),
                class = in_style("specimen"),
            ));
        }
        body.push_str("</section>\n");
    }
    if !s.feature_samples.is_empty() {
        body.push_str("<section>\n<h2>Features</h2>\n");
        for f in &s.feature_samples {
            body.push_str(&format!(
                "<div class=\"pair\"><span class=\"label\">{name} ({tag})</span><span class=\"{class}\">{text}</span><span class=\"{class} feature-{tag}\">{text}</span></div>\n",
                name = escape(&f.name),
                tag = escape(&f.tag),
                text = escape(&f.text),
                class = in_style("specimen"),
            ));
        }
        body.push_str("</section>\n");
    }
    if let Some(text) = &s.vertical {
        body.push_str(&format!(
            "<section>\n<h2>Vertical</h2>\n<p class=\"{}\">{}</p>\n</section>\n",
            in_style("specimen vertical"),
            escape(text)
        ));
    }
    html(&format!("{} {}", font.info.family, s.style), &body)
}

/// The family's page. It sets the same words in every style, one row for
/// each style, with the CSS that picks the style and a link to its own
/// page. Then comes a paragraph in the family, set the way a site sets it,
/// where `<b>` and `<i>` pick the bold and italic faces. The self-check
/// covers every style.
fn family_page(family: &str, built: &[Built]) -> String {
    let specimens: Vec<&WebSpecimen> = built.iter().map(|b| &b.specimen).collect();
    let mut body = String::new();
    body.push_str(&format!(
        "<h1>{}</h1>\n<p class=\"about\">A web specimen of the family: {} styles, each set by this browser from the font files beside this page and picked by the @font-face rules in {STYLESHEET}, as a site picks them.</p>\n",
        escape(family),
        built.len()
    ));
    body.push_str(&self_check_box(&faces_attribute(&specimens)));
    // The text that every row sets. For each script of the first style
    // (four at most), it takes one line of the script's test words, or of
    // its characters when it has no words.
    let lines: Vec<(&Sample, String)> = specimens
        .first()
        .map(|s| s.samples.iter().take(4).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|sample| {
            let text = if sample.words.is_empty() {
                sample.characters.chars().take(40).collect()
            } else {
                sample
                    .words
                    .iter()
                    .take(6)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            (sample, text)
        })
        .collect();
    for (sample, text) in &lines {
        body.push_str(&format!(
            "<section>\n<h2>{}, every style</h2>\n",
            escape(&title_case(&sample.script))
        ));
        for b in built {
            let s = &b.specimen;
            let picks = if s.family == specimens[0].family {
                format!(
                    "font-weight: {};<br>font-style: {};",
                    s.weight,
                    if s.italic { "italic" } else { "normal" }
                )
            } else {
                format!("font-family: \"{}\";", escape(&s.family))
            };
            let joined = if s
                .samples
                .iter()
                .any(|x| x.script == sample.script && x.joined)
            {
                " joined"
            } else {
                ""
            };
            body.push_str(&format!(
                "<div class=\"face\"><div class=\"label\"><a href=\"{page}\">{name}</a><br><code>{picks}</code></div><p class=\"specimen words{joined} {class}\" lang=\"{language}\">{text}</p></div>\n",
                page = escape(&format!("{}.html", b.stem)),
                name = escape(&s.style),
                class = style_class(&s.style),
                language = escape(&sample.language),
                text = escape(text),
            ));
        }
        body.push_str("</section>\n");
    }
    let (words, language) = lines
        .first()
        .map_or((String::new(), "und".to_owned()), |(sample, text)| {
            (text.clone(), sample.language.clone())
        });
    // The family together: its own faces, picked the way a site's markup
    // picks them.
    let base = &specimens[0].family;
    let has = |weight: u16, italic: bool| {
        specimens
            .iter()
            .any(|s| &s.family == base && s.weight >= weight && s.italic == italic)
    };
    let together: Vec<&str> = words.split(' ').filter(|w| !w.is_empty()).collect();
    if (has(600, false) || has(1, true)) && !together.is_empty() {
        let part = |n: usize| together[n % together.len()];
        let mut text = format!("{} {} ", escape(part(0)), escape(part(1)));
        if has(600, false) {
            text.push_str(&format!("<b>{} {}</b> ", escape(part(2)), escape(part(3))));
        }
        if has(1, true) {
            text.push_str(&format!("<i>{} {}</i> ", escape(part(4)), escape(part(5))));
        }
        if has(600, true) {
            text.push_str(&format!("<b><i>{}</i></b> ", escape(part(0))));
        }
        text.push_str(&escape(part(1)));
        let joined = if lines.first().is_some_and(|(sample, _)| sample.joined) {
            " joined"
        } else {
            ""
        };
        body.push_str(&format!(
            "<section>\n<h2>Together</h2>\n<p class=\"specimen text{joined}\" lang=\"{}\">{text}</p>\n</section>\n",
            escape(&language)
        ));
    }
    html(family, &body)
}

/// A whole page around `body`, with the title `title`.
fn html(title: &str, body: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n<link rel=\"stylesheet\" href=\"{STYLESHEET}\">\n</head>\n<body>\n<main>\n{body}</main>\n<script>\n{SELF_CHECK}</script>\n</body>\n</html>\n",
        title = escape(title),
    )
}

fn title_case(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The page's self-check, which runs once the fonts have loaded. It reads
/// every joined sample's computed style, as the page's CSS left it (or a
/// site's CSS, once the sample is copied there). A finding turns the box
/// into a warning; with no finding, the box shows a quiet line.
const SELF_CHECK: &str = r#"(function () {
  "use strict";
  var box = document.getElementById("self-check");
  var faces = [];
  try { faces = JSON.parse(box.getAttribute("data-faces") || "[]"); } catch (e) { faces = []; }
  function none(value) { return value === "normal" || parseFloat(value) === 0; }
  function run(missing) {
    var found = {};
    var order = [];
    function note(kind, text) {
      if (!found[kind]) { found[kind] = { text: text, count: 0 }; order.push(kind); }
      found[kind].count += 1;
    }
    var joined = document.querySelectorAll(".joined");
    for (var i = 0; i < joined.length; i++) {
      var style = getComputedStyle(joined[i]);
      var word = "“" + joined[i].textContent.trim().slice(0, 24) + "”";
      if (!none(style.letterSpacing)) {
        note("letter-spacing", "letter-spacing is " + style.letterSpacing + " on joined text (" + word + "): every join opens by that much, and the browser stops choosing the joined forms. Set letter-spacing: normal on joined text.");
      }
      if (/none|no-contextual|no-common-ligatures/.test(style.fontVariantLigatures)) {
        note("ligatures", "font-variant-ligatures is " + style.fontVariantLigatures + " on " + word + ": the joined forms are not chosen. Set font-variant-ligatures: normal.");
      }
      if (/"(calt|curs|liga|rlig)" 0/.test(style.fontFeatureSettings)) {
        note("features", "font-feature-settings turns a feature the joins need off on " + word + " (" + style.fontFeatureSettings + ").");
      }
      if (String(style.textRendering).toLowerCase() === "optimizespeed") {
        note("rendering", "text-rendering is optimizeSpeed on " + word + ": some browsers then skip ligatures and joins. Use optimizeLegibility.");
      }
    }
    var joinsOpen = order.length > 0;
    for (var m = 0; m < missing.length; m++) {
      var face = missing[m];
      note("font-" + m, (faces.length > 1 ? "The " + face.name + " style" : "The font") + " did not load" + (face.file ? " (" + face.file + ")" : "") + ": keep the .woff2, .woff and .ttf files next to this page.");
    }
    var loaded = faces.length > 1 ? "all " + faces.length + " styles loaded" : "the font loaded";
    box.textContent = "";
    if (order.length === 0) {
      box.setAttribute("data-state", "ok");
      box.textContent = joined.length > 0
        ? "Self-check: " + loaded + "; letter-spacing is normal on all " + joined.length + " joined samples, and the joining features are on."
        : "Self-check: " + loaded + ".";
      return;
    }
    box.setAttribute("data-state", "warning");
    box.setAttribute("role", "alert");
    var title = document.createElement("strong");
    title.textContent = joinsOpen ? "Warning: readers of this page will not see the letters joined." : faces.length > 1 ? "Warning: readers of this page will not see every style of the family." : "Warning: readers of this page will not see the font.";
    box.appendChild(title);
    var list = document.createElement("ul");
    for (var k = 0; k < order.length; k++) {
      var item = document.createElement("li");
      var f = found[order[k]];
      item.textContent = f.text + (f.count > 1 ? " (" + f.count + " samples)" : "");
      list.appendChild(item);
    }
    box.appendChild(list);
  }
  // Each style asked for by its family, weight and style, as a site's
  // text asks for it: missing when no face of that weight and style loads.
  function load(face) {
    var spec = face.style + " " + face.weight + " 44px \"" + face.family + "\"";
    return document.fonts.load(spec).then(function (list) {
      for (var i = 0; i < list.length; i++) {
        if (list[i].status === "loaded" && String(list[i].weight) === String(face.weight) && list[i].style === face.style) { return null; }
      }
      return face;
    }, function () { return face; });
  }
  if (document.fonts && document.fonts.load && window.Promise) {
    Promise.all(faces.map(load)).then(function (results) {
      run(results.filter(function (f) { return f; }));
    });
  } else {
    run([]);
  }
})();
"#;

/// One declaration in a stylesheet that would space joined letters apart,
/// or stop the browser from choosing them.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CssFinding {
    /// The line that the declaration is on, counted from 1.
    pub line: usize,
    /// The rule's selector (`body`, `.title`), or `style` for an element's
    /// own `style` attribute.
    pub selector: String,
    pub property: String,
    pub value: String,
    /// What the declaration does to joined letters, in plain words.
    pub why: String,
    /// What to write instead.
    pub fix: String,
}

/// Read a stylesheet or a page, and find every declaration that would harm
/// the joins. For a page, the reader checks its `<style>` blocks and
/// `style` attributes and skips its scripts. It reports two kinds of
/// declaration:
/// - one that would open the joins (`letter-spacing`,
///   `text-justify: inter-character`);
/// - one that would stop the browser from choosing the joined forms
///   (ligatures or `calt`, `curs`, `liga`, `rlig` turned off, or
///   `text-rendering: optimizeSpeed`).
pub fn check_css(text: &str) -> Vec<CssFinding> {
    let blanked = blank(text);
    let mut findings = Vec::new();
    // Every innermost `{ … }` is a block of declarations.
    let mut opens: Vec<usize> = Vec::new();
    let bytes = blanked.as_bytes();
    let mut boundary = 0;
    for (i, b) in bytes.iter().enumerate() {
        match b {
            b'{' => {
                opens.push(i);
            }
            b'}' => {
                if let Some(open) = opens.pop() {
                    let inner = &blanked[open + 1..i];
                    if !inner.contains('{') {
                        let start = blanked[..open]
                            .rfind(['{', '}', ';', '>'])
                            .map_or(boundary, |p| p + 1);
                        let selector = blanked[start..open]
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ");
                        declarations(&blanked, open + 1, inner, &selector, &mut findings);
                    }
                }
                boundary = i + 1;
            }
            _ => {}
        }
    }
    // An element's own style attribute.
    let mut from = 0;
    while let Some(at) = blanked[from..].find("style=\"") {
        let start = from + at + "style=\"".len();
        let Some(len) = blanked[start..].find('"') else {
            break;
        };
        let inner = &blanked[start..start + len];
        declarations(&blanked, start, inner, "style", &mut findings);
        from = start + len;
    }
    findings.sort_by_key(|f| f.line);
    findings
}

/// The text, with comments and `<script>` elements replaced by spaces, so
/// that offsets (and lines) stay where they were.
fn blank(text: &str) -> String {
    let mut out: Vec<u8> = text.as_bytes().to_vec();
    let mut wipe = |open: &str, close: &str| {
        let lower = String::from_utf8_lossy(&out).to_ascii_lowercase();
        let mut from = 0;
        let mut spans = Vec::new();
        while let Some(at) = lower[from..].find(open) {
            let start = from + at;
            let end = lower[start + open.len()..]
                .find(close)
                .map_or(lower.len(), |e| start + open.len() + e + close.len());
            spans.push((start, end));
            from = end;
        }
        for (start, end) in spans {
            for b in &mut out[start..end] {
                if *b != b'\n' {
                    *b = b' ';
                }
            }
        }
    };
    wipe("/*", "*/");
    wipe("<script", "</script>");
    wipe("<!--", "-->");
    // The bytes of a multi-byte character were blanked all together or not
    // at all. A stray byte would still be replaced, not cause a failure.
    String::from_utf8_lossy(&out).into_owned()
}

fn declarations(
    text: &str,
    offset: usize,
    block: &str,
    selector: &str,
    findings: &mut Vec<CssFinding>,
) {
    let mut at = offset;
    for decl in block.split(';') {
        let here = at;
        at += decl.len() + 1;
        let Some((property, value)) = decl.split_once(':') else {
            continue;
        };
        let property = property.trim().to_ascii_lowercase();
        let value = value
            .trim()
            .trim_end_matches("!important")
            .trim()
            .to_owned();
        let lower = value.to_ascii_lowercase();
        let lead = decl.len() - decl.trim_start().len();
        let line = text[..(here + lead).min(text.len())].matches('\n').count() + 1;
        let finding = |why: &str, fix: &str| CssFinding {
            line,
            selector: selector.to_owned(),
            property: property.clone(),
            value: value.clone(),
            why: why.to_owned(),
            fix: fix.to_owned(),
        };
        let found = match property.as_str() {
            "letter-spacing" if !spacing_is_none(&lower) => Some(finding(
                "it adds space between every two letters: each join opens by that much, and browsers stop applying calt to spaced text, so the joined forms are not chosen",
                "letter-spacing: normal on joined text (space display text with a wider font instead)",
            )),
            "font-variant-ligatures"
                if lower.contains("none")
                    || lower.contains("no-contextual")
                    || lower.contains("no-common-ligatures") =>
            {
                Some(finding(
                    "it turns off the contextual alternates or ligatures the joined forms are chosen by",
                    "font-variant-ligatures: normal",
                ))
            }
            p if p.ends_with("font-feature-settings") && turns_off_joins(&lower) => Some(finding(
                "it turns off a feature joined letters need (calt picks the joined forms, curs attaches them, liga and rlig make the ligatures)",
                "leave calt, curs, liga and rlig on (\"calt\" 1)",
            )),
            "text-justify" if lower.contains("inter-character") || lower.contains("distribute") => {
                Some(finding(
                    "justifying between characters spaces the letters of a line apart, opening its joins",
                    "text-justify: inter-word (or auto)",
                ))
            }
            "text-rendering" if lower == "optimizespeed" => Some(finding(
                "some browsers skip ligatures and contextual forms for speed, so the joined forms are not chosen",
                "text-rendering: optimizeLegibility",
            )),
            _ => None,
        };
        findings.extend(found);
    }
}

/// Whether a `letter-spacing` value adds no space: `normal`, a zero length,
/// or a keyword that takes the parent's value.
fn spacing_is_none(value: &str) -> bool {
    if matches!(
        value,
        "normal" | "inherit" | "initial" | "unset" | "revert" | "revert-layer"
    ) {
        return true;
    }
    let number: String = value
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
        .collect();
    number.parse::<f64>().is_ok_and(|n| n == 0.0)
}

/// Whether `font-feature-settings` turns off one of the joining features.
fn turns_off_joins(value: &str) -> bool {
    value.split(',').any(|setting| {
        let setting = setting.trim();
        let tag = setting
            .trim_start_matches(['"', '\''])
            .get(..4)
            .unwrap_or_default();
        let rest = setting.get(6..).unwrap_or_default().trim();
        matches!(tag, "calt" | "curs" | "liga" | "rlig") && (rest == "0" || rest == "off")
    })
}

fn io_error(path: &Path, e: &std::io::Error) -> Error {
    Error::new(
        ErrorCode::Io,
        format!("cannot write the web specimen at {}: {e}", path.display()),
    )
    .with_detail("path", path.display().to_string())
    .with_hint("Choose a folder you can write to, or make it first.")
}

fn read_error(e: read_fonts::ReadError) -> Error {
    Error::new(
        ErrorCode::Format,
        format!("the built font could not be read back: {e}"),
    )
}
