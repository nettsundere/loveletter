//! Coding ligatures that keep the monospace grid.
//!
//! The contradiction: a ligature must look like one shape across several
//! characters (`->`, `!==`, `>=`), yet each character must keep its own
//! cell. The cursor, a selection and the columns of a table still need one
//! cell per character. The two demands apply at different levels: the
//! *drawing* spans the cells, and the *glyphs* do not. A code ligature is
//! drawn as one shape across its cells, but it advances one cell. Its ink
//! hangs over the cells to its right. The characters after its first one
//! become empty spacers one cell wide.
//!
//! A run of any length (`---->`, `======`, `<-->`) cannot have one glyph per
//! length. So runs are built from pieces that are drawn once: the start of a
//! run, its middle, its end, and the arrowheads that cap it. Each piece is one
//! cell wide, and its line reaches past the cell edge, so any number of
//! pieces join.
//!
//! A ligature of a word (a keyword, `return`) has the same contradiction.
//! It is as wide as its letters: one wide glyph in a proportional font, and
//! six cells in a monospace one. The two demands apply in different fonts,
//! so the font decides and nobody chooses. In a monospace font the word
//! ships as a code ligature does: its glyph advances one cell and holds the
//! drawing of the whole word, and spacers follow (see [`is_word_on_grid`]).
//! Its rules read letters, digits and the underscore around the word, and
//! the rules of the operators do not: `a->b` still forms its arrow.
//!
//! Every drawing is made from the font's own `-`, `=`, `<`, `>`, `|`, `!`,
//! `/` and `&` strokes, so it uses the font's pen. It is drawn again
//! whenever one of those letters changes (see `compose`). The rules that
//! pick the glyphs are one list. Both the feature code that goes to the
//! compiler and the layout that the apps draw read this list, so the two
//! cannot disagree.

use kurbo::{Affine, PathEl, Point, Rect, Shape as _};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::compose::Skipped;
use crate::model::{
    Font, Glyph, GlyphStatus, LigatureKind, RunPiece, RunPlace, Stroke, SvgPath, Terminal,
};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The empty glyph that holds a cell after a code ligature's first glyph.
pub const SPACER: &str = "ligature_spacer";

/// The glyphs that a run can repeat.
const RUN_GLYPHS: [&str; 2] = ["hyphen", "equal"];
/// The caps a run can have before it, and after it.
const RUN_BEFORE: [&str; 1] = ["less"];
const RUN_AFTER: [&str; 1] = ["greater"];

/// How far the line of a run piece reaches past its cell, in font units,
/// where it joins the next piece. The joining end is cut square, so two
/// pieces lie edge to edge and share only this sliver, which keeps a hair of
/// white from showing between them at any size.
///
/// The pieces used to end round and reach a whole pen width past the cell.
/// A renderer paints each glyph by itself, so the stretch that two pieces
/// shared (39% of every cell at a pen of 78) had its soft edges painted
/// twice and stood out heavier: `====` looked like a row of beads.
const RUN_SEAM: f64 = 2.0;

/// A family of the standard set, as the apps and the CLI group them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CodeFamily {
    Arrows,
    Equality,
    Comparison,
    Pipes,
    Comments,
    Logic,
}

/// The standard set: arrows, equality, comparison, pipes, comments and
/// logic, as the glyphs each one replaces.
pub fn standard_set() -> Vec<(CodeFamily, Vec<&'static str>)> {
    use CodeFamily::*;
    vec![
        (Arrows, vec!["hyphen", "greater"]),
        (Arrows, vec!["less", "hyphen"]),
        (Arrows, vec!["equal", "greater"]),
        (Arrows, vec!["less", "hyphen", "greater"]),
        (Arrows, vec!["less", "equal", "greater"]),
        (Equality, vec!["equal", "equal"]),
        (Equality, vec!["equal", "equal", "equal"]),
        (Equality, vec!["exclam", "equal"]),
        (Equality, vec!["exclam", "equal", "equal"]),
        (Comparison, vec!["less", "equal"]),
        (Comparison, vec!["greater", "equal"]),
        (Pipes, vec!["bar", "greater"]),
        (Pipes, vec!["less", "bar"]),
        (Pipes, vec!["bar", "bar"]),
        (Comments, vec!["slash", "slash"]),
        (Comments, vec!["slash", "slash", "slash"]),
        (Comments, vec!["less", "exclam"]),
        (Comments, vec!["less", "exclam", "hyphen", "hyphen"]),
        (Logic, vec!["ampersand", "ampersand"]),
    ]
}

/// The name that a code ligature of `parts` gets: `hyphen_greater.code`.
pub fn code_name(parts: &[String]) -> String {
    format!("{}.code", parts.join("_"))
}

/// The name of a run piece: `hyphen.run_start`, `greater.hyphen_run`.
pub fn piece_name(piece: &RunPiece) -> String {
    match piece.place {
        RunPlace::Start => format!("{}.run_start", piece.run),
        RunPlace::Middle => format!("{}.run_middle", piece.run),
        RunPlace::End => format!("{}.run_end", piece.run),
        RunPlace::Before | RunPlace::After => format!("{}.{}_run", piece.of, piece.run),
    }
}

/// Whether a glyph belongs to the coding ligatures: a code ligature, a run
/// piece, or the spacer. Its ink may hang past its advance by design.
pub fn is_code_glyph(glyph: &Glyph) -> bool {
    glyph.name == SPACER || glyph.run_piece.is_some() || is_code_ligature(glyph)
}

/// Whether a glyph is a code ligature (not a run piece or the spacer).
pub fn is_code_ligature(glyph: &Glyph) -> bool {
    glyph.ligature_kind == LigatureKind::Code && glyph.ligature_of.len() >= 2
}

/// The name of the class of word glyphs in the feature code. In a rule, a
/// set that holds only this name stands for every glyph of that class (see
/// [`word_glyphs`]), so the class is written once and not in every rule.
pub const WORD_CLASS: &str = "@loveletter_word_on_grid";

/// Whether a glyph is a ligature of a word: `return` drawn as one glyph,
/// which forms only where the word stands as a word.
pub fn is_word_ligature(glyph: &Glyph) -> bool {
    glyph.ligature_kind == LigatureKind::WholeWord && glyph.ligature_of.len() >= 2
}

/// Whether a ligature of a word ships on the grid, as a code ligature does:
/// its glyph advances one cell and holds the ink of the whole word, and
/// spacers follow it.
///
/// A ligature of a word is as wide as its letters. In a proportional font
/// that is one wide glyph. In a monospace font it is one cell for each
/// letter, and the cursor needs a glyph in each of them. So the same
/// ligature ships in the way that its font needs, and nobody chooses:
/// - the font is monospace;
/// - the glyph's advance is the cell (`font set-monospace` gives every
///   glyph the cell, and a ligature made in a monospace font starts with it);
/// - the font has the spacer.
///
/// A ligature that is still as wide as its letters ships as one wide glyph,
/// and `check` reports its advance with the command that fixes it.
pub fn is_word_on_grid(font: &Font, glyph: &Glyph) -> bool {
    is_word_ligature(glyph)
        && font.monospace == Some(glyph.advance)
        && font.glyphs.contains_key(SPACER)
}

/// The glyphs that count as a character of a word, in the font's order: a
/// letter, a digit, a mark on one, and a ligature whose parts are all word
/// characters (a preceding `f_i` still counts as a word). A punctuation
/// ligature, such as an emoticon, does not count.
///
/// `in_code` adds the underscore, which is a character of a name in code:
/// `return_value` and `_return` are names, not the word `return`.
pub fn word_glyphs(font: &Font, in_code: bool) -> Vec<&str> {
    let word_char =
        |c: &char| LigatureKind::is_word_char(*c) || (in_code && LigatureKind::is_name_char(*c));
    font.ordered_glyphs()
        .filter(|g| {
            g.unicodes.iter().any(word_char)
                || g.is_mark()
                || (g.ligature_of.len() >= 2
                    && g.ligature_of.iter().all(|part| {
                        font.glyphs
                            .get(part)
                            .is_some_and(|p| p.unicodes.iter().any(word_char))
                    }))
        })
        .map(|g| g.name.as_str())
        .collect()
}

/// The cell of a monospace font, or why code ligatures cannot be made in
/// this one.
pub fn cell(font: &Font) -> Result<f64> {
    font.monospace.ok_or_else(|| {
        Error::new(
            ErrorCode::Validation,
            "code ligatures keep the monospace grid, and this font is proportional",
        )
        .with_hint("Run `font set-monospace --advance 600` first, or make a plain ligature with `glyph new <name> --ligature-of`.")
    })
}

// ---------------------------------------------------------------------------
// The rules: one list for the feature code and the layout.
// ---------------------------------------------------------------------------

/// One rule of a chained lookup. It holds the glyphs before (`backtrack`,
/// taken from what the lookup already wrote), the glyph that it looks at,
/// the glyphs after (`lookahead`), and the glyph that it puts in its place.
/// A rule with no replacement keeps the glyph and stops the lookup there
/// (`ignore`).
#[derive(Debug, Clone, PartialEq)]
pub struct CodeRule<'a> {
    pub backtrack: Vec<Vec<&'a str>>,
    pub input: &'a str,
    pub lookahead: Vec<Vec<&'a str>>,
    pub by: Option<&'a str>,
}

/// The font's code ligatures and runs as chained lookups, in the order that
/// they apply: the longest ligatures first, then the runs.
#[derive(Debug, Clone, Default)]
pub struct CodeRules<'a> {
    lookups: Vec<Vec<CodeRule<'a>>>,
    /// The ligatures of words that ship on the grid (see
    /// [`is_word_on_grid`]), one lookup each. They apply before every other
    /// ligature, as a whole-word ligature does in a proportional font.
    words: Vec<Vec<CodeRule<'a>>>,
    /// The glyphs of [`WORD_CLASS`]. Empty when no rule names the class.
    word_class: std::collections::BTreeSet<&'a str>,
}

impl<'a> CodeRules<'a> {
    /// Read the rules from the font. A ligature whose parts or spacer the
    /// font lacks is left out, and so is a run that lacks a piece. `check`
    /// reports why.
    pub fn of(font: &'a Font) -> Self {
        let name = |n: &str| font.glyphs.get_key_value(n).map(|(k, _)| k.as_str());
        let mut lookups = Vec::new();
        let mut fixed: Vec<&'a Glyph> = font
            .ordered_glyphs()
            .filter(|g| is_code_ligature(g))
            .filter(|g| g.ligature_of.iter().all(|p| font.glyphs.contains_key(p)))
            .collect();
        fixed.sort_by_key(|g| std::cmp::Reverse(g.ligature_of.len()));
        // Every glyph that a code ligature or a run is made of. A ligature
        // must not apply inside a longer row of them (`--->`, `<!--`, `>>=`).
        let mut ops: Vec<&'a str> = Vec::new();
        let add_op = |n: &'a str, ops: &mut Vec<&'a str>| {
            if !ops.contains(&n) {
                ops.push(n);
            }
        };
        for g in &fixed {
            for p in &g.ligature_of {
                if let Some(p) = name(p) {
                    add_op(p, &mut ops);
                }
            }
        }
        let runs = runs_of(font);
        for run in &runs {
            add_op(run.run, &mut ops);
            for (of, _) in run.before.iter().chain(&run.after) {
                add_op(of, &mut ops);
            }
        }
        if let Some(spacer) = name(SPACER) {
            for g in fixed {
                let parts: Vec<&'a str> = g.ligature_of.iter().filter_map(|p| name(p)).collect();
                let lig = g.name.as_str();
                let mut rules = Vec::new();
                // The cells after the first become spacers. These rules come
                // first, so that nothing after a ligature's own first glyph
                // can stop them.
                for (k, part) in parts.iter().enumerate().skip(1) {
                    let mut backtrack = vec![vec![lig]];
                    backtrack.extend(std::iter::repeat_n(vec![spacer], k - 1));
                    rules.push(CodeRule {
                        backtrack,
                        input: part,
                        lookahead: Vec::new(),
                        by: Some(spacer),
                    });
                }
                let rest: Vec<Vec<&'a str>> = parts[1..].iter().map(|p| vec![*p]).collect();
                rules.push(CodeRule {
                    backtrack: vec![ops.clone()],
                    input: parts[0],
                    lookahead: rest.clone(),
                    by: None,
                });
                let mut followed = rest.clone();
                followed.push(ops.clone());
                rules.push(CodeRule {
                    backtrack: Vec::new(),
                    input: parts[0],
                    lookahead: followed,
                    by: None,
                });
                rules.push(CodeRule {
                    backtrack: Vec::new(),
                    input: parts[0],
                    lookahead: rest,
                    by: Some(lig),
                });
                lookups.push(rules);
            }
        }
        for run in runs {
            lookups.push(run.rules());
        }
        let words = Self::words_of(font);
        let word_class = if words.is_empty() {
            Default::default()
        } else {
            word_glyphs(font, true).into_iter().collect()
        };
        CodeRules {
            lookups,
            words,
            word_class,
        }
    }

    /// The rules of each ligature of a word that ships on the grid, the
    /// longest word first. A word whose letters the font lacks is left out.
    ///
    /// The rules of one word, in the order in which a lookup tries them:
    /// - each letter after the first becomes a spacer, when the ligature and
    ///   the spacers of the letters between stand before it;
    /// - the first letter stays when a word glyph stands before the word;
    /// - the first letter stays when a word glyph follows the word;
    /// - else the first letter becomes the ligature.
    fn words_of(font: &'a Font) -> Vec<Vec<CodeRule<'a>>> {
        let name = |n: &str| font.glyphs.get_key_value(n).map(|(k, _)| k.as_str());
        let Some(spacer) = name(SPACER) else {
            return Vec::new();
        };
        let mut words: Vec<&'a Glyph> = font
            .ordered_glyphs()
            .filter(|g| is_word_on_grid(font, g))
            .filter(|g| g.ligature_of.iter().all(|p| font.glyphs.contains_key(p)))
            .collect();
        words.sort_by_key(|g| std::cmp::Reverse(g.ligature_of.len()));
        words
            .into_iter()
            .map(|g| {
                let parts: Vec<&'a str> = g.ligature_of.iter().filter_map(|p| name(p)).collect();
                let lig = g.name.as_str();
                let mut rules = Vec::new();
                for (k, part) in parts.iter().enumerate().skip(1) {
                    let mut backtrack = vec![vec![lig]];
                    backtrack.extend(std::iter::repeat_n(vec![spacer], k - 1));
                    rules.push(CodeRule {
                        backtrack,
                        input: part,
                        lookahead: Vec::new(),
                        by: Some(spacer),
                    });
                }
                let rest: Vec<Vec<&'a str>> = parts[1..].iter().map(|p| vec![*p]).collect();
                rules.push(CodeRule {
                    backtrack: vec![vec![WORD_CLASS]],
                    input: parts[0],
                    lookahead: rest.clone(),
                    by: None,
                });
                let mut followed = rest.clone();
                followed.push(vec![WORD_CLASS]);
                rules.push(CodeRule {
                    backtrack: Vec::new(),
                    input: parts[0],
                    lookahead: followed,
                    by: None,
                });
                rules.push(CodeRule {
                    backtrack: Vec::new(),
                    input: parts[0],
                    lookahead: rest,
                    by: Some(lig),
                });
                rules
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.lookups.is_empty() && self.words.is_empty()
    }

    /// Apply the rules to a line of glyphs as a text engine applies the
    /// compiled lookups. The lookups run one after another, each from left
    /// to right, and the first rule that matches wins. On the left, a rule
    /// reads its context from what the lookup already wrote. On the right,
    /// it reads the glyphs as they still were.
    pub fn apply<'r>(&self, run: &mut [Option<&'r str>])
    where
        'a: 'r,
    {
        for rules in self.words.iter().chain(&self.lookups) {
            for i in 0..run.len() {
                let Some(rule) = rules.iter().find(|r| r.matches(run, i, &self.word_class)) else {
                    continue;
                };
                if let Some(by) = rule.by {
                    run[i] = Some(by);
                }
            }
        }
    }

    /// The OpenType feature code: each lookup on its own, then a `calt`
    /// feature that calls them in order. Empty when the font has no code
    /// ligatures.
    pub fn feature_code(&self) -> String {
        if self.lookups.is_empty() {
            return String::new();
        }
        let mut out = String::from("# Coding ligatures: one cell per character.\n");
        for (i, rules) in self.lookups.iter().enumerate() {
            out.push_str(&format!("lookup loveletter_code_{i} {{\n"));
            for r in rules {
                out.push_str("    ");
                out.push_str(&r.fea());
                out.push('\n');
            }
            out.push_str(&format!("}} loveletter_code_{i};\n"));
        }
        out.push_str("feature calt {\n");
        for i in 0..self.lookups.len() {
            out.push_str(&format!("    lookup loveletter_code_{i};\n"));
        }
        out.push_str("} calt;\n");
        out
    }

    /// The feature code of the ligatures of words that ship on the grid:
    /// the class of word glyphs once, each word's lookup, then a `calt`
    /// feature that calls them in order. Empty when the font has none.
    pub fn word_feature_code(&self) -> String {
        if self.words.is_empty() {
            return String::new();
        }
        let class: Vec<&str> = self.word_class.iter().copied().collect();
        let mut out = String::from("# Ligatures of words: one cell per character.\n");
        out.push_str(&format!("{WORD_CLASS} = [{}];\n", class.join(" ")));
        for (i, rules) in self.words.iter().enumerate() {
            out.push_str(&format!("lookup loveletter_word_on_grid_{i} {{\n"));
            for r in rules {
                out.push_str("    ");
                out.push_str(&r.fea());
                out.push('\n');
            }
            out.push_str(&format!("}} loveletter_word_on_grid_{i};\n"));
        }
        out.push_str("feature calt {\n");
        for i in 0..self.words.len() {
            out.push_str(&format!("    lookup loveletter_word_on_grid_{i};\n"));
        }
        out.push_str("} calt;\n");
        out
    }
}

impl<'a> CodeRule<'a> {
    fn matches(
        &self,
        run: &[Option<&'a str>],
        i: usize,
        word_class: &std::collections::BTreeSet<&'a str>,
    ) -> bool {
        let is = |at: Option<&Option<&'a str>>, set: &[&'a str]| {
            at.and_then(|n| *n).is_some_and(|n| match set {
                [WORD_CLASS] => word_class.contains(n),
                _ => set.contains(&n),
            })
        };
        if run[i] != Some(self.input) {
            return false;
        }
        let Some(start) = i.checked_sub(self.backtrack.len()) else {
            return false;
        };
        self.backtrack
            .iter()
            .enumerate()
            .all(|(k, set)| is(run.get(start + k), set))
            && self
                .lookahead
                .iter()
                .enumerate()
                .all(|(k, set)| is(run.get(i + 1 + k), set))
    }

    fn fea(&self) -> String {
        let class = |set: &[&str]| match set {
            [one] => (*one).to_owned(),
            many => format!("[{}]", many.join(" ")),
        };
        let mut words: Vec<String> = self.backtrack.iter().map(|s| class(s)).collect();
        words.push(format!("{}'", self.input));
        words.extend(self.lookahead.iter().map(|s| class(s)));
        match self.by {
            Some(by) => format!("sub {} by {by};", words.join(" ")),
            None => format!("ignore sub {};", words.join(" ")),
        }
    }
}

/// A run that the font can draw: the glyph that it repeats, its three
/// pieces, and the caps that it has before and after it.
struct Run<'a> {
    run: &'a str,
    start: &'a str,
    middle: &'a str,
    end: &'a str,
    before: Vec<(&'a str, &'a str)>,
    after: Vec<(&'a str, &'a str)>,
}

fn runs_of(font: &Font) -> Vec<Run<'_>> {
    let mut runs: Vec<Run<'_>> = Vec::new();
    let pieces: Vec<(&RunPiece, &str)> = font
        .ordered_glyphs()
        .filter_map(|g| g.run_piece.as_ref().map(|p| (p, g.name.as_str())))
        .filter(|(p, _)| font.glyphs.contains_key(&p.of) && font.glyphs.contains_key(&p.run))
        .collect();
    let find = |run: &str, place: RunPlace| {
        pieces
            .iter()
            .find(|(p, _)| p.run == run && p.place == place)
            .map(|(_, n)| *n)
    };
    let mut seen: Vec<&str> = Vec::new();
    for (p, _) in &pieces {
        if seen.contains(&p.run.as_str()) {
            continue;
        }
        seen.push(p.run.as_str());
        let (Some(start), Some(middle), Some(end)) = (
            find(&p.run, RunPlace::Start),
            find(&p.run, RunPlace::Middle),
            find(&p.run, RunPlace::End),
        ) else {
            continue;
        };
        let Some((run, _)) = font.glyphs.get_key_value(&p.run) else {
            continue;
        };
        let caps = |place: RunPlace| -> Vec<(&str, &str)> {
            pieces
                .iter()
                .filter(|(q, _)| q.run == p.run && q.place == place)
                .filter_map(|(q, n)| {
                    font.glyphs
                        .get_key_value(&q.of)
                        .map(|(of, _)| (of.as_str(), *n))
                })
                .collect()
        };
        runs.push(Run {
            run: run.as_str(),
            start,
            middle,
            end,
            before: caps(RunPlace::Before),
            after: caps(RunPlace::After),
        });
    }
    runs
}

impl<'a> Run<'a> {
    /// A run is three or more of its glyph, or two with a cap: `---`,
    /// `-->`, `<--`. Reading from left to right, the rules choose each
    /// glyph's piece from the piece before it and the glyphs after it.
    fn rules(&self) -> Vec<CodeRule<'a>> {
        let one = |n: &'a str| vec![n];
        let r = self.run;
        let mut rules = Vec::new();
        for (cap, piece) in &self.before {
            rules.push(CodeRule {
                backtrack: Vec::new(),
                input: cap,
                lookahead: vec![one(r), one(r)],
                by: Some(piece),
            });
        }
        let mut inside: Vec<&'a str> = self.before.iter().map(|(_, p)| *p).collect();
        inside.extend([self.start, self.middle]);
        let after_caps: Vec<&'a str> = self.after.iter().map(|(c, _)| *c).collect();
        rules.push(CodeRule {
            backtrack: vec![inside.clone()],
            input: r,
            lookahead: vec![one(r)],
            by: Some(self.middle),
        });
        if !after_caps.is_empty() {
            rules.push(CodeRule {
                backtrack: vec![inside.clone()],
                input: r,
                lookahead: vec![after_caps.clone()],
                by: Some(self.middle),
            });
        }
        rules.push(CodeRule {
            backtrack: vec![inside],
            input: r,
            lookahead: Vec::new(),
            by: Some(self.end),
        });
        rules.push(CodeRule {
            backtrack: Vec::new(),
            input: r,
            lookahead: vec![one(r), one(r)],
            by: Some(self.start),
        });
        if !after_caps.is_empty() {
            rules.push(CodeRule {
                backtrack: Vec::new(),
                input: r,
                lookahead: vec![one(r), after_caps],
                by: Some(self.start),
            });
        }
        for (cap, piece) in &self.after {
            rules.push(CodeRule {
                backtrack: vec![vec![self.start, self.middle]],
                input: cap,
                lookahead: Vec::new(),
                by: Some(piece),
            });
        }
        rules
    }
}

/// The feature code for the font's code ligatures and runs.
pub fn feature_code(font: &Font) -> String {
    CodeRules::of(font).feature_code()
}

// ---------------------------------------------------------------------------
// Drawing, from the font's own strokes.
// ---------------------------------------------------------------------------

const HEADS: [&str; 2] = ["less", "greater"];
const SHAFTS: [&str; 2] = ["hyphen", "equal"];

/// How a code ligature is drawn from its parts.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Recipe {
    /// A shaft of `-` or `=` running into the arrowheads at its ends.
    Arrow,
    /// `==`, `===`: lines running through every cell.
    Lines,
    /// `!=`, `!==`: the lines with a slash through them.
    NotEqual,
    /// `<=`, `>=`: the angle above a bar, across both cells.
    Comparison,
    /// `|>`: the bar closing the angle into a triangle.
    PipeRight,
    /// `<|`: the same, mirrored.
    PipeLeft,
    /// `//`, `||`, `&&`: the same glyph drawn closer together.
    Closer,
    /// `<!`, `<!--`: the `<` with a short shaft running to the `!`, the
    /// rest side by side.
    Comment,
    /// Anything else: the parts side by side, a row of `-` or `=` joined.
    SideBySide,
}

fn recipe(parts: &[&str]) -> Recipe {
    let n = parts.len();
    let first = parts[0];
    let last = parts[n - 1];
    match parts {
        ["less" | "greater", "equal"] => return Recipe::Comparison,
        ["bar", "greater"] => return Recipe::PipeRight,
        ["less", "bar"] => return Recipe::PipeLeft,
        ["less", "exclam", ..] => return Recipe::Comment,
        _ => {}
    }
    if parts.iter().all(|p| *p == "equal") {
        return Recipe::Lines;
    }
    if first == "exclam" && parts[1..].iter().all(|p| *p == "equal") {
        return Recipe::NotEqual;
    }
    let left = usize::from(first == "less");
    let right = usize::from(last == "greater");
    if left + right > 0 && n > left + right {
        let middle = &parts[left..n - right];
        if SHAFTS.contains(&middle[0]) && middle.iter().all(|p| *p == middle[0]) {
            return Recipe::Arrow;
        }
    }
    if parts.iter().all(|p| *p == first) && !SHAFTS.contains(&first) && !HEADS.contains(&first) {
        return Recipe::Closer;
    }
    Recipe::SideBySide
}

/// What the drawing code needs: the cell, the pen, and the font's lines.
struct Frame {
    cell: f64,
    pen: f64,
}

/// `part`'s strokes in cell `i`, their ids prefixed with the place.
fn placed(font: &Font, part: &str, i: usize, cell: f64) -> Result<Vec<Stroke>> {
    let glyph = font.glyphs.get(part).ok_or_else(|| {
        Error::new(
            ErrorCode::NotFound,
            format!("the font has no `{part}` to draw a code ligature from"),
        )
        .with_detail("glyph", part)
        .with_hint(format!(
            "Add `{part}` first, e.g. with `font add-template latin-basic`."
        ))
    })?;
    // The coding ligatures redraw strokes. A part that also draws shapes or
    // places marks is refused, so that it is not drawn without them.
    let strokes = crate::parts::Drawing::of(font, glyph).strokes_alone(part, "a code ligature")?;
    if strokes.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{part}` has no strokes to draw a code ligature from"),
        )
        .with_detail("glyph", part)
        .with_hint(format!("Draw `{part}` with `glyph set-skeleton` first.")));
    }
    let shift = Affine::translate((cell * i as f64, 0.0));
    strokes
        .into_iter()
        .map(|mut s| {
            s.id = format!("p{}-{}", i + 1, s.id);
            s.skeleton = SvgPath::from_bezpath(&(shift * s.skeleton.to_bezpath()?));
            Ok(s)
        })
        .collect()
}

/// A stroke that is one straight horizontal line: its height and its ends,
/// left first.
fn horizontal(stroke: &Stroke) -> Option<(f64, f64, f64)> {
    let path = stroke.skeleton.to_bezpath().ok()?;
    let els = path.elements();
    let (a, b) = match els {
        [PathEl::MoveTo(a), PathEl::LineTo(b)] => (*a, *b),
        _ => return None,
    };
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    if dx.abs() < 1.0 || dy.abs() > dx.abs() * 0.2 {
        return None;
    }
    let y = (a.y + b.y) / 2.0;
    Some((y, a.x.min(b.x), a.x.max(b.x)))
}

/// Redraw a horizontal stroke from `x0` to `x1` at `y`, keeping its
/// direction, its ends and its pen.
fn set_line(stroke: &mut Stroke, x0: f64, x1: f64, y: f64) {
    let leftward = stroke
        .skeleton
        .to_bezpath()
        .ok()
        .and_then(|p| match p.elements() {
            [PathEl::MoveTo(a), PathEl::LineTo(b)] => Some(b.x < a.x),
            _ => None,
        })
        .unwrap_or(false);
    let (from, to) = if leftward { (x1, x0) } else { (x0, x1) };
    stroke.skeleton = SvgPath::new(format!(
        "M {} {} L {} {}",
        num(from),
        num(y),
        num(to),
        num(y)
    ));
}

/// A straight stroke from `a` to `b` drawn like `like` (its role, ends and
/// width), named `id`.
fn line_like(like: &Stroke, id: &str, a: Point, b: Point) -> Stroke {
    let mut s = like.clone();
    s.id = id.to_owned();
    s.skeleton = SvgPath::new(format!(
        "M {} {} L {} {}",
        num(a.x),
        num(a.y),
        num(b.x),
        num(b.y)
    ));
    s
}

fn num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

/// The skeletons flattened to points, one polyline per subpath.
fn polylines(strokes: &[Stroke]) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    for s in strokes {
        let Ok(path) = s.skeleton.to_bezpath() else {
            continue;
        };
        let mut line: Vec<Point> = Vec::new();
        kurbo::flatten(path, 0.5, |el| match el {
            PathEl::MoveTo(p) => {
                if line.len() > 1 {
                    out.push(std::mem::take(&mut line));
                }
                line.clear();
                line.push(p);
            }
            PathEl::LineTo(p) => line.push(p),
            PathEl::ClosePath => {
                if let Some(first) = line.first().copied() {
                    line.push(first);
                }
            }
            _ => {}
        });
        if line.len() > 1 {
            out.push(line);
        }
    }
    out
}

/// Where the skeletons cross the height `y`.
fn crossings(strokes: &[Stroke], y: f64) -> Vec<f64> {
    let mut xs = Vec::new();
    for line in polylines(strokes) {
        for w in line.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a.y - y) * (b.y - y) <= 0.0 && (a.y - b.y).abs() > 1e-9 {
                let t = (y - a.y) / (b.y - a.y);
                xs.push(a.x + t * (b.x - a.x));
            } else if (a.y - y).abs() < 1e-9 && (b.y - y).abs() < 1e-9 {
                xs.push(a.x);
                xs.push(b.x);
            }
        }
    }
    xs
}

/// The point of the skeletons furthest right (or left): an arrowhead's tip.
fn tip(strokes: &[Stroke], rightmost: bool) -> Option<Point> {
    polylines(strokes).into_iter().flatten().reduce(|best, p| {
        let further = if rightmost {
            p.x > best.x
        } else {
            p.x < best.x
        };
        if further { p } else { best }
    })
}

fn bounds(strokes: &[Stroke]) -> Option<Rect> {
    strokes
        .iter()
        .filter_map(|s| s.skeleton.to_bezpath().ok())
        .map(|p| p.bounding_box())
        .reduce(|a, b| a.union(b))
}

fn transform(strokes: &mut [Stroke], affine: Affine) -> Result<()> {
    for s in strokes {
        s.skeleton = SvgPath::from_bezpath(&(affine * s.skeleton.to_bezpath()?));
    }
    Ok(())
}

/// Join the horizontal strokes of a row of the same `-` or `=` in
/// consecutive cells into one line per track (top to bottom). Each line runs
/// from the start of the first cell to the end of the last. Other strokes
/// stay as drawn.
fn joined_tracks(cells: Vec<Vec<Stroke>>) -> (Vec<Stroke>, Vec<Stroke>) {
    let mut tracks: Vec<Stroke> = Vec::new();
    let mut others: Vec<Stroke> = Vec::new();
    let mut span: Vec<(f64, f64, f64)> = Vec::new();
    for (i, strokes) in cells.into_iter().enumerate() {
        let mut lines: Vec<(Stroke, (f64, f64, f64))> = Vec::new();
        for s in strokes {
            match horizontal(&s) {
                Some(h) => lines.push((s, h)),
                None => others.push(s),
            }
        }
        lines.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        for (k, (s, h)) in lines.into_iter().enumerate() {
            if i == 0 {
                tracks.push(s);
                span.push(h);
            } else if let Some(sp) = span.get_mut(k) {
                sp.2 = sp.2.max(h.2);
            } else {
                others.push(s);
            }
        }
    }
    for (s, (y, x0, x1)) in tracks.iter_mut().zip(&span) {
        set_line(s, *x0, *x1, *y);
    }
    (tracks, others)
}

/// Run each track into the arrowhead. The head moves so that its tip is
/// level with the middle of the tracks. Each track reaches the head's
/// skeleton and stops half a pen short, so that its end stays inside the
/// head's ink. `right` is whether the head is on the right.
fn into_head(tracks: &mut [Stroke], head: &mut [Stroke], right: bool, pen: f64) -> Result<()> {
    let ys: Vec<f64> = tracks
        .iter()
        .filter_map(|s| horizontal(s).map(|h| h.0))
        .collect();
    if ys.is_empty() {
        return Ok(());
    }
    let mid = ys.iter().sum::<f64>() / ys.len() as f64;
    if let Some(t) = tip(head, right) {
        transform(head, Affine::translate((0.0, mid - t.y)))?;
    }
    let Some(t) = tip(head, right) else {
        return Ok(());
    };
    for s in tracks {
        let Some((y, x0, x1)) = horizontal(s) else {
            continue;
        };
        let xs = crossings(head, y);
        if right {
            let target = xs
                .iter()
                .copied()
                .filter(|x| *x > x0)
                .reduce(f64::min)
                .unwrap_or(t.x);
            set_line(s, x0, (target - pen * 0.5).max(x1), y);
        } else {
            let target = xs
                .iter()
                .copied()
                .filter(|x| *x < x1)
                .reduce(f64::max)
                .unwrap_or(t.x);
            set_line(s, (target + pen * 0.5).min(x0), x1, y);
        }
    }
    Ok(())
}

/// The lines of `=`: their heights, top first, and their ends in its cell.
fn equal_lines(font: &Font, cell: f64) -> Result<(Vec<f64>, f64, f64, Stroke)> {
    let strokes = placed(font, "equal", 0, cell)?;
    let mut lines: Vec<(f64, f64, f64, Stroke)> = strokes
        .into_iter()
        .filter_map(|s| horizontal(&s).map(|(y, a, b)| (y, a, b, s)))
        .collect();
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let Some((_, x0, x1, like)) = lines.first().cloned() else {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font's `=` has no straight lines to draw from",
        )
        .with_detail("glyph", "equal"));
    };
    Ok((lines.iter().map(|l| l.0).collect(), x0, x1, like))
}

/// The heights of `count` lines spaced like the font's `=`, centred where
/// its lines are. Two lines keep the heights of the `=` itself. Three lines
/// have the same middle, and their spacing keeps the white between them at
/// least a pen wide.
fn line_heights(ys: &[f64], count: usize, pen: f64) -> Vec<f64> {
    let mid = ys.iter().sum::<f64>() / ys.len().max(1) as f64;
    let gap = match ys {
        [top, .., bottom] => top - bottom,
        _ => pen * 2.0,
    };
    if count == 2 {
        return vec![mid + gap / 2.0, mid - gap / 2.0];
    }
    let step = (gap * 0.8).max(pen * 1.9);
    let first = mid + step * (count as f64 - 1.0) / 2.0;
    (0..count).map(|k| first - step * k as f64).collect()
}

/// The slope of the font's `/` (run over rise), for a slash through `=`.
fn slash_slope(font: &Font, cell: f64) -> f64 {
    placed(font, "slash", 0, cell)
        .ok()
        .and_then(|s| {
            let b = bounds(&s)?;
            (b.height() > 1.0).then(|| b.width() / b.height())
        })
        .map_or(0.4, |s| (s * 0.8).clamp(0.2, 0.6))
}

/// Draw the code ligature of `parts` from the font's own strokes, at one
/// cell's advance with its ink across `parts.len()` cells.
pub fn draw(font: &Font, name: &str, parts: &[String]) -> Result<Glyph> {
    let cell = cell(font)?;
    if parts.len() < 2 {
        return Err(Error::new(
            ErrorCode::Validation,
            "a code ligature is made of two or more glyphs",
        )
        .with_hint(
            "Pass the glyphs it replaces in order, e.g. `--code-ligature-of hyphen,greater`.",
        ));
    }
    let lead = font.glyphs.get(&parts[0]).ok_or_else(|| {
        Error::new(
            ErrorCode::NotFound,
            format!(
                "the font has no `{}` to draw a code ligature from",
                parts[0]
            ),
        )
        .with_detail("glyph", parts[0].as_str())
    })?;
    let frame = Frame {
        cell,
        pen: font.pen_of(lead).width,
    };
    let names: Vec<&str> = parts.iter().map(String::as_str).collect();
    let strokes = match recipe(&names) {
        Recipe::Arrow => arrow(font, &names, &frame)?,
        Recipe::Lines => lines(font, names.len(), false, &frame)?,
        Recipe::NotEqual => lines(font, names.len(), true, &frame)?,
        Recipe::Comparison => comparison(font, names[0], &frame)?,
        Recipe::PipeRight => pipe(font, true, &frame)?,
        Recipe::PipeLeft => pipe(font, false, &frame)?,
        Recipe::Closer => closer(font, &names, &frame)?,
        Recipe::Comment => comment(font, &names, &frame)?,
        Recipe::SideBySide => side_by_side(font, &names, &frame)?,
    };
    let mut glyph = finish(font, name, lead, strokes, cell)?;
    glyph.ligature_of = parts.to_vec();
    glyph.ligature_kind = LigatureKind::Code;
    Ok(glyph)
}

/// The glyph drawn from `strokes` with `lead`'s pen. Its outline is
/// expanded, so that the glyph can go into the font as it is.
fn finish(font: &Font, name: &str, lead: &Glyph, strokes: Vec<Stroke>, cell: f64) -> Result<Glyph> {
    let mut glyph = Glyph::new(name, Vec::new(), cell);
    glyph.status = match lead.status {
        GlyphStatus::Placeholder => GlyphStatus::Placeholder,
        _ => GlyphStatus::Derived,
    };
    glyph.pen = lead.pen.clone();
    glyph.pen_scale = lead.pen_scale;
    glyph.strokes = strokes;
    glyph.composed = true;
    glyph.outline = crate::expand::expand_glyph(
        &glyph,
        font.style_of(&glyph),
        &font.metrics,
        &crate::expand::ExpandOptions::default(),
    )?;
    Ok(glyph)
}

fn arrow(font: &Font, parts: &[&str], f: &Frame) -> Result<Vec<Stroke>> {
    let n = parts.len();
    let left = parts[0] == "less";
    let right = parts[n - 1] == "greater";
    let from = usize::from(left);
    let to = n - usize::from(right);
    let cells = (from..to)
        .map(|i| placed(font, parts[i], i, f.cell))
        .collect::<Result<Vec<_>>>()?;
    let (mut tracks, others) = joined_tracks(cells);
    let mut out = Vec::new();
    if left {
        let mut head = placed(font, parts[0], 0, f.cell)?;
        into_head(&mut tracks, &mut head, false, f.pen)?;
        out.extend(head);
    }
    if right {
        let mut head = placed(font, parts[n - 1], n - 1, f.cell)?;
        into_head(&mut tracks, &mut head, true, f.pen)?;
        out.extend(head);
    }
    out.extend(tracks);
    out.extend(others);
    Ok(out)
}

fn lines(font: &Font, n: usize, slashed: bool, f: &Frame) -> Result<Vec<Stroke>> {
    let (ys, x0, x1, like) = equal_lines(font, f.cell)?;
    let count = if n >= 3 { 3 } else { 2 };
    let heights = line_heights(&ys, count, f.pen);
    let right = x1 + f.cell * (n as f64 - 1.0);
    // The lines of every row run through, `==` among them. It used to stay
    // two bars with a pen width of white between them, as Cascadia draws
    // it; the owner read that as two equals signs, no ligature (2026-11-24).
    // `=` and `==` now differ by length, as `-` and `--` do.
    let gaps: Vec<(f64, f64)> = vec![(x0, right)];
    let mut out: Vec<Stroke> = Vec::new();
    for (k, y) in heights.iter().enumerate() {
        for (j, (a, b)) in gaps.iter().enumerate() {
            out.push(line_like(
                &like,
                &format!("line{}-{}", k + 1, j + 1),
                Point::new(*a, *y),
                Point::new(*b, *y),
            ));
        }
    }
    if slashed {
        let like = placed(font, "exclam", 0, f.cell)
            .ok()
            .and_then(|s| {
                s.into_iter().max_by(|a, b| {
                    let h =
                        |s: &Stroke| bounds(std::slice::from_ref(s)).map_or(0.0, |b| b.height());
                    h(a).total_cmp(&h(b))
                })
            })
            .unwrap_or_else(|| like.clone());
        let mid = heights.iter().sum::<f64>() / heights.len() as f64;
        let spread =
            heights.first().copied().unwrap_or(mid) - heights.last().copied().unwrap_or(mid);
        // As tall as a slash through the lines would be in running text:
        // well past the lines, by most of the x-height on either side.
        let h = (spread / 2.0 + f.pen * 2.0).max(font.metrics.x_height * 0.6);
        let slope = slash_slope(font, f.cell);
        let cx = f.cell * n as f64 / 2.0;
        out.push(line_like(
            &like,
            "slash",
            Point::new(cx - h * slope, mid - h),
            Point::new(cx + h * slope, mid + h),
        ));
    }
    Ok(out)
}

fn comparison(font: &Font, head: &str, f: &Frame) -> Result<Vec<Stroke>> {
    let mut angle = placed(font, head, 0, f.cell)?;
    let Some(b) = bounds(&angle) else {
        return side_by_side(font, &[head, "equal"], f);
    };
    let (ys, _, _, like) = equal_lines(font, f.cell)?;
    let gap = match ys.as_slice() {
        [top, .., bottom] => top - bottom,
        _ => f.pen * 2.0,
    };
    // The angle keeps its full height and is raised a little. The bar sits
    // one line gap under it, so the sign is as large as Cascadia draws it.
    let lift = gap * 0.35;
    let under = (gap * 0.6).max(f.pen * 1.6);
    let bar_y = b.y0 + lift - under;
    let width = (b.width() * 1.3)
        .min(f.cell * 2.0 - f.pen * 2.0)
        .max(b.width());
    let target = Rect::new(
        f.cell - width / 2.0,
        b.y0 + lift,
        f.cell + width / 2.0,
        b.y1 + lift,
    );
    let fit = Affine::translate((target.x0, target.y0))
        * Affine::scale_non_uniform(
            target.width() / b.width().max(1.0),
            target.height() / b.height().max(1.0),
        )
        * Affine::translate((-b.x0, -b.y0));
    transform(&mut angle, fit)?;
    angle.push(line_like(
        &like,
        "bar",
        Point::new(target.x0, bar_y),
        Point::new(target.x1, bar_y),
    ));
    Ok(angle)
}

fn comment(font: &Font, parts: &[&str], f: &Frame) -> Result<Vec<Stroke>> {
    let mut head = placed(font, "less", 0, f.cell)?;
    let bang = placed(font, "exclam", 1, f.cell)?;
    let mut out = Vec::new();
    // The shaft: the font's `-` from the `<`'s tip to just short of the `!`.
    if let (Some(dash), Some(bb)) = (
        placed(font, "hyphen", 0, f.cell)
            .ok()
            .and_then(|s| s.into_iter().find(|s| horizontal(s).is_some())),
        bounds(&bang),
    ) {
        let end = (bb.x0 + bb.x1) / 2.0 - f.pen * 1.5;
        let y = tip(&head, false).map_or(0.0, |t| t.y);
        let mut shaft = vec![line_like(
            &dash,
            "shaft",
            Point::new(end - 2.0, y),
            Point::new(end, y),
        )];
        into_head(&mut shaft, &mut head, false, f.pen)?;
        out.extend(shaft);
    }
    // The dashes after it start as close to the `!` as the shaft ends.
    let mut rest = side_by_side_from(font, parts, 2, f)?;
    if let Some(bb) = bounds(&bang) {
        let start = (bb.x0 + bb.x1) / 2.0 + f.pen * 1.5;
        if let Some(dash) = rest.first_mut()
            && let Some((y, x0, x1)) = horizontal(dash)
            && x0 > start
        {
            set_line(dash, start, x1, y);
        }
    }
    out.extend(head);
    out.extend(bang);
    out.extend(rest);
    Ok(out)
}

fn pipe(font: &Font, right: bool, f: &Frame) -> Result<Vec<Stroke>> {
    let (head_cell, bar_cell) = if right { (1, 0) } else { (0, 1) };
    let mut head = placed(
        font,
        if right { "greater" } else { "less" },
        head_cell,
        f.cell,
    )?;
    let bar = placed(font, "bar", bar_cell, f.cell)?;
    let (Some(hb), Some(bb)) = (bounds(&head), bounds(&bar)) else {
        return Ok(head);
    };
    let bar_x = (bb.x0 + bb.x1) / 2.0;
    // The angle opens out to the bar: its open side moves to the bar, and
    // its tip stays where it is.
    let (open, tip_x) = if right {
        (hb.x0, hb.x1)
    } else {
        (hb.x1, hb.x0)
    };
    let scale = (tip_x - bar_x) / (tip_x - open);
    let fit = Affine::translate((tip_x, 0.0))
        * Affine::scale_non_uniform(scale, 1.0)
        * Affine::translate((-tip_x, 0.0));
    transform(&mut head, fit)?;
    let like = bar.into_iter().next().ok_or_else(|| {
        Error::new(
            ErrorCode::Validation,
            "glyph `bar` has no strokes to draw from",
        )
    })?;
    head.push(line_like(
        &like,
        "bar",
        Point::new(bar_x, hb.y1),
        Point::new(bar_x, hb.y0),
    ));
    Ok(head)
}

fn closer(font: &Font, parts: &[&str], f: &Frame) -> Result<Vec<Stroke>> {
    let n = parts.len() as f64;
    let centre = f.cell * n / 2.0;
    let mut out = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let mut strokes = placed(font, part, i, f.cell)?;
        let own = f.cell * (i as f64 + 0.5);
        transform(
            &mut strokes,
            Affine::translate(((centre - own) * 0.35, 0.0)),
        )?;
        out.extend(strokes);
    }
    Ok(out)
}

fn side_by_side(font: &Font, parts: &[&str], f: &Frame) -> Result<Vec<Stroke>> {
    side_by_side_from(font, parts, 0, f)
}

/// [`side_by_side`] for the parts from `start` on, each in its own cell.
fn side_by_side_from(font: &Font, parts: &[&str], start: usize, f: &Frame) -> Result<Vec<Stroke>> {
    let mut out = Vec::new();
    let mut i = start;
    while i < parts.len() {
        let mut j = i + 1;
        if SHAFTS.contains(&parts[i]) {
            while j < parts.len() && parts[j] == parts[i] {
                j += 1;
            }
        }
        let cells = (i..j)
            .map(|k| placed(font, parts[k], k, f.cell))
            .collect::<Result<Vec<_>>>()?;
        if j - i > 1 {
            let (tracks, others) = joined_tracks(cells);
            out.extend(tracks);
            out.extend(others);
        } else {
            out.extend(cells.into_iter().flatten());
        }
        i = j;
    }
    Ok(out)
}

/// Draw a run piece from the font's own strokes: one cell, with its line
/// reaching a pen width past the cell edge on the sides where it joins.
pub fn draw_piece(font: &Font, piece: &RunPiece) -> Result<Glyph> {
    let cell = cell(font)?;
    let run_glyph = font.glyphs.get(&piece.run).ok_or_else(|| {
        Error::new(
            ErrorCode::NotFound,
            format!("the font has no `{}` to draw a run from", piece.run),
        )
        .with_detail("glyph", piece.run.as_str())
    })?;
    let pen = font.pen_of(run_glyph).width;
    let reach = RUN_SEAM;
    let (mut tracks, others) = joined_tracks(vec![placed(font, &piece.run, 0, cell)?]);
    if tracks.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{}` has no straight lines to run", piece.run),
        )
        .with_detail("glyph", piece.run.as_str()));
    }
    let mut out = Vec::new();
    for s in &mut tracks {
        let Some((y, x0, x1)) = horizontal(s) else {
            continue;
        };
        let (a, b) = match piece.place {
            RunPlace::Start => (x0, cell + reach),
            RunPlace::Middle => (-reach, cell + reach),
            RunPlace::End => (-reach, x1),
            // A capped end shares its cell with the head. The line starts
            // at the cell edge, and `into_head` runs it into the head.
            RunPlace::Before => (cell + reach - 2.0, cell + reach),
            RunPlace::After => (-reach, -reach + 2.0),
        };
        set_line(s, a, b, y);
        // The ends that join another piece are cut square at the seam.
        let (left_joins, right_joins) = match piece.place {
            RunPlace::Start | RunPlace::Before => (false, true),
            RunPlace::Middle => (true, true),
            RunPlace::End | RunPlace::After => (true, false),
        };
        let leftward = s
            .skeleton
            .to_bezpath()
            .ok()
            .and_then(|p| match p.elements() {
                [PathEl::MoveTo(from), PathEl::LineTo(to)] => Some(to.x < from.x),
                _ => None,
            })
            .unwrap_or(false);
        let (start_joins, end_joins) = if leftward {
            (right_joins, left_joins)
        } else {
            (left_joins, right_joins)
        };
        if start_joins {
            s.start = Some(Terminal::Butt);
        }
        if end_joins {
            s.end = Some(Terminal::Butt);
        }
    }
    match piece.place {
        RunPlace::Before | RunPlace::After => {
            let right = piece.place == RunPlace::After;
            let mut head = placed(font, &piece.of, 0, cell)?;
            into_head(&mut tracks, &mut head, right, pen)?;
            out.extend(head);
        }
        _ => out.extend(others),
    }
    out.extend(tracks);
    let lead = if matches!(piece.place, RunPlace::Before | RunPlace::After) {
        font.glyphs.get(&piece.of).unwrap_or(run_glyph)
    } else {
        run_glyph
    };
    let mut glyph = finish(font, &piece_name(piece), lead, out, cell)?;
    glyph.run_piece = Some(piece.clone());
    Ok(glyph)
}

/// Draw a code glyph again from the font's current letters, keeping what is
/// not its drawing (its name, code points, anchors).
pub fn redraw(font: &Font, prev: &Glyph) -> Result<Glyph> {
    let mut glyph = match &prev.run_piece {
        Some(piece) => draw_piece(font, piece)?,
        None => draw(font, &prev.name, &prev.ligature_of)?,
    };
    glyph.name = prev.name.clone();
    glyph.unicodes = prev.unicodes.clone();
    glyph.anchors = prev.anchors.clone();
    Ok(glyph)
}

/// Draw every composed code glyph again and give the spacer the cell. After
/// the cell changes, each glyph is drawn from its letters as they now are.
pub(crate) fn redraw_all(font: &mut Font) -> Result<()> {
    let Some(cell) = font.monospace else {
        return Ok(());
    };
    let names: Vec<String> = font
        .ordered_glyphs()
        .filter(|g| g.composed && (is_code_ligature(g) || g.run_piece.is_some()))
        .map(|g| g.name.clone())
        .collect();
    for name in names {
        let Some(prev) = font.glyphs.get(&name).cloned() else {
            continue;
        };
        // When a letter can no longer be drawn, the glyph stays as it was,
        // and `check` names what is missing.
        if let Ok(glyph) = redraw(font, &prev) {
            font.insert_glyph(glyph);
        }
    }
    if let Some(spacer) = font.glyphs.get_mut(SPACER) {
        spacer.advance = cell;
    }
    Ok(())
}

pub(crate) fn spacer(cell: f64) -> Glyph {
    let mut glyph = Glyph::new(SPACER, Vec::new(), cell);
    glyph.status = GlyphStatus::Derived;
    glyph
}

/// The result of adding code ligatures: one batch that adds or replaces
/// each glyph that it could draw, and the glyphs that it could not draw,
/// with the reason.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeAddition {
    pub op: Op,
    pub added: Vec<String>,
    pub replaced: Vec<String>,
    pub skipped: Vec<Skipped>,
}

/// One code ligature of `parts` named `name` (by default `hyphen_greater.code`),
/// with the spacer if the font has none yet, in one undo step.
pub fn new_code_ligature_op(
    font: &Font,
    name: Option<&str>,
    parts: &[String],
) -> Result<CodeAddition> {
    let name = name.map_or_else(|| code_name(parts), str::to_owned);
    crate::model::validate_glyph_name(&name)?;
    if font.glyphs.contains_key(&name) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` already exists"),
        )
        .with_detail("glyph", name.as_str())
        .with_hint("Pick another name, or delete it first with `glyph delete`."));
    }
    let glyph = draw(font, &name, parts)?;
    let mut ops = Vec::new();
    let mut added = Vec::new();
    if !font.glyphs.contains_key(SPACER) {
        ops.push(Op::RestoreGlyph {
            glyph: spacer(glyph.advance),
        });
        added.push(SPACER.to_owned());
    }
    ops.push(Op::RestoreGlyph { glyph });
    added.push(name.clone());
    Ok(CodeAddition {
        op: Op::Batch {
            label: Some(format!("new code ligature {name} of {}", parts.join(" "))),
            ops,
        },
        added,
        replaced: Vec::new(),
        skipped: Vec::new(),
    })
}

/// The standard set (see [`standard_set`]) and the runs of `-` and `=`,
/// drawn from the font's own strokes, in one undo step. A glyph that is
/// already in the font is drawn again, and undo brings the old one back. A
/// glyph whose letters the font lacks is skipped with the reason.
pub fn add_standard_set(font: &Font) -> Result<CodeAddition> {
    let cell = cell(font)?;
    let mut ops = Vec::new();
    let mut added = Vec::new();
    let mut replaced = Vec::new();
    let mut skipped = Vec::new();
    let mut take = |glyph: Result<Glyph>, name: String, ops: &mut Vec<Op>| match glyph {
        Ok(mut glyph) => {
            if let Some(old) = font.glyphs.get(&name) {
                glyph.unicodes = old.unicodes.clone();
                glyph.anchors = old.anchors.clone();
                replaced.push(name);
            } else {
                added.push(name);
            }
            ops.push(Op::RestoreGlyph { glyph });
        }
        Err(e) => skipped.push(Skipped {
            glyph: name,
            reason: e.message,
        }),
    };
    if !font.glyphs.contains_key(SPACER) {
        take(Ok(spacer(cell)), SPACER.to_owned(), &mut ops);
    }
    for (_, parts) in standard_set() {
        let parts: Vec<String> = parts.iter().map(|p| (*p).to_owned()).collect();
        let name = code_name(&parts);
        take(draw(font, &name, &parts), name, &mut ops);
    }
    for run in RUN_GLYPHS {
        if !font.glyphs.contains_key(run) {
            continue;
        }
        let mut pieces: Vec<RunPiece> = [RunPlace::Start, RunPlace::Middle, RunPlace::End]
            .into_iter()
            .map(|place| RunPiece {
                of: run.to_owned(),
                run: run.to_owned(),
                place,
            })
            .collect();
        for (caps, place) in [(RUN_BEFORE, RunPlace::Before), (RUN_AFTER, RunPlace::After)] {
            for cap in caps {
                if font.glyphs.contains_key(cap) {
                    pieces.push(RunPiece {
                        of: cap.to_owned(),
                        run: run.to_owned(),
                        place,
                    });
                }
            }
        }
        for piece in pieces {
            let name = piece_name(&piece);
            take(draw_piece(font, &piece), name, &mut ops);
        }
    }
    if ops.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "no code ligature could be drawn from this font",
        )
        .with_detail("skipped", serde_json::to_value(&skipped).unwrap_or_default())
        .with_hint("Add the punctuation they are drawn from (`-`, `=`, `<`, `>`, `|`, `!`, `/`, `&`), e.g. with `font add-template latin-basic`."));
    }
    Ok(CodeAddition {
        op: Op::Batch {
            label: Some("add code ligatures".into()),
            ops,
        },
        added,
        replaced,
        skipped,
    })
}

/// Which family of the standard set a code glyph belongs to, for grouping
/// it in the glyph grid: runs count as arrows.
pub fn family_of(glyph: &Glyph) -> Option<CodeFamily> {
    if glyph.run_piece.is_some() {
        return Some(CodeFamily::Arrows);
    }
    if !is_code_ligature(glyph) {
        return None;
    }
    let parts: Vec<&str> = glyph.ligature_of.iter().map(String::as_str).collect();
    standard_set()
        .into_iter()
        .find(|(_, p)| *p == parts)
        .map(|(family, _)| family)
}

/// The font's coding glyphs grouped the way the glyph grid shows them: the
/// spacer, then each family of the standard set in turn (runs with the
/// arrows), then any other code ligature, each group in the font's order.
pub fn grouped(font: &Font) -> Vec<&Glyph> {
    let families = [
        CodeFamily::Arrows,
        CodeFamily::Equality,
        CodeFamily::Comparison,
        CodeFamily::Pipes,
        CodeFamily::Comments,
        CodeFamily::Logic,
    ];
    let rank = |g: &Glyph| -> usize {
        if g.name == SPACER {
            return 0;
        }
        family_of(g)
            .and_then(|f| families.iter().position(|x| *x == f))
            .map_or(families.len() + 1, |i| i + 1)
    };
    let mut out: Vec<&Glyph> = font.ordered_glyphs().filter(|g| is_code_glyph(g)).collect();
    out.sort_by_key(|g| rank(g));
    out
}

// Why not the CLI or the UI: moves up to the CLI: `shape` in code_ligatures.rs already sets
// `--->`, `<-->` and `======` in a built font; a bare `---` and a lone `--` are not there yet.
#[cfg(test)]
mod tests {
    use super::*;

    fn rules_for<'a>(names: &'a [String]) -> CodeRules<'a> {
        let n = |s: &str| {
            names
                .iter()
                .find(|x| *x == s)
                .map(String::as_str)
                .unwrap_or("?")
        };
        let run = Run {
            run: n("hyphen"),
            start: n("hyphen.run_start"),
            middle: n("hyphen.run_middle"),
            end: n("hyphen.run_end"),
            before: vec![(n("less"), n("less.hyphen_run"))],
            after: vec![(n("greater"), n("greater.hyphen_run"))],
        };
        CodeRules {
            lookups: vec![run.rules()],
            ..CodeRules::default()
        }
    }

    #[test]
    fn a_run_of_any_length_takes_its_pieces() {
        let names: Vec<String> = [
            "hyphen",
            "less",
            "greater",
            "hyphen.run_start",
            "hyphen.run_middle",
            "hyphen.run_end",
            "less.hyphen_run",
            "greater.hyphen_run",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let rules = rules_for(&names);
        let shape = |text: &[&str]| -> Vec<String> {
            let mut run: Vec<Option<&str>> = text
                .iter()
                .map(|t| names.iter().find(|n| n == t).map(String::as_str))
                .collect();
            rules.apply(&mut run);
            run.iter().map(|n| n.unwrap_or("?").to_owned()).collect()
        };
        assert_eq!(
            shape(&["hyphen", "hyphen", "hyphen", "greater"]),
            [
                "hyphen.run_start",
                "hyphen.run_middle",
                "hyphen.run_middle",
                "greater.hyphen_run"
            ]
        );
        assert_eq!(
            shape(&["less", "hyphen", "hyphen", "greater"]),
            [
                "less.hyphen_run",
                "hyphen.run_middle",
                "hyphen.run_middle",
                "greater.hyphen_run"
            ]
        );
        assert_eq!(
            shape(&["hyphen", "hyphen", "hyphen"]),
            ["hyphen.run_start", "hyphen.run_middle", "hyphen.run_end"]
        );
        // Two glyphs alone are not a run, and neither is one with a cap.
        assert_eq!(shape(&["hyphen", "hyphen"]), ["hyphen", "hyphen"]);
        assert_eq!(shape(&["hyphen", "greater"]), ["hyphen", "greater"]);
    }
}
