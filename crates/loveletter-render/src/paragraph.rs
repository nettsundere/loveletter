//! A paragraph: text set on several lines, one under another. A line ends
//! where the text has a newline. When a width is given, a line also ends
//! wherever the next piece would run past that width. Han, kana and the other
//! scripts written without spaces wrap between any two characters. Scripts
//! written with spaces wrap at the spaces. No line starts with closing
//! punctuation or ends with opening punctuation. A word wider than the whole
//! width is cut between letters, so nothing runs past the edge.

use icu_properties::CodePointMapData;
use icu_properties::props::{EastAsianWidth, LineBreak};
use kurbo::{Affine, Rect};
use loveletter_font::{AlternateFeature, Font, Layout, Result};

use crate::scene::{Scene, SceneOptions, text_scene};

/// One laid-out line of a paragraph and the position of its baseline, in
/// font units. The first line's baseline is at 0, as for a line set on its
/// own. Each line after it sits one line height lower.
#[derive(Debug, Clone)]
pub struct ParagraphLine {
    pub layout: Layout,
    pub baseline: f64,
}

/// The text broken into lines. Every newline ends a line, and when a width
/// (in font units) is given, the lines wrap to it. Trailing spaces hang past
/// the edge and are left out of the line, as a text engine does.
pub fn break_lines(
    font: &Font,
    text: &str,
    width: Option<f64>,
    features: &[AlternateFeature],
    language: Option<&str>,
) -> Vec<Layout> {
    break_lines_by(font, text, width, features, language, &|l| l.width)
}

/// [`break_lines`], but each line is measured by `measure` instead of by its
/// width. A column's length is the sum of its glyphs' vertical advances, not
/// of their widths (see [`crate::break_columns`]). The breaking rules are the same.
pub fn break_lines_by(
    font: &Font,
    text: &str,
    width: Option<f64>,
    features: &[AlternateFeature],
    language: Option<&str>,
    measure: &dyn Fn(&Layout) -> f64,
) -> Vec<Layout> {
    // One typesetter for every try: building it reads the whole font (its
    // joins, ligatures and Indic forms), and the breaker lays the line out
    // again for every word that it tries.
    let setter = loveletter_font::Typesetter::with_features(font, features, language);
    break_lines_with(&setter, text, width, measure)
}

/// [`break_lines_by`] with a typesetter made once by the caller. A page that
/// sets many paragraphs in one font builds the typesetter once for them all.
pub fn break_lines_with(
    setter: &loveletter_font::Typesetter<'_>,
    text: &str,
    width: Option<f64>,
    measure: &dyn Fn(&Layout) -> f64,
) -> Vec<Layout> {
    let lay = |s: &str| setter.layout(s);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.strip_suffix('\r').unwrap_or(paragraph);
        let Some(width) = width else {
            lines.push(lay(paragraph));
            continue;
        };
        let mut line = String::new();
        for piece in pieces(paragraph) {
            let joined = format!("{line}{piece}");
            if line.is_empty() || measure(&lay(joined.trim_end())) <= width {
                line = joined;
                continue;
            }
            push_fitted(&mut lines, &line, width, &lay, measure);
            line = piece.to_owned();
        }
        push_fitted(&mut lines, &line, width, &lay, measure);
    }
    lines
}

/// Add `line` to `lines`, cut between letters wherever it is wider than
/// `width` (a word longer than the whole line). This way the picture never
/// runs past the edge that the caller asked for.
fn push_fitted(
    lines: &mut Vec<Layout>,
    line: &str,
    width: f64,
    lay: &impl Fn(&str) -> Layout,
    measure: &dyn Fn(&Layout) -> f64,
) {
    let mut rest = line.trim_end();
    loop {
        if measure(&lay(rest)) <= width || rest.chars().count() < 2 {
            lines.push(lay(rest));
            return;
        }
        let cut = longest_fitting(rest, width, lay, measure);
        lines.push(lay(&rest[..cut]));
        rest = &rest[cut..];
    }
}

/// Stack the lines `line_height` font units apart, with the first line's
/// baseline at 0. Draw them as one scene, framed from the first line's
/// ascender to the last line's descender, as wide as the widest line or `width`.
pub fn paragraph_scene(
    font: &Font,
    lines: &[Layout],
    line_height: f64,
    width: Option<f64>,
    opts: &SceneOptions,
) -> Result<(Scene, Vec<ParagraphLine>)> {
    let m = &font.metrics;
    let mut commands = Vec::new();
    let mut placed = Vec::new();
    let mut right = width.unwrap_or(1.0);
    for (i, layout) in lines.iter().enumerate() {
        let baseline = -line_height * i as f64;
        let scene = text_scene(font, layout, opts)?;
        let shift = Affine::translate((0.0, baseline));
        commands.extend(scene.commands.iter().map(|c| c.transformed(shift)));
        if width.is_none() {
            right = right.max(layout.width);
        }
        placed.push(ParagraphLine {
            layout: layout.clone(),
            baseline,
        });
    }
    let bottom = placed
        .last()
        .map_or(m.descender, |l| l.baseline + m.descender);
    Ok((
        Scene {
            commands,
            frame: Rect::new(0.0, bottom, right.max(1.0), m.ascender),
            labels: Vec::new(),
            em: f64::from(m.upm.max(1)),
        },
        placed,
    ))
}

/// The distance from one baseline to the next that a built font gives a
/// text engine. It is the height from ascender to descender, opened to
/// 1.2 em where it is tighter, as `font build` writes the line gap.
pub fn natural_line_height(font: &Font) -> f64 {
    let m = &font.metrics;
    (m.ascender - m.descender).max(1.2 * f64::from(m.upm.max(1)))
}

/// `line_height` (in font units) rounded to a whole number of pixels at
/// `scale` pixels per unit, as a text engine advances from one baseline to
/// the next. Every line's baseline then lands on a pixel row when the first does.
pub fn pixel_line_height(line_height: f64, scale: f64) -> f64 {
    let pixels = (line_height * scale).round().max(1.0);
    let snapped = pixels / scale;
    // The same line height, kept exact where it is already a whole number of pixels.
    if (snapped - line_height).abs() < 1e-6 {
        line_height
    } else {
        snapped
    }
}

/// The longest start of `text` that fits `width`, cut between characters
/// (never before a combining mark). It holds at least one character.
fn longest_fitting(
    text: &str,
    width: f64,
    lay: &impl Fn(&str) -> Layout,
    measure: &dyn Fn(&Layout) -> f64,
) -> usize {
    let classes = CodePointMapData::<LineBreak>::new();
    let mut best = text.chars().next().map_or(text.len(), char::len_utf8);
    for (at, ch) in text.char_indices().skip(1) {
        if matches!(classes.get(ch), LineBreak::CombiningMark | LineBreak::ZWJ) {
            continue;
        }
        if measure(&lay(&text[..at])) > width {
            break;
        }
        best = at;
    }
    best
}

/// The paragraph cut at every place where a line may end. Each piece keeps
/// the spaces after it.
fn pieces(text: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut start = 0;
    for pair in chars.windows(2) {
        let [(_, before), (at, after)] = [pair[0], pair[1]];
        if may_break(before, after) {
            out.push(&text[start..at]);
            start = at;
        }
    }
    if start < text.len() || out.is_empty() {
        out.push(&text[start..]);
    }
    out
}

/// Whether a line may end between `before` and `after`. This is a simplified
/// form of Unicode line breaking (UAX #14). It wraps ideographs and kana
/// anywhere, and other scripts after spaces and hyphens. It keeps punctuation
/// with the word that it belongs to.
fn may_break(before: char, after: char) -> bool {
    let classes = CodePointMapData::<LineBreak>::new();
    let (b, a) = (classes.get(before), classes.get(after));
    // Never before closing punctuation, a mark, a space, a joiner or a
    // character that cannot start a line (、。ー and the small kana).
    if matches!(
        a,
        LineBreak::ClosePunctuation
            | LineBreak::CloseParenthesis
            | LineBreak::Exclamation
            | LineBreak::InfixNumeric
            | LineBreak::BreakSymbols
            | LineBreak::Nonstarter
            | LineBreak::ConditionalJapaneseStarter
            | LineBreak::CombiningMark
            | LineBreak::ZWJ
            | LineBreak::Space
            | LineBreak::Glue
            | LineBreak::WordJoiner
    ) {
        return false;
    }
    // Never after opening punctuation, a joiner or a no-break space.
    if matches!(
        b,
        LineBreak::OpenPunctuation | LineBreak::Glue | LineBreak::WordJoiner | LineBreak::ZWJ
    ) {
        return false;
    }
    let wide = |c: char| {
        matches!(
            CodePointMapData::<EastAsianWidth>::new().get(c),
            EastAsianWidth::Wide | EastAsianWidth::Fullwidth
        )
    };
    matches!(
        b,
        LineBreak::Space
            | LineBreak::ZWSpace
            | LineBreak::BreakAfter
            | LineBreak::Hyphen
            | LineBreak::UnambiguousHyphen
            | LineBreak::Ideographic
            | LineBreak::ConditionalJapaneseStarter
    ) || a == LineBreak::Ideographic
        // After full-width punctuation (。」！), and before a full-width
        // opening bracket: punctuation set among ideographs.
        || wide(before)
        || (a == LineBreak::OpenPunctuation && wide(after))
}

// Why not the CLI or the UI: moves up to the CLI: `render text --width` replies with the text of
// each line, so a narrow width over 你好。「好」 and well-known can check the same breaks.
// The CLI tests in paragraph_render.rs do not wrap punctuation or a hyphen yet.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn han_wraps_anywhere_latin_at_spaces_and_punctuation_stays_put() {
        assert_eq!(pieces("我们的字"), vec!["我", "们", "的", "字"]);
        assert_eq!(pieces("one two  three"), vec!["one ", "two  ", "three"]);
        // No line starts with 。 or ends with 「.
        assert_eq!(pieces("你好。「好」"), vec!["你", "好。", "「好」"]);
        assert_eq!(pieces("well-known"), vec!["well-", "known"]);
        assert_eq!(
            pieces("中文 and 中文"),
            vec!["中", "文 ", "and ", "中", "文"]
        );
    }
}
