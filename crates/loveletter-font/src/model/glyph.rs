use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Pen, Stroke, SvgPath};
use crate::{Error, ErrorCode, Result};

/// Which OpenType feature a ligature ships in, and where it applies. `Liga`
/// is always on (the normal case). `Calt` substitutes wherever its glyphs
/// appear, shipped in `calt` (the arrows `->`, `<-`, `<->`), so `a->b`
/// ligates too. `Emoticon` substitutes only where its first glyph starts a
/// token, where no word character comes before it. So `:)` forms after a
/// space or at the start of a line, but not in `34:)` or `a:)`. `WholeWord`
/// substitutes only where its glyphs form a word by themselves: `газ` alone or
/// between punctuation, never inside `газета` or `нефтегаз`. `Emoticon` and
/// `WholeWord` ship in `calt` as a chained context, ahead of every plain
/// ligature, so a plain ligature of some of their letters (`га`) does not
/// break the word first and still applies inside longer words.
///
/// In a monospace font a `WholeWord` ligature (a keyword, `return`) keeps
/// the grid as a `Code` ligature does: its glyph advances one cell and holds
/// the ink of the whole word, and spacers follow it. There the underscore
/// counts as a character of a word too, so `return_value` keeps its letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LigatureKind {
    #[default]
    Liga,
    /// Always on, in `calt`: an arrow (`->`, `<-`, `<->`) that substitutes
    /// wherever its glyphs appear, `a->b` included.
    Calt,
    /// A token ligature (an emoticon `:)`): in `calt` as a chained context
    /// that ignores the run where a word character precedes its first glyph,
    /// so `:)` forms but `34:)` does not.
    Emoticon,
    WholeWord,
    /// A coding ligature that keeps the monospace grid: drawn as one shape
    /// across the cells of its glyphs. It ships as its first glyph, which has
    /// all the ink at one cell's advance, followed by empty spacers. So the
    /// cursor, selection and alignment still see one cell per character.
    /// It ships in `calt` and stays out of longer runs (`--->`, `<!--`).
    Code,
}

impl LigatureKind {
    /// Whether a character belongs to a word, for `WholeWord`: a letter, a
    /// digit, or a mark on one. The layout and the compiled feature code
    /// put the word's edge at the same place.
    pub fn is_word_char(c: char) -> bool {
        c.is_alphanumeric() || is_combining_mark(c)
    }

    /// Whether a character belongs to a name in code without being a
    /// character of a word in prose: the underscore of `return_value`. A
    /// ligature of a word on the monospace grid stays out of such a name.
    pub fn is_name_char(c: char) -> bool {
        c == '_'
    }

    /// Whether a glyph name is a part that an emoticon is made of: the face
    /// punctuation `colon`, `parenleft` and `parenright`, as against the
    /// direction marks that the arrows use (`hyphen`, `greater`, `less`,
    /// `asciitilde`). A `calt` ligature whose parts are all emoticon
    /// punctuation counts as [`LigatureKind::Emoticon`]. The data still tags
    /// the emoticons `calt`, so the kind is read off the parts until the
    /// glyphs are re-tagged.
    pub fn is_emoticon_part(name: &str) -> bool {
        matches!(name, "colon" | "parenleft" | "parenright")
    }

    /// The kind that an editor's "Whole word only" box requests, given the
    /// kind that the glyph has now. Ticked gives `WholeWord`. Unticked keeps
    /// `Calt` or `Emoticon` if that is what it was, or else gives `Liga`. So
    /// the box never moves a contextual ligature back into `liga` by accident.
    pub fn with_whole_word(self, whole_word: bool) -> LigatureKind {
        match (whole_word, self) {
            (true, _) => LigatureKind::WholeWord,
            (false, LigatureKind::Calt) => LigatureKind::Calt,
            (false, LigatureKind::Emoticon) => LigatureKind::Emoticon,
            (false, _) => LigatureKind::Liga,
        }
    }
}

/// Combining marks that `char::is_alphanumeric` does not already count, in
/// the blocks the templates cover.
fn is_combining_mark(c: char) -> bool {
    matches!(u32::from(c),
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05C7 | 0x0610..=0x061A
        | 0x064B..=0x065F | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0E31 | 0x0E34..=0x0E3A
        | 0x0E47..=0x0E4E | 0x0EB1 | 0x0EB4..=0x0EBC | 0x0EC8..=0x0ECE | 0x1AB0..=0x1AFF
        | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// How a glyph joins its neighbours, for the scripts that write by joining
/// letters together (Arabic and its relatives). The glyph is one of the four
/// contextual forms of the letter named by the part of its name before the
/// first `.`: `beh.init` is the initial form of `beh`.
///
/// The two flags give the side of the shape that carries the join. That side
/// determines the OpenType feature in which the form ships, just as
/// `ligature_of` becomes a `liga` lookup:
///
/// | join_left | join_right | form     | feature |
/// |-----------|------------|----------|---------|
/// | yes       | no         | initial  | `init`  |
/// | yes       | yes        | medial   | `medi`  |
/// | no        | yes        | final    | `fina`  |
/// | no        | no         | isolated | `isol`  |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Shaping {
    /// The shape carries the join on its left: it connects to the letter
    /// that follows it.
    #[serde(default)]
    pub join_left: bool,
    /// The shape carries the join on its right: it connects to the letter
    /// that precedes it.
    #[serde(default)]
    pub join_right: bool,
}

impl Shaping {
    /// The OpenType feature in which this form ships, from the sides it joins.
    pub fn feature(&self) -> &'static str {
        match (self.join_left, self.join_right) {
            (true, false) => "init",
            (true, true) => "medi",
            (false, true) => "fina",
            (false, false) => "isol",
        }
    }

    /// The sides on which a form of `feature` must carry the join, or `None`
    /// for a feature that is not a joining form.
    pub fn of_feature(feature: &str) -> Option<Shaping> {
        let both = |join_left, join_right| {
            Some(Shaping {
                join_left,
                join_right,
            })
        };
        match feature {
            "init" => both(true, false),
            "medi" => both(true, true),
            "fina" => both(false, true),
            "isol" => both(false, false),
            _ => None,
        }
    }
}

/// The base glyph that a form's name points to, for the scripts that name a
/// form after its letter: `beh.init` is a form of `beh`, and `ka.half` is one
/// of `ka`. `None` when the name contains no base, so a form with nothing to
/// be a form of cannot be named. The same rule serves every descriptor that
/// points at a letter, so none of them stores a pointer that the name already
/// contains.
pub fn joining_base(name: &str) -> Option<&str> {
    let (base, _form) = name.split_once('.')?;
    (!base.is_empty()).then_some(base)
}

/// The group to which a mark anchor attaches, for the scripts that write by
/// placing marks on a base (Thai, Lao, and every accented Latin). UFO names
/// the two sides of one attachment after each other: a mark carries `_top`,
/// the base on which it lands carries `top`, and the compiler writes the
/// `mark` and `mkmk` lookups from the pairs. That name is the whole fact, so
/// the model stores no descriptor beside it. A glyph is a mark because it
/// carries a `_` anchor, and the anchor gives its place. `None` for the base
/// side, and for a numbered `_1`, which is a component marker and not a mark
/// anchor.
pub fn mark_group(anchor_name: &str) -> Option<&str> {
    let group = anchor_name.strip_prefix('_')?;
    (!group.is_empty() && !group.chars().all(|c| c.is_ascii_digit())).then_some(group)
}

/// Which Indic script a reordering form belongs to. The script is the whole
/// table that a form needs: the OpenType script tag under which its features
/// ship, and the virama with which a cluster is written. Storing the script
/// rather than both keeps the two from ever disagreeing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IndicScript {
    /// Devanagari: `deva`, virama U+094D.
    Devanagari,
    /// Bengali: `beng`, virama U+09CD.
    Bengali,
    /// Gurmukhi: `guru`, virama U+0A4D.
    Gurmukhi,
    /// Gujarati: `gujr`, virama U+0ACD.
    Gujarati,
    /// Tamil: `taml`, virama U+0BCD.
    Tamil,
    /// Telugu: `telu`, virama U+0C4D.
    Telugu,
    /// Kannada: `knda`, virama U+0CCD.
    Kannada,
    /// Malayalam: `mlym`, virama U+0D4D.
    Malayalam,
}

impl IndicScript {
    /// The OpenType script tag under which the script's features ship.
    pub fn tag(self) -> &'static str {
        match self {
            IndicScript::Devanagari => "deva",
            IndicScript::Bengali => "beng",
            IndicScript::Gurmukhi => "guru",
            IndicScript::Gujarati => "gujr",
            IndicScript::Tamil => "taml",
            IndicScript::Telugu => "telu",
            IndicScript::Kannada => "knda",
            IndicScript::Malayalam => "mlym",
        }
    }

    /// The virama (halant), the vowel-killer with which a cluster is written. A
    /// conjunct, a reduced form and a reph all replace their consonant plus
    /// this glyph.
    pub fn virama(self) -> char {
        match self {
            IndicScript::Devanagari => '\u{094D}',
            IndicScript::Bengali => '\u{09CD}',
            IndicScript::Gurmukhi => '\u{0A4D}',
            IndicScript::Gujarati => '\u{0ACD}',
            IndicScript::Tamil => '\u{0BCD}',
            IndicScript::Telugu => '\u{0C4D}',
            IndicScript::Kannada => '\u{0CCD}',
            IndicScript::Malayalam => '\u{0D4D}',
        }
    }

    /// The script in which a code point is written, from its Unicode block.
    /// This gives a form the script that it belongs to. The letter that it is
    /// a form of has the code point, so the descriptor need not repeat it.
    pub fn of_char(c: char) -> Option<IndicScript> {
        match u32::from(c) {
            0x0900..=0x097F => Some(IndicScript::Devanagari),
            0x0980..=0x09FF => Some(IndicScript::Bengali),
            0x0A00..=0x0A7F => Some(IndicScript::Gurmukhi),
            0x0A80..=0x0AFF => Some(IndicScript::Gujarati),
            0x0B80..=0x0BFF => Some(IndicScript::Tamil),
            0x0C00..=0x0C7F => Some(IndicScript::Telugu),
            0x0C80..=0x0CFF => Some(IndicScript::Kannada),
            0x0D00..=0x0D7F => Some(IndicScript::Malayalam),
            _ => None,
        }
    }
}

/// Where a consonant's reduced form sits in its cluster, for the scripts that
/// write by reordering (Devanagari and its relatives). The position
/// determines the OpenType feature in which the form ships, just as the
/// sides on which a joining form joins determine its feature:
///
/// | half_form | drawn                    | feature |
/// |-----------|--------------------------|---------|
/// | `half`    | raised, before the base  | `half`  |
/// | `below`   | under the base           | `blwf`  |
/// | `above`   | over the base            | `abvf`  |
/// | `post`    | after the base           | `pstf`  |
/// | `pre`     | before the base, moved   | `pref`  |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HalfForm {
    /// Raised and shortened, drawn before the base.
    Half,
    /// Drawn under the base.
    Below,
    /// Drawn over the base.
    Above,
    /// Drawn after the base.
    Post,
    /// Drawn before the base and reordered to the front of the cluster.
    Pre,
}

impl HalfForm {
    /// The OpenType feature in which a form in this position ships.
    pub fn feature(self) -> &'static str {
        match self {
            HalfForm::Half => "half",
            HalfForm::Below => "blwf",
            HalfForm::Above => "abvf",
            HalfForm::Post => "pstf",
            HalfForm::Pre => "pref",
        }
    }

    /// The position in which a feature places a reduced form, or `None` for a
    /// feature that does not place one.
    pub fn of_feature(feature: &str) -> Option<HalfForm> {
        match feature {
            "half" => Some(HalfForm::Half),
            "blwf" => Some(HalfForm::Below),
            "abvf" => Some(HalfForm::Above),
            "pstf" => Some(HalfForm::Post),
            "pref" => Some(HalfForm::Pre),
            _ => None,
        }
    }

    /// True when the virama comes *before* the form's consonant in the code.
    /// A pre-base form is reordered to the front of the cluster, so the halant
    /// that it is built from is already in front of it: `pref` matches
    /// `halant ra`, every other position matches `<consonant> halant`.
    pub fn virama_first(self) -> bool {
        self == HalfForm::Pre
    }

    /// The descriptor's own word for the position, as its JSON spells it
    /// and as a popup lists it.
    pub fn word(self) -> &'static str {
        match self {
            HalfForm::Half => "half",
            HalfForm::Below => "below",
            HalfForm::Above => "above",
            HalfForm::Post => "post",
            HalfForm::Pre => "pre",
        }
    }

    /// The inverse of `word`; any other word (such as `none`) names no form.
    pub fn of_word(word: &str) -> Option<HalfForm> {
        [
            HalfForm::Half,
            HalfForm::Below,
            HalfForm::Above,
            HalfForm::Post,
            HalfForm::Pre,
        ]
        .into_iter()
        .find(|f| f.word() == word)
    }
}

/// How a glyph takes part in the reordering an Indic script does: a typed
/// cluster of consonants, viramas and matras is reduced and reordered before
/// it is drawn, and the font declares which glyph is which reduced form. Each
/// field is one kind of form. The generator turns it into the OpenType
/// feature that a text engine applies at that stage, just as `ligature_of`
/// becomes a `liga` lookup, with nothing written by hand.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reordering {
    /// The consonants of which this glyph is the whole conjunct, in logical order:
    /// `["ka", "ssa"]` for क्ष. The font's own virama is what joins them in
    /// the code. Empty for a glyph that is not a conjunct; ships in `akhn`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conjunct_of: Vec<String>,
    /// The consonant of which this glyph is a reduced form, and where the form
    /// sits, from the table above. The consonant is the part of the name
    /// before the first `.`, as for a joining form: `ka.half` is the half
    /// form of `ka`. `None` for a glyph that is not a reduced form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub half_form: Option<HalfForm>,
    /// True for the reph: the `ra` and virama that head a cluster, drawn over
    /// the base and moved after it. The consonant is the part of the name
    /// before the first `.`, so `ra.reph` is the reph of `ra`. Ships in
    /// `rphf`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reph: bool,
}

/// `reph` is skipped when false, so an ordinary descriptor's JSON contains
/// only what is true of it.
fn is_false(v: &bool) -> bool {
    !*v
}

impl Reordering {
    /// A form is exactly one kind of form, and it has to name which. A form
    /// that points at a letter has to point at one. The model cannot see
    /// whether that letter is in the font, so `check` reports that instead.
    pub fn validate(&self, name: &str) -> Result<()> {
        let set = [
            ("conjunct_of", !self.conjunct_of.is_empty()),
            ("half_form", self.half_form.is_some()),
            ("reph", self.reph),
        ];
        let kinds = set.iter().filter(|(_, on)| *on).count();
        if kinds == 0 {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("glyph `{name}` carries a reordering that says nothing"),
            )
            .with_detail("glyph", name)
            .with_hint(
                "Say which form it is: a `conjunct_of`, a `half_form` position or `reph`.",
            ));
        }
        if kinds > 1 {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("glyph `{name}` is more than one form at once"),
            )
            .with_detail("glyph", name)
            .with_hint(
                "A glyph is a conjunct, a reduced form or a reph; keep the one that is true of it.",
            ));
        }
        if self.conjunct_of.len() == 1 {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("glyph `{name}` is a conjunct of one consonant, which is that consonant"),
            )
            .with_detail("glyph", name)
            .with_hint("List every consonant the conjunct is built from, at least two."));
        }
        if (self.half_form.is_some() || self.reph) && joining_base(name).is_none() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "glyph `{name}` is a form of a letter, but its name carries no letter to be a form of"
                ),
            )
            .with_detail("glyph", name)
            .with_hint("Name a form after its letter: `ka.half`, `ra.reph`."));
        }
        Ok(())
    }

    /// The letters that this form is built from, in the order in which the
    /// code names them: a conjunct's consonants, or the single letter that a
    /// form's name contains.
    /// Empty when neither names one.
    pub fn letters<'a>(&'a self, name: &'a str) -> Vec<&'a str> {
        if self.conjunct_of.is_empty() {
            joining_base(name).into_iter().collect()
        } else {
            self.conjunct_of.iter().map(String::as_str).collect()
        }
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Glyph {
    pub name: String,
    #[serde(default)]
    pub unicodes: Vec<char>,
    pub advance: f64,
    #[serde(default)]
    pub status: GlyphStatus,
    #[serde(default)]
    pub strokes: Vec<Stroke>,
    /// A pen of the glyph's own, chosen by the person (`glyph set-pen`).
    /// `None` means the glyph follows its style's pen, so a change of that
    /// pen reaches it. Drawing the glyph never sets this: whether the
    /// drawing is the designer's is `status`.
    #[serde(default)]
    pub pen: Option<Pen>,
    /// The glyph's share of its style's pen width: the fraction of that width
    /// with which the glyph is drawn while it follows that pen. Drawing a
    /// style at another weight sets it where the glyph's counters cannot take
    /// the whole gain (m, w, ш). Because it is a share, it keeps the glyph in
    /// step when the style's pen changes. `None` is the whole pen. A pen of
    /// the glyph's own is drawn as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pen_scale: Option<f64>,
    /// Whether `pen_scale` is the most that the glyph may be drawn at, as the
    /// person set it (`glyph set-pen-scale --at-most`). Without a `pen_scale`
    /// that most is the whole pen. `font even` may lower such a scale but
    /// never raises it, and `font review` does not ask for more. A person
    /// sets it where a heavier pen makes the glyph hard to read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pen_scale_at_most: bool,
    /// How this glyph's apexes are drawn, as the person set it (`glyph
    /// set-apex`): a kind of its own, or the pen's, whatever its style's
    /// `apex` rule says. `None` follows the style's rule, so a change of
    /// that rule reaches it. It is kept in this style alone, as its pen share
    /// is; another style draws the letter's apexes its own way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apex: Option<super::GlyphApex>,
    /// Expanded (or hand-edited) contours.
    #[serde(default)]
    pub outline: Vec<Contour>,
    /// Moves of single points of the drawn outline, kept on top of the
    /// drawing (`glyph override add`). Each is anchored to the stroke that
    /// draws its point and measured in pen widths, so it is applied again
    /// after every drawing, in every style. The outline above already holds
    /// them. Empty for a glyph drawn as its strokes draw it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<super::OutlineOverride>,
    /// When true, the outline is the source and the strokes are frozen.
    #[serde(default)]
    pub baked: bool,
    #[serde(default)]
    pub anchors: Vec<Anchor>,
    /// The glyphs this one replaces when they occur in a row (a ligature):
    /// `["f", "i"]` for `f_i`. Empty for an ordinary glyph.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ligature_of: Vec<String>,
    /// The feature in which this ligature ships: always-on `liga`, or contextual
    /// `calt`.
    #[serde(default, skip_serializing_if = "is_default_ligature_kind")]
    pub ligature_kind: LigatureKind,
    /// The piece of a run of any length that this glyph is (`---->`), for the
    /// coding ligatures. `None` for every other glyph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_piece: Option<super::RunPiece>,
    /// What a generated terminal symbol is (its arms, eighths or dots),
    /// drawn again from this whenever the cell, the line or the pen
    /// changes. `None` for every other glyph, and once edited by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_symbol: Option<super::TerminalSymbol>,
    /// The drawing is composed from the letters in `ligature_of` (the f's
    /// hook running into the next stem), and is composed again whenever one
    /// of them changes. A hand edit to the ligature turns this off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub composed: bool,
    /// Which of the four contextual forms a joining glyph is, for the scripts
    /// that write by joining (Arabic). `None` for a glyph that does not join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaping: Option<Shaping>,
    /// Which form of a reordered cluster a glyph is, for the scripts that
    /// write by reordering (Devanagari and its relatives). `None` for a glyph
    /// that does not take part in reordering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reordering: Option<Reordering>,
    /// The glyph that this one replaces, and the feature that switches it
    /// in (`U.salt` for `U` under `salt`). `None` for a glyph that is not an
    /// alternate.
    ///
    /// This is the one shape for every "form of a base": a variant glyph
    /// names its base (`of`) and its kind (`feature`), plus the language
    /// when the kind is a language's own form. A regional form is
    /// `{of: "uni76F4", feature: "locl", language: "JAN"}` (the Japanese
    /// 直; `loveletter_font::locale_forms` is the vocabulary over it), and
    /// a vertical form is the same shape under `vert`, so one badge, one
    /// sheet and one `font features` row serve them all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate: Option<super::Alternate>,
    #[serde(default)]
    pub components: Vec<Component>,
    /// Shapes drawn exactly from their numbers (circles, drops, flames),
    /// added to the ink the strokes draw. Empty for most glyphs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<super::Shape>,
    /// Colour layers, painted over the glyph's own outline in order. Empty
    /// for a monochrome glyph.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<super::ColorLayer>,
    /// A reference image shown behind the glyph while it is drawn, for
    /// tracing. Stored as a path on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// A reference outline (an SVG from another font) drawn over the
    /// background and under the glyph's own drawing, for tracing a generated
    /// letter. Stored as a path on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<String>,
    /// Whether the letter joins the next one in a joined font, as the
    /// person set it (`glyph join`): `Some(true)` joins whenever its last
    /// stroke can reach the join, `Some(false)` stands apart, `None` lets
    /// the shape decide (a capital joins when its exit stroke meets the next
    /// letter cleanly; a lowercase letter joins).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joins: Option<bool>,
    /// A joined form (`s.join_out`) that a person edited after it was drawn,
    /// and the drawing of its letter at that time. The form is the person's
    /// from then on. Drawing the letter, the lines or the pen again leaves it
    /// as it is. `font join on` keeps it (`kept_by_hand`) while the letter is
    /// drawn as it was. It draws the form again once the letter changes
    /// (`redrawn_stale`), or on request (`--redraw`). `None` for a form as
    /// the join engine drew it, and for every other glyph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_form_by_hand: Option<JoinFormByHand>,
    /// What the join engine drew a joined form (`s.join_out`) from: its
    /// letter's drawing at that time, and the joins as a whole (the engine,
    /// the join style, the pen, the lines) that it was drawn for. `font join
    /// on` reads it back. A form whose letter is drawn as it was, for the
    /// same joins, already matches the letter and is left alone. So a run
    /// after an edit to one letter draws that letter's forms and no others. A
    /// capital that stands apart carries the same record itself, with the
    /// reason (`apart`). So a run checks it again only once it is drawn
    /// again. `None` for a form drawn before this record was kept (the next
    /// run draws every form, and keeps the record from then on), for a
    /// capital that was never checked, and for every other glyph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joins_drawn_from: Option<JoinsDrawnFrom>,
    /// A ligature of letters (`ligature_of`) that a person edited by hand,
    /// with the drawing of each letter that the ligature was last in step
    /// with. It is set when the ligature is edited by hand (with its letters
    /// as they are then). For a ligature drawn by hand before this record was
    /// kept, it is set the first time one of its letters is drawn again (with
    /// that letter as it was). `glyph review` reports the ligature as stale
    /// (`ligature_stale`) only for a letter drawn again after that. So a part
    /// reshaped on purpose is not mistaken for one left behind. `None` for a
    /// composed ligature, which follows its letters, for one that nobody has
    /// edited, and for every other glyph. `glyph redraw-ligature` removes it
    /// together with the edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ligature_by_hand: Option<LigatureByHand>,
    /// The structure a Han character was composed from (`glyph compose`):
    /// an ideographic description sequence such as `⿰氵每`, kept so the
    /// character can be composed again when a part changes. `None` for a
    /// glyph drawn by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<String>,
    /// The version of the Han layout rule that last laid out this composed
    /// character (see `loveletter_font::han_structure::LAYOUT_ENGINE`). 0
    /// for a character laid out before versions were kept, and for every
    /// glyph that is not a composed Han character. While it differs from
    /// this tool's version, composing the character again may place its
    /// parts differently: `font review` counts such characters, and `glyph
    /// compose --stale` lays them out again.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub layout_engine: u32,
    /// Which position form of another glyph this one is (氵 is the left form
    /// of 水), as `glyph position-form` set it. Composition uses it for that
    /// slot instead of squeezing the base. `None` for a glyph that is not a
    /// form of another glyph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_form: Option<PositionForm>,
}

/// The mark on a joined form a person edited by hand (see
/// [`Glyph::join_form_by_hand`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JoinFormByHand {
    /// The drawing of the form's letter when the person edited the form
    /// (see `loveletter_font::join_marks::drawing_of`). While the letter is
    /// drawn that way, the edit matches the letter as it is, and the form is
    /// kept. Once the letter is drawn again, the form is stale against it,
    /// and `font join on` draws it again.
    pub letter_drawing: String,
}

/// The mark on a ligature of letters a person edited by hand (see
/// [`Glyph::ligature_by_hand`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LigatureByHand {
    /// Each letter of the ligature, by glyph name, and its drawing (see
    /// `loveletter_font::join_marks::drawing_of`) when the ligature was
    /// last in step with it. That is the drawing that the hand edit was made
    /// against, or, for a ligature marked when a letter was first drawn
    /// again, that letter as it was. A letter whose drawing differs now has
    /// been drawn again since.
    pub letter_drawings: std::collections::BTreeMap<String, String>,
}

/// What a glyph's stored outline was drawn from (see `expand::stamps`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlineDrawnFrom {
    /// A stamp of the drawing: the glyph and the parts drawn into it, the
    /// style, the metrics, the tolerances, and the build that drew it.
    pub drawing: String,
    /// A stamp of the outline that the drawing gave. An outline changed by
    /// anything else no longer matches it, so the stamp no longer holds.
    pub outline: String,
    /// The fraction of the pen width that the drawing was made at, when the
    /// expander derived one (see `expand::drawn_pen_scale`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
}

/// What the join engine drew a joined form from (see
/// [`Glyph::joins_drawn_from`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JoinsDrawnFrom {
    /// The drawing of the form's letter when the form was drawn from it
    /// (see `loveletter_font::join_marks::drawing_of`; a letter built on
    /// another includes that letter's drawing too, and a letter with an exit
    /// reach includes its reach). While the letter is drawn that way, the
    /// form matches the letter as it is.
    pub letter_drawing: String,
    /// The joins the form was drawn for, as one fingerprint: the join
    /// engine's version, the join style, the font's pen and lines, the
    /// letters that join, and whether the ways were tuned. A change to any of
    /// them is a change to every form, so the next `font join on` draws them
    /// all again.
    pub joins: String,
    /// On a capital that stands apart (the record is then on the capital
    /// itself, which has no form): the reason why it stands apart, as the run
    /// reported in `skipped` (`its way out meets no letter`, `joined, Глеб
    /// read as Плеб`). So a later run can report it again without checking it
    /// again.
    /// `None` on a joined form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<String>,
}

/// Where a part is placed in a composed Han character: the slot that an
/// ideographic description operator gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    /// The left part of ⿰ or ⿲.
    Left,
    /// The right part of ⿰ or ⿲.
    Right,
    /// The top part of ⿱ or ⿳.
    Top,
    /// The bottom part of ⿱ or ⿳.
    Bottom,
    /// The middle part of ⿲ or ⿳.
    Middle,
    /// The surrounding part of an enclosure (⿴ to ⿺, ⿼, ⿽).
    Outer,
    /// The part inside an enclosure.
    Inner,
}

impl Position {
    /// The slot's name as the CLI accepts and reports it.
    pub fn name(self) -> &'static str {
        match self {
            Position::Left => "left",
            Position::Right => "right",
            Position::Top => "top",
            Position::Bottom => "bottom",
            Position::Middle => "middle",
            Position::Outer => "outer",
            Position::Inner => "inner",
        }
    }

    /// Every position, in the order in which the CLI lists them.
    pub const ALL: [Position; 7] = [
        Position::Left,
        Position::Right,
        Position::Top,
        Position::Bottom,
        Position::Middle,
        Position::Outer,
        Position::Inner,
    ];

    /// A position from its name, as the CLI accepts it.
    pub fn parse(text: &str) -> Result<Position> {
        Position::ALL
            .into_iter()
            .find(|p| p.name() == text.trim())
            .ok_or_else(|| {
                Error::new(ErrorCode::Validation, format!("`{text}` is not a position"))
                    .with_detail("position", text)
                    .with_hint("Name one of: left, right, top, bottom, middle, outer, inner.")
            })
    }
}

/// A glyph's record that it is one position form of another glyph: 氵
/// (U+6C35) is recorded as the `left` form of 水 (U+6C34).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PositionForm {
    /// The glyph this is a form of, by name.
    pub of: String,
    pub position: Position,
}

/// The name that a glyph gets when it is created for a character that the
/// font does not yet have. That is the character's own name where the Adobe
/// Glyph List has one that the font's templates use, or else `uniXXXX`. A raw
/// character as a name breaks the convention that every other glyph follows.
/// It also leaves a file that the platform cannot always write. So nothing
/// creates a glyph named by the bare character.
pub fn glyph_name_for(ch: char) -> String {
    // ASCII letters are their own name. Digits and the common punctuation
    // take the Adobe Glyph List's names, as the templates name them.
    if ch.is_ascii_alphabetic() {
        return ch.to_string();
    }
    let agl = match ch {
        '0' => "zero",
        '1' => "one",
        '2' => "two",
        '3' => "three",
        '4' => "four",
        '5' => "five",
        '6' => "six",
        '7' => "seven",
        '8' => "eight",
        '9' => "nine",
        ' ' => "space",
        '.' => "period",
        ',' => "comma",
        '-' => "hyphen",
        ':' => "colon",
        ';' => "semicolon",
        '!' => "exclam",
        '?' => "question",
        _ => "",
    };
    if !agl.is_empty() {
        return agl.to_owned();
    }
    match ch {
        // The pre-reform Cyrillic letters, named as `cyrillic-basic` names
        // its neighbours; Latin and modern Cyrillic already exist in the
        // templates, and CJK is `uniXXXX` by convention.
        'Ѣ' => "Yat-cy".to_owned(),
        'ѣ' => "yat-cy".to_owned(),
        'Ѳ' => "Fita-cy".to_owned(),
        'ѳ' => "fita-cy".to_owned(),
        'Ѵ' => "Izhitsa-cy".to_owned(),
        'ѵ' => "izhitsa-cy".to_owned(),
        'І' => "Ii-cy".to_owned(),
        'і' => "ii-cy".to_owned(),
        'Ѕ' => "Dze-cy".to_owned(),
        'ѕ' => "dze-cy".to_owned(),
        _ => format!("uni{:04X}", ch as u32),
    }
}

/// A character that no italic slants (see [`Glyph::stands_upright`]).
fn upright_char(c: char) -> bool {
    matches!(
        crate::score::script_of_char(c),
        Some("han" | "kana" | "hangul")
    ) || matches!(
        u32::from(c),
        0x3000..=0x303F | 0x3100..=0x312F | 0x31A0..=0x31EF | 0xFE30..=0xFE4F | 0xFF01..=0xFF60 | 0xFFE0..=0xFFE6
    )
}

/// How the monospace fit moves one drawing: ink that is too wide narrows
/// about its centre, and the whole slides by half of what its advance gains.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellFit {
    /// The narrowing, when the ink is wider than its room.
    pub squeeze: Option<Squeeze>,
    /// How far the drawing slides to stay centred in the new advance.
    pub shift: f64,
}

/// A narrowing about `centre` that brings ink `ink` wide to `room`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Squeeze {
    pub centre: f64,
    pub ink: f64,
    pub room: f64,
}

impl Squeeze {
    fn affine(&self) -> kurbo::Affine {
        kurbo::Affine::translate((self.centre, 0.0))
            * kurbo::Affine::scale_non_uniform(self.room / self.ink, 1.0)
            * kurbo::Affine::translate((-self.centre, 0.0))
    }
}

impl CellFit {
    /// The fit that moves nothing.
    pub const NONE: CellFit = CellFit {
        squeeze: None,
        shift: 0.0,
    };

    /// The fit as one transform.
    pub fn affine(&self) -> kurbo::Affine {
        let squeeze = self
            .squeeze
            .map_or(kurbo::Affine::IDENTITY, |squeeze| squeeze.affine());
        kurbo::Affine::translate((self.shift, 0.0)) * squeeze
    }
}

impl Glyph {
    /// Whether an italic leaves this glyph upright. The Han characters, kana,
    /// Hangul, bopomofo, and the full-width forms and CJK punctuation set
    /// beside them have no italic. Their readers see a face that slants them
    /// as a fault. So an Italic slants only the scripts that slant. A glyph
    /// with no code point is judged by its name (`uni8A00.left`, a part of 言,
    /// stays upright as 言 does).
    pub fn stands_upright(&self) -> bool {
        if !self.unicodes.is_empty() {
            return self.unicodes.iter().any(|&c| upright_char(c));
        }
        let base = self.name.split('.').next().unwrap_or_default();
        let hex = base
            .strip_prefix("uni")
            .filter(|h| h.len() == 4)
            .or_else(|| {
                base.strip_prefix('u')
                    .filter(|h| h.len() == 5 || h.len() == 6)
            });
        hex.and_then(|h| u32::from_str_radix(h, 16).ok())
            .and_then(char::from_u32)
            .is_some_and(upright_char)
    }

    pub fn new(name: impl Into<String>, unicodes: Vec<char>, advance: f64) -> Self {
        Glyph {
            name: name.into(),
            unicodes,
            advance,
            status: GlyphStatus::Placeholder,
            strokes: Vec::new(),
            pen: None,
            pen_scale: None,
            pen_scale_at_most: false,
            outline: Vec::new(),
            overrides: Vec::new(),
            baked: false,
            anchors: Vec::new(),
            ligature_of: Vec::new(),
            ligature_kind: LigatureKind::default(),
            run_piece: None,
            terminal_symbol: None,
            composed: false,
            shaping: None,
            reordering: None,
            alternate: None,
            components: Vec::new(),
            shapes: Vec::new(),
            layers: Vec::new(),
            background: None,
            foreground: None,
            apex: None,
            joins: None,
            join_form_by_hand: None,
            joins_drawn_from: None,
            ligature_by_hand: None,
            structure: None,
            layout_engine: 0,
            position_form: None,
        }
    }

    /// Give the glyph a new advance, sliding its drawing so it stays centred.
    /// The pen with which the glyph is drawn under `pen`, the pen of the
    /// style that it follows: its own pen when it has one, or else that pen at
    /// its share. Every surface that draws or measures a glyph gets its pen
    /// here.
    pub fn pen_under(&self, pen: &Pen) -> Pen {
        match &self.pen {
            Some(own) => own.clone(),
            None => self.share_of(pen),
        }
    }

    /// The most pen scale that the glyph may be drawn at, when the person set
    /// one (`pen_scale_at_most`): its stored scale, or the whole pen without
    /// one. `None` when its scale may move either way.
    pub fn most_pen_scale(&self) -> Option<f64> {
        self.pen_scale_at_most
            .then(|| self.pen_scale.unwrap_or(1.0))
    }

    /// `pen` at the glyph's share of it, whether or not it has a pen of its
    /// own: the pen that it would be drawn with if it followed `pen`. The width is
    /// kept to a hundredth of a unit, so every surface shows the number the
    /// drawing uses and none shows float noise.
    pub fn share_of(&self, pen: &Pen) -> Pen {
        let mut pen = pen.clone();
        if let Some(scale) = self.pen_scale {
            pen.width = (pen.width * scale * 100.0).round() / 100.0;
        }
        pen
    }

    pub fn recentre_in(&mut self, advance: f64) -> Result<()> {
        self.shift_x((advance - self.advance) / 2.0)?;
        self.advance = advance;
        Ok(())
    }

    /// Whether the glyph stands on a cell of `width` already: its advance is
    /// the cell, and its ink is no wider than the cell. The monospace fit
    /// leaves such a glyph exactly as it is. A glyph without ink stands on
    /// the cell when its advance is the cell.
    pub fn stands_on_cell(&self, width: f64) -> Result<bool> {
        if self.advance != width {
            return Ok(false);
        }
        Ok(match self.sidebearings()? {
            Some((left, right)) => self.advance - right - left <= width,
            None => true,
        })
    }

    /// The move that [`Glyph::condense_to`] `room` and then
    /// [`Glyph::recentre_in`] `advance` make of the drawing (see [`CellFit`]).
    /// A glyph built from this one undoes this move when it is fitted too, so
    /// the part is not moved twice.
    pub fn cell_fit(&self, room: f64, advance: f64) -> Result<CellFit> {
        let squeeze = match self.sidebearings()? {
            Some((left, right)) => {
                let ink = self.advance - right - left;
                (ink > room && ink > 0.0).then_some(Squeeze {
                    centre: left + ink / 2.0,
                    ink,
                    room,
                })
            }
            None => None,
        };
        Ok(CellFit {
            squeeze,
            shift: (advance - self.advance) / 2.0,
        })
    }

    /// Narrow the drawing about its centre until the ink is at most `width`
    /// wide: what a monospace design does to its m, w and em dash. Strokes,
    /// outline and anchors all narrow; a drawing that already fits is left alone.
    pub fn condense_to(&mut self, width: f64) -> Result<()> {
        match self.cell_fit(width, self.advance)?.squeeze {
            Some(squeeze) => self.squeeze(&squeeze),
            None => Ok(()),
        }
    }

    /// Make `fit` of the drawing and take `advance`: the squeeze about the
    /// centre that the fit names, then the slide. The fit of a glyph's own
    /// drawing is [`Glyph::condense_to`] and [`Glyph::recentre_in`]. A glyph
    /// that enters a monospace font takes the fit that its template's
    /// drawing gets.
    pub fn fit_to_cell(&mut self, fit: &CellFit, advance: f64) -> Result<()> {
        if let Some(squeeze) = &fit.squeeze {
            self.squeeze(squeeze)?;
        }
        self.shift_x(fit.shift)?;
        self.advance = advance;
        Ok(())
    }

    fn squeeze(&mut self, by: &Squeeze) -> Result<()> {
        let Squeeze { centre, ink, room } = *by;
        let squeeze = by.affine();
        for s in &mut self.strokes {
            s.skeleton = SvgPath::from_bezpath(&(squeeze * s.skeleton.to_bezpath()?));
        }
        for c in &mut self.outline {
            c.path = SvgPath::from_bezpath(&(squeeze * c.path.to_bezpath()?));
        }
        for a in &mut self.anchors {
            a.x = centre + (a.x - centre) * room / ink;
        }
        Ok(())
    }

    /// Make the drawing `factor` times as wide, measured from the glyph's
    /// origin: what a ligature of a word needs when its cells change width.
    /// Strokes, outline and anchors all widen, as in [`Glyph::condense_to`].
    /// A factor of one changes nothing.
    pub fn widen_from_origin(&mut self, factor: f64) -> Result<()> {
        if factor == 1.0 || !factor.is_finite() || factor <= 0.0 {
            return Ok(());
        }
        let grid = crate::stored_outline::grid_path;
        let widen = kurbo::Affine::scale_non_uniform(factor, 1.0);
        for s in &mut self.strokes {
            s.skeleton = SvgPath::from_bezpath(&grid(&(widen * s.skeleton.to_bezpath()?)));
        }
        for c in &mut self.outline {
            c.path = SvgPath::from_bezpath(&grid(&(widen * c.path.to_bezpath()?)));
        }
        for a in &mut self.anchors {
            a.x = crate::stored_outline::on_grid(a.x * factor);
        }
        Ok(())
    }

    /// Slide the whole drawing sideways: strokes, shapes, components,
    /// outline and anchors, so that drawing it again puts it where the outline
    /// is. Every number that the slide changes stays on the outline grid
    /// ([`crate::stored_outline::on_grid`]), as a drawing would be, so a
    /// fractional slide (a spacing step) leaves no float noise in the file.
    pub fn shift_x(&mut self, shift: f64) -> Result<()> {
        if shift == 0.0 {
            return Ok(());
        }
        let grid = crate::stored_outline::grid_path;
        let slide = kurbo::Affine::translate((shift, 0.0));
        for s in &mut self.strokes {
            s.skeleton = SvgPath::from_bezpath(&grid(&(slide * s.skeleton.to_bezpath()?)));
        }
        for shape in &mut self.shapes {
            shape.shift_x(shift);
        }
        for c in &mut self.components {
            c.transform[4] = crate::stored_outline::on_grid(c.transform[4] + shift);
        }
        for c in &mut self.outline {
            c.path = SvgPath::from_bezpath(&grid(&(slide * c.path.to_bezpath()?)));
        }
        for a in &mut self.anchors {
            a.x = crate::stored_outline::on_grid(a.x + shift);
        }
        Ok(())
    }

    /// Left edge of the ink and the white to the right of it, if any ink.
    pub fn sidebearings(&self) -> Result<Option<(f64, f64)>> {
        let mut all = kurbo::BezPath::new();
        for c in &self.outline {
            all.extend(c.path.to_bezpath()?);
        }
        if all.elements().is_empty() {
            return Ok(None);
        }
        let b = kurbo::Shape::bounding_box(&all);
        Ok(Some((b.x0, self.advance - b.x1)))
    }

    /// The attachments that a mark carries: for each `_group` anchor, the group
    /// to which it attaches and the anchor itself, in the glyph's own order. Empty for
    /// a glyph that is not a mark.
    pub fn mark_anchors(&self) -> impl Iterator<Item = (&str, &Anchor)> {
        self.anchors
            .iter()
            .filter_map(|a| mark_group(&a.name).map(|group| (group, a)))
    }

    /// True for a mark: a glyph drawn on another glyph's anchor rather than
    /// on the line. What makes it one is a `_` anchor, and nothing else.
    pub fn is_mark(&self) -> bool {
        self.mark_anchors().next().is_some()
    }

    /// The kind that this ligature takes in the generated features and the
    /// layout. The data still tags emoticons `calt` (the kind that the arrows
    /// share). So a `calt` ligature whose parts are all emoticon punctuation
    /// counts as [`LigatureKind::Emoticon`] and applies only at the start of
    /// a token. The arrows keep [`LigatureKind::Calt`] and substitute
    /// everywhere.
    pub fn effective_ligature_kind(&self) -> LigatureKind {
        if self.ligature_kind == LigatureKind::Calt
            && self.ligature_of.len() >= 2
            && self
                .ligature_of
                .iter()
                .all(|part| LigatureKind::is_emoticon_part(part))
        {
            LigatureKind::Emoticon
        } else {
            self.ligature_kind
        }
    }

    /// The anchor on which a mark of `group` lands when it attaches to this
    /// glyph: `top` for a mark that carries `_top`. `None` when the glyph has
    /// no such place, so the mark cannot attach here.
    pub fn base_anchor(&self, group: &str) -> Option<&Anchor> {
        self.anchors.iter().find(|a| a.name == group)
    }

    pub fn validate(&self) -> Result<()> {
        validate_glyph_name(&self.name)?;
        validate_advance(self.advance)?;
        if self.shaping.is_some() && joining_base(&self.name).is_none() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("glyph `{}` is a joining form, but its name carries no letter to join to", self.name),
            )
            .with_detail("glyph", self.name.as_str())
            .with_hint("Name a form for the letter it belongs to: `beh.init`, `beh.medi`, `beh.fina` or `beh.isol`."));
        }
        if let Some(reordering) = &self.reordering {
            reordering.validate(&self.name)?;
        }
        for s in &self.strokes {
            s.validate()?;
        }
        if let Some(p) = &self.pen {
            p.validate()?;
        }
        if let Some(scale) = self.pen_scale {
            validate_pen_scale(scale)?;
        }
        for c in &self.outline {
            c.path.to_bezpath()?;
        }
        for layer in &self.layers {
            layer.validate()?;
        }
        Ok(())
    }
}

/// Check a glyph's share of its style's pen: above zero, and no more than
/// four pens, which no weight needs.
pub fn validate_pen_scale(scale: f64) -> Result<()> {
    if !(scale.is_finite() && scale > 0.0 && scale <= 4.0) {
        return Err(Error::new(
            ErrorCode::Validation,
            "a pen scale is a share of the style's pen, above 0 and at most 4",
        )
        .with_detail("pen_scale", scale)
        .with_hint("1 draws the glyph with the whole pen; 0.9 with nine tenths of it."));
    }
    Ok(())
}

pub fn validate_glyph_name(name: &str) -> Result<()> {
    if name.is_empty() || name.chars().any(|c| c.is_whitespace() || c == '/') {
        return Err(Error::new(
            ErrorCode::Validation,
            "glyph name must be non-empty with no spaces or slashes",
        )
        .with_detail("name", name));
    }
    Ok(())
}

pub fn validate_advance(advance: f64) -> Result<()> {
    if !(advance.is_finite() && advance >= 0.0) {
        return Err(
            Error::new(ErrorCode::Validation, "advance must be 0 or more")
                .with_detail("advance", advance),
        );
    }
    Ok(())
}

/// Where a glyph's design comes from. Drives the greyed-out alphabet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GlyphStatus {
    /// Skeleton from the template, no pen: shown greyed out.
    #[default]
    Placeholder,
    /// Skeleton from the template, pen from the font style.
    Derived,
    /// The user edited skeleton, pen or outline.
    Designed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Contour {
    pub path: SvgPath,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub name: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub base: String,
    /// Affine `[a, b, c, d, dx, dy]` as in UFO.
    #[serde(default = "identity")]
    pub transform: [f64; 6],
}

fn identity() -> [f64; 6] {
    [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
}

impl Component {
    /// The transform as kurbo reads it. The UFO's `[x_scale, xy_scale,
    /// yx_scale, y_scale, x_offset, y_offset]` means `x' = x_scale·x +
    /// yx_scale·y + x_offset`, `y' = xy_scale·x + y_scale·y + y_offset`
    /// (the fontTools convention that every compiler follows), which is kurbo's
    /// `[a, b, c, d, e, f]` in the same order. Swapping the middle two would
    /// turn a rotated component the other way from the compiled font.
    pub fn affine(&self) -> kurbo::Affine {
        kurbo::Affine::new(self.transform)
    }

    /// A placement: scaled by `scale`, turned `rotate_deg` counter-clockwise
    /// about the base's origin, and moved so the origin lands at `(x, y)`.
    pub fn placed(base: impl Into<String>, x: f64, y: f64, scale: f64, rotate_deg: f64) -> Self {
        let a = kurbo::Affine::translate((x, y))
            * kurbo::Affine::rotate(rotate_deg.to_radians())
            * kurbo::Affine::scale(scale);
        Component {
            base: base.into(),
            transform: a.as_coeffs(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.base.trim().is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                "a component needs the name of a base glyph",
            ));
        }
        if !self.transform.iter().all(|v| v.is_finite()) {
            return Err(Error::new(
                ErrorCode::Validation,
                "a component transform must be finite numbers",
            ));
        }
        Ok(())
    }
}

/// `ligature_kind` is skipped when it is the default, so older UFOs and
/// replies stay unchanged.
fn is_default_ligature_kind(kind: &LigatureKind) -> bool {
    *kind == LigatureKind::Liga
}

// Why not the CLI or the UI: the tables from a joining form's sides, and from a reduced
// form's position, to its feature tag are internal; a built font shows them only as shaped
// text. The checks of a form's name could run through `glyph set-shaping` instead.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    // The descriptor is the whole joining model: the sides on which a form
    // joins determine its feature, and the name gives the letter that it is
    // a form of. Nothing else about joining is written by hand, so the
    // feature code and the UI both read this mapping.
    #[test]
    fn the_sides_a_form_joins_choose_its_feature() {
        for (join_left, join_right, feature) in [
            (true, false, "init"),
            (true, true, "medi"),
            (false, true, "fina"),
            (false, false, "isol"),
        ] {
            let shaping = Shaping {
                join_left,
                join_right,
            };
            assert_eq!(shaping.feature(), feature);
            assert_eq!(Shaping::of_feature(feature), Some(shaping));
        }
        assert_eq!(Shaping::of_feature("liga"), None);
    }

    #[test]
    fn a_forms_name_carries_the_letter_it_is_a_form_of() {
        assert_eq!(joining_base("beh.init"), Some("beh"));
        assert_eq!(joining_base("alef.fina"), Some("alef"));
        // Anything after the letter's name is the form, however deep.
        assert_eq!(joining_base("beh.fina.alt"), Some("beh"));
        // A letter is not a form of itself, and a bare form names nothing.
        assert_eq!(joining_base("beh"), None);
        assert_eq!(joining_base(".init"), None);
    }

    #[test]
    fn a_joining_form_must_name_its_letter() {
        let mut form = Glyph::new("beh.init", Vec::new(), 620.0);
        form.shaping = Some(Shaping {
            join_left: true,
            join_right: false,
        });
        form.validate()
            .expect("a form that names its letter is valid");

        let mut nameless = Glyph::new("beh", Vec::new(), 620.0);
        nameless.shaping = Some(Shaping::default());
        let err = nameless
            .validate()
            .expect_err("a form with no letter to join to is not valid");
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(err.message.contains("joining form"), "{err}");
        assert!(err.hint.is_some(), "{err}");
    }

    // A glyph that does not join carries no descriptor, so an ordinary
    // glyph's JSON, and its UFO lib, are exactly what they were.
    #[test]
    fn only_a_joining_glyph_carries_a_descriptor() {
        let plain = Glyph::new("n", vec!['n'], 520.0);
        let json = serde_json::to_value(&plain).expect("serializes");
        assert!(json.get("shaping").is_none(), "{json}");
        let back: Glyph = serde_json::from_value(json).expect("reads back");
        assert_eq!(back, plain);

        let mut form = Glyph::new("beh.fina", Vec::new(), 620.0);
        form.shaping = Some(Shaping {
            join_left: false,
            join_right: true,
        });
        let json = serde_json::to_value(&form).expect("serializes");
        assert_eq!(
            json["shaping"],
            serde_json::json!({ "join_left": false, "join_right": true })
        );
        let back: Glyph = serde_json::from_value(json).expect("reads back");
        assert_eq!(back, form);
    }

    // The position of a form *is* its feature. A pre-base form is the one
    // whose virama is already in front of it when the code replaces it.
    // Nothing else about a reduced form is written by hand, so the feature
    // code reads this mapping.
    #[test]
    fn the_position_a_reduced_form_sits_in_chooses_its_feature() {
        for (form, feature) in [
            (HalfForm::Half, "half"),
            (HalfForm::Below, "blwf"),
            (HalfForm::Above, "abvf"),
            (HalfForm::Post, "pstf"),
            (HalfForm::Pre, "pref"),
        ] {
            assert_eq!(form.feature(), feature);
            assert_eq!(HalfForm::of_feature(feature), Some(form));
        }
        assert_eq!(HalfForm::of_feature("akhn"), None);
        // Only the pre-base form reorders to the front of the cluster, so only
        // it is built from a virama that is in front of its letter.
        assert!(HalfForm::Pre.virama_first());
        assert!(!HalfForm::Half.virama_first());
    }

    // The script of a form is read off the letter that it is a form of. So
    // the code point gives the script, and the descriptor never repeats it.
    #[test]
    fn the_script_a_form_belongs_to_names_its_tag_and_its_virama() {
        assert_eq!(IndicScript::Devanagari.tag(), "deva");
        assert_eq!(IndicScript::Devanagari.virama(), '\u{094D}');
        assert_eq!(IndicScript::Bengali.tag(), "beng");
        assert_eq!(IndicScript::Bengali.virama(), '\u{09CD}');

        assert_eq!(IndicScript::of_char('क'), Some(IndicScript::Devanagari));
        assert_eq!(IndicScript::of_char('\u{09AC}'), Some(IndicScript::Bengali));
        assert_eq!(
            IndicScript::of_char('\u{0A15}'),
            Some(IndicScript::Gurmukhi)
        );
        assert_eq!(
            IndicScript::of_char('\u{0A95}'),
            Some(IndicScript::Gujarati)
        );
        assert_eq!(IndicScript::of_char('\u{0B95}'), Some(IndicScript::Tamil));
        assert_eq!(IndicScript::of_char('\u{0C15}'), Some(IndicScript::Telugu));
        assert_eq!(IndicScript::of_char('\u{0C95}'), Some(IndicScript::Kannada));
        assert_eq!(
            IndicScript::of_char('\u{0D15}'),
            Some(IndicScript::Malayalam)
        );
        // A letter outside the blocks names no reordering script.
        assert_eq!(IndicScript::of_char('k'), None);
    }

    #[test]
    fn a_reduced_form_must_name_its_letter() {
        let mut half = Glyph::new("ka.half", Vec::new(), 560.0);
        half.reordering = Some(Reordering {
            conjunct_of: Vec::new(),
            half_form: Some(HalfForm::Half),
            reph: false,
        });
        half.validate()
            .expect("a form that names its letter is valid");

        let mut nameless = Glyph::new("half", Vec::new(), 560.0);
        nameless.reordering = half.reordering;
        let err = nameless
            .validate()
            .expect_err("a form of no letter is not valid");
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(err.message.contains("no letter"), "{err}");
        assert!(err.hint.is_some(), "{err}");
    }

    #[test]
    fn a_conjunct_names_the_consonants_it_is_built_from() {
        let mut one = Glyph::new("ka_ssa", Vec::new(), 560.0);
        one.reordering = Some(Reordering {
            conjunct_of: vec!["ka".into()],
            half_form: None,
            reph: false,
        });
        let err = one
            .validate()
            .expect_err("a conjunct of one consonant says nothing");
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(err.message.contains("one consonant"), "{err}");

        one.reordering = Some(Reordering {
            conjunct_of: vec!["ka".into(), "ssa".into()],
            half_form: None,
            reph: false,
        });
        one.validate().expect("two consonants make a conjunct");
    }

    // A glyph is one kind of form. An empty descriptor or two kinds at once
    // would leave the generator guessing in which feature the glyph ships.
    #[test]
    fn a_reordering_says_exactly_one_kind_of_form() {
        let mut glyph = Glyph::new("ka.half", Vec::new(), 560.0);
        glyph.reordering = Some(Reordering::default());
        let err = glyph.validate().expect_err("an empty form says nothing");
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(err.message.contains("says nothing"), "{err}");
        assert!(err.hint.is_some(), "{err}");

        glyph.reordering = Some(Reordering {
            conjunct_of: vec!["ka".into(), "ssa".into()],
            half_form: Some(HalfForm::Half),
            reph: false,
        });
        let err = glyph
            .validate()
            .expect_err("a conjunct is not also a half form");
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(err.message.contains("more than one form"), "{err}");

        glyph.reordering = Some(Reordering {
            conjunct_of: Vec::new(),
            half_form: None,
            reph: true,
        });
        glyph.validate().expect("a reph is a form");
    }

    // A glyph that does not reorder carries no descriptor, so its JSON, and
    // its UFO lib, are exactly what they were.
    #[test]
    fn only_a_reordering_glyph_carries_a_descriptor() {
        let plain = Glyph::new("ka", vec!['क'], 560.0);
        let json = serde_json::to_value(&plain).expect("serializes");
        assert!(json.get("reordering").is_none(), "{json}");
        let back: Glyph = serde_json::from_value(json).expect("reads back");
        assert_eq!(back, plain);

        let mut conjunct = Glyph::new("ka_ssa", Vec::new(), 560.0);
        conjunct.reordering = Some(Reordering {
            conjunct_of: vec!["ka".into(), "ssa".into()],
            half_form: None,
            reph: false,
        });
        let json = serde_json::to_value(&conjunct).expect("serializes");
        assert_eq!(
            json["reordering"],
            serde_json::json!({ "conjunct_of": ["ka", "ssa"] })
        );
        // `reph` is false, so it is left out entirely.
        assert!(json["reordering"].get("reph").is_none(), "{json}");
        let back: Glyph = serde_json::from_value(json).expect("reads back");
        assert_eq!(back, conjunct);
    }

    fn anchor(name: &str, x: f64, y: f64) -> Anchor {
        Anchor {
            name: name.into(),
            x,
            y,
        }
    }

    // An anchor's name carries both sides of an attachment, which is what the
    // compiler reads to write `mark` and `mkmk`. The model reads the same
    // name, so the two cannot disagree about which glyph is a mark.
    #[test]
    fn a_mark_anchor_names_the_group_it_attaches_to() {
        assert_eq!(mark_group("_top"), Some("top"));
        assert_eq!(mark_group("_bottom"), Some("bottom"));
        // The base side, a nameless mark, and a component marker are not
        // mark anchors.
        assert_eq!(mark_group("top"), None);
        assert_eq!(mark_group("_"), None);
        assert_eq!(mark_group("_1"), None);
    }

    #[test]
    fn a_glyph_is_a_mark_because_of_its_anchors() {
        let mut base = Glyph::new("ko_kai", vec!['ก'], 600.0);
        base.anchors = vec![anchor("top", 300.0, 620.0), anchor("bottom", 300.0, -40.0)];
        assert!(!base.is_mark());
        assert_eq!(base.base_anchor("top").map(|a| a.y), Some(620.0));
        assert_eq!(base.base_anchor("_top"), None);

        // An above vowel attaches to a base and offers a place for a tone
        // mark to stack on it: one `_top`, one `top`.
        let mut vowel = Glyph::new("sara_i", vec!['ิ'], 0.0);
        vowel.anchors = vec![anchor("_top", 0.0, 620.0), anchor("top", 0.0, 800.0)];
        assert!(vowel.is_mark());
        let groups: Vec<&str> = vowel.mark_anchors().map(|(g, _)| g).collect();
        assert_eq!(groups, ["top"]);
        assert_eq!(vowel.base_anchor("top").map(|a| a.y), Some(800.0));

        let plain = Glyph::new("n", vec!['n'], 520.0);
        assert!(!plain.is_mark());
        assert_eq!(plain.mark_anchors().count(), 0);
    }
}

/// One code point as a person types it: a single character (`a`, `ж`) or its
/// number (`U+0061`, `u+0061`, `0x61`, or the four to six hex digits alone,
/// `049B`, as a chart of code points prints them). Anything else is refused by
/// name, so a typo never silently becomes a different letter or nothing at all.
pub fn parse_code_point(text: &str) -> crate::Result<char> {
    let s = text.trim();
    let hex = s
        .strip_prefix("U+")
        .or_else(|| s.strip_prefix("u+"))
        .or_else(|| s.strip_prefix("0x"))
        // Four to six hex digits are never one character, so they can only
        // be meant as a number.
        .or_else(|| {
            ((4..=6).contains(&s.len()) && s.chars().all(|c| c.is_ascii_hexdigit())).then_some(s)
        });
    if let Some(h) = hex {
        return u32::from_str_radix(h, 16)
            .ok()
            .and_then(char::from_u32)
            .ok_or_else(|| {
                crate::Error::new(
                    crate::ErrorCode::Validation,
                    format!("`{s}` is not a code point"),
                )
                .with_hint("Write it as U+ and four hex digits, like U+0061.")
            });
    }
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(c),
        _ => Err(crate::Error::new(
            crate::ErrorCode::Validation,
            format!("`{s}` is not a single character or U+XXXX"),
        )
        .with_hint("Write one letter, like a, or its number, like U+0061.")),
    }
}

/// Code points typed as a comma-separated list (`U+0061, b`); empty parts are
/// skipped, and the first one that is not a code point refuses the whole list.
pub fn parse_code_points(text: &str) -> crate::Result<Vec<char>> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(parse_code_point)
        .collect()
}

// Why not the CLI or the UI: only the apps' Unicodes sheets read a typed list of code points,
// and a UI scenario would need a trip through the sheet for every spelling; the CLI takes one
// code point per `--unicode`.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod code_point_tests {
    use super::*;

    #[test]
    fn code_points_are_read_in_every_spelling_and_typos_are_refused() {
        assert_eq!(
            parse_code_points("U+0061, b, u+0063, 0x64, ж").unwrap(),
            vec!['a', 'b', 'c', 'd', 'ж']
        );
        assert_eq!(parse_code_points(" , ").unwrap(), Vec::<char>::new());
        assert!(parse_code_points("U+0061, abc").is_err());
        assert!(parse_code_points("U+ZZZZ").is_err());
    }
}
