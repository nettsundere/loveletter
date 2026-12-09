//! The review of the whole font, remembered. `font review` and `font score`
//! review every glyph in the same way until the glyph or what it is compared
//! with changes. So each glyph's findings are kept beside the font in
//! `.loveletter/review-cache.json`, each beside the stamp of what its review
//! read (see `loveletter_font::remembered_review`). The file is keyed by the
//! version of the tool and of the review's rules. The next review takes the
//! findings of every glyph whose stamp stands, and reviews the rest. A
//! repeated command on an unchanged font reviews no glyph again. After an
//! edit to one glyph, it reviews that glyph and the glyphs that read it. A
//! rebuilt tool reviews every glyph again.
//!
//! Many processes read and write the cache at once without a lock. A review
//! is written to a file of its own and renamed into place, so a reader of the
//! store sees a whole review or none. `LOVELETTER_NO_REVIEW_CACHE` turns the
//! cache off, so that the tests can prove the skip by turning it off.

use std::path::{Path, PathBuf};

use loveletter_font::family::{StylePens, StyleWhites};
use loveletter_font::timing::timed;
use loveletter_font::{Font, GlyphReview, RememberedReview, Result};

/// The name of the environment variable that turns the cache off. When it is
/// set at all (empty or not), the review runs as if nothing was remembered.
pub const NO_CACHE_ENV: &str = "LOVELETTER_NO_REVIEW_CACHE";

/// The file that the reviews are kept in, in the `.loveletter` folder of the font.
const CACHE_FILE: &str = "review-cache.json";

/// Whether the cache is turned on.
pub fn enabled() -> bool {
    std::env::var_os(NO_CACHE_ENV).is_none()
}

/// The `.loveletter` folder of the font, beside the UFO that `source` builds from.
fn cache_dir(source: &Path) -> Option<PathBuf> {
    source
        .parent()
        .map(|dir| dir.join(loveletter_font::session::HISTORY_DIR))
}

/// What a cache file holds: the key that the reviews were made for, and the
/// reviews themselves.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved<T> {
    key: String,
    reviews: T,
}

/// The review of every glyph: remembered when the font is unchanged and the
/// cache is on, otherwise made now and remembered. The cache is only a
/// convenience, so a store that cannot be read or written is no reason to
/// fail the review.
pub fn review(font: &Font, source: &Path) -> Result<Vec<GlyphReview>> {
    timed("review: cache", || review_in(font, source))
}

/// The reviews of the Check window's job: [`review`] of the font at
/// `source`, so that after an edit the window reviews only the glyphs that
/// moved, as `font review` does. Keeping nothing, it reviewed all 27,456
/// glyphs of Sea of Love after each edit: 36 s against 5 s (item 145).
pub fn reviews_for_check(source: std::path::PathBuf) -> loveletter_font::GlyphReviews {
    Box::new(move |font: &Font| review(font, &source))
}

fn review_in(font: &Font, source: &Path) -> Result<Vec<GlyphReview>> {
    let Some(dir) = cache_dir(source).filter(|_| enabled()) else {
        return loveletter_font::review_font(font);
    };
    let key = key_for("glyph by glyph");
    let kept: Option<RememberedReview> = timed("review: read what the last review kept", || {
        recall(&dir, CACHE_FILE, &key)
    });
    let review = loveletter_font::review_font_remembering(font, kept.as_ref())?;
    // A review that took every glyph's findings from the file leaves the
    // file as it was.
    if kept.as_ref() != Some(&review.remembered) {
        timed("review: keep this review for the next", || {
            keep(&dir, CACHE_FILE, &key, &review.remembered);
        });
    }
    Ok(review.reviews)
}

/// The key that a saved review is looked up under: `what` is kept, plus
/// the version of the tool, of the review's rules (`REVIEW_RULES`) and the
/// stamp of the font crate's sources, where the review lives. Any new build
/// reviews again by itself: a rule raised by hand was once forgotten, and a
/// changed review returned the old one until the cache was turned off.
fn key_for(what: &str) -> String {
    format!(
        "{} review {} sources {} {what}",
        loveletter_font::VERSION,
        loveletter_font::review::REVIEW_RULES,
        loveletter_font::SOURCES
    )
}

fn recall<T: serde::de::DeserializeOwned>(dir: &Path, file: &str, key: &str) -> Option<T> {
    let bytes = std::fs::read(dir.join(file)).ok()?;
    let saved: Saved<T> = serde_json::from_slice(&bytes).ok()?;
    (saved.key == key).then_some(saved.reviews)
}

fn keep<T: serde::Serialize>(dir: &Path, file: &str, key: &str, reviews: &T) {
    let saved = Saved {
        key: key.to_owned(),
        reviews,
    };
    let Ok(json) = serde_json::to_vec(&saved) else {
        return;
    };
    // The folder is made only beside a font that is still there. A review
    // that finishes after its style was taken out of the family must not
    // make the style's folder again: the folder would stand in the way of
    // the style coming back on undo.
    if !dir.parent().is_some_and(Path::is_dir) {
        return;
    }
    if let Err(e) = std::fs::create_dir(dir)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return;
    }
    // Write the review to a separate file and rename it into place, so that
    // another process that reads the store sees the whole review or none.
    let aside = dir.join(format!(".{file}.{}", std::process::id()));
    if std::fs::write(&aside, json).is_ok() && std::fs::rename(&aside, dir.join(file)).is_err() {
        let _ = std::fs::remove_file(&aside);
    }
}

/// The file that a style's measures are kept in, in the `.loveletter` folder of
/// the style.
const MEASURES_FILE: &str = "style-cache.json";

/// What the review of a style beside the others of its family reads from a
/// style: its pens and the whites that each glyph keeps open.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StyleMeasures {
    pub pens: StylePens,
    pub whites: StyleWhites,
}

impl StyleMeasures {
    /// Measure every glyph of `font`.
    pub fn of(font: &Font) -> Result<Self> {
        Ok(StyleMeasures {
            pens: StylePens::of(font),
            whites: StyleWhites::of(font)?,
        })
    }
}

/// The measures of a style (see [`StyleMeasures`]), remembered beside the style
/// that `source` builds from. `files` is the digest of the style's files
/// ([`loveletter_font::FileStamps::digest`]). While no file of the style moves
/// and the tool is the same, the measures are read from the cache. Otherwise
/// `measure` measures the style, and its measures are remembered. So a review
/// of the Regular can compare its pens and whites with the Bold's without
/// reading the whole Bold every time, and without counting its own whites
/// again while its files stand.
pub fn style_measures(
    source: &Path,
    files: &str,
    measure: impl FnOnce() -> Result<StyleMeasures>,
) -> Result<StyleMeasures> {
    let dir = cache_dir(source).filter(|_| enabled() && !files.is_empty());
    let key = key_for(files);
    if let Some(dir) = &dir
        && let Some(measures) = recall(dir, MEASURES_FILE, &key)
    {
        return Ok(measures);
    }
    let measures = measure()?;
    if let Some(dir) = &dir {
        keep(dir, MEASURES_FILE, &key, &measures);
    }
    Ok(measures)
}

// Why not the CLI or the UI: the CLI can only show that a second review is skipped. The CLI
// of this build cannot make an older build's review, kept under the same tool version.
#[cfg(test)]
mod tests {
    #[test]
    fn the_key_names_the_review_rules_and_the_build() {
        let key = super::key_for("stamp");
        assert!(
            key.contains(&format!("review {}", loveletter_font::review::REVIEW_RULES)),
            "{key}"
        );
        assert!(key.contains(loveletter_font::SOURCES), "{key}");
    }
}
