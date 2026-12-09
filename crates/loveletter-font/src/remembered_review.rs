//! What a review of the whole font keeps for the next one. The review of a
//! glyph reads the glyph, the glyphs that it is drawn from and named after,
//! and a few measures of the whole font: the Han set's medians, the font's
//! settings, and for a letter, the letters of its line. Each glyph's findings
//! are kept beside a stamp of everything that its review read. After an
//! edit, the next review compares the stamps and reviews again only the
//! glyphs whose stamp moved. An edit that moves a measure of the whole font
//! moves the stamp of every glyph that is compared with it, and those
//! glyphs are reviewed again.
//!
//! A stamp is FNV-1a over what it covers, written as JSON where it is data.
//! Equal stamps prove equal inputs, so a glyph whose stamp did not move
//! gets its kept findings, and the reply equals the reply of a review that
//! reads every glyph again.
//!
//! The stamps are of two kinds, because the two kinds of glyph read the font
//! differently:
//! - a glyph set on the em (an ideograph, a kana, a mark of Han text) is
//!   compared with the Han set's medians and reads the forms of its parts;
//! - any other glyph is compared with every letter of the font (the marks,
//!   feet and mouths of its siblings, the sets of letters, the spacing rule).
//!   Its stamp covers every such glyph, so an edit to one letter reviews all
//!   of them again, and an edit to an ideograph none of them.

use std::collections::{BTreeMap, HashMap};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::han_evenness::HanGlyphMeasure;
use crate::model::{Font, Glyph};
use crate::review::Finding;

/// What a review of the whole font kept for the next one, each beside the
/// stamp of what it was worked out from:
/// - each glyph's findings;
/// - each ideograph's measures;
/// - each part's findings where it is used;
/// - the pen scale that each glyph draws its parts at.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RememberedReview {
    /// Each glyph's own findings, before the findings about it as a part.
    #[serde(default)]
    glyphs: BTreeMap<String, KeptGlyph>,
    /// Each ideograph's measures, which the Han set's medians come from.
    #[serde(default)]
    measures: BTreeMap<String, KeptMeasure>,
    /// What showed where each part is used.
    #[serde(default)]
    parts: BTreeMap<String, KeptPart>,
    /// The pen scale that each glyph draws its parts at (see
    /// `part_ink::drawn_pen_scale`), which the review of a part reads for
    /// each glyph that places it.
    #[serde(default)]
    pens: BTreeMap<String, KeptPen>,
}

impl RememberedReview {
    /// How many glyphs it keeps the findings of.
    pub fn glyphs(&self) -> usize {
        self.glyphs.len()
    }

    pub(crate) fn glyph(&self, name: &str, stamp: u64) -> Option<&KeptGlyph> {
        self.glyphs.get(name).filter(|k| k.stamp == stamp)
    }

    pub(crate) fn measure(&self, name: &str, stamp: u64) -> Option<&HanGlyphMeasure> {
        self.measures
            .get(name)
            .filter(|k| k.stamp == stamp)
            .map(|k| &k.measure)
    }

    pub(crate) fn part(&self, name: &str, stamp: u64) -> Option<&[Finding]> {
        self.parts
            .get(name)
            .filter(|k| k.stamp == stamp)
            .map(|k| k.findings.as_slice())
    }

    /// What showed where the part `name` is used, as this review keeps it.
    pub(crate) fn part_findings(&self, name: &str) -> &[Finding] {
        self.parts.get(name).map_or(&[], |k| k.findings.as_slice())
    }

    pub(crate) fn pen(&self, name: &str, stamp: u64) -> Option<f64> {
        self.pens
            .get(name)
            .filter(|k| k.stamp == stamp)
            .map(|k| k.scale)
    }

    pub(crate) fn keep_pen(&mut self, name: &str, stamp: u64, scale: f64) {
        self.pens.insert(name.to_owned(), KeptPen { stamp, scale });
    }

    pub(crate) fn keep_glyph(&mut self, name: &str, kept: KeptGlyph) {
        self.glyphs.insert(name.to_owned(), kept);
    }

    pub(crate) fn keep_measure(&mut self, name: &str, stamp: u64, measure: HanGlyphMeasure) {
        self.measures
            .insert(name.to_owned(), KeptMeasure { stamp, measure });
    }

    pub(crate) fn keep_part(&mut self, name: &str, stamp: u64, findings: Vec<Finding>) {
        self.parts
            .insert(name.to_owned(), KeptPart { stamp, findings });
    }
}

/// One glyph's findings, and what its outline checks found and where, for
/// the review of the parts that it places.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct KeptGlyph {
    pub(crate) stamp: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) findings: Vec<Finding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) spots: Vec<KeptSpot>,
}

/// A fault that a glyph's outline checks found, and the points that it was
/// read at (see `part_in_users::Spot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct KeptSpot {
    pub(crate) code: String,
    pub(crate) at: Vec<[f64; 2]>,
}

impl From<&crate::part_in_users::Spot> for KeptSpot {
    fn from(spot: &crate::part_in_users::Spot) -> KeptSpot {
        KeptSpot {
            code: spot.code.clone(),
            at: spot.at.iter().map(|p| [p.x, p.y]).collect(),
        }
    }
}

impl From<&KeptSpot> for crate::part_in_users::Spot {
    fn from(spot: &KeptSpot) -> crate::part_in_users::Spot {
        crate::part_in_users::Spot {
            code: spot.code.clone(),
            at: spot
                .at
                .iter()
                .map(|[x, y]| kurbo::Point::new(*x, *y))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptMeasure {
    stamp: u64,
    measure: HanGlyphMeasure,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptPen {
    stamp: u64,
    scale: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptPart {
    stamp: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    findings: Vec<Finding>,
}

/// FNV-1a, 64 bits, as `Font::content_stamp` uses it. It takes JSON through
/// `std::io::Write`, so a glyph is stamped without being written out first.
#[derive(Clone, Copy)]
pub(crate) struct Stamper(u64);

impl Stamper {
    pub(crate) fn new(kind: &str) -> Stamper {
        Stamper(0xcbf2_9ce4_8422_2325).text(kind)
    }

    fn bytes(mut self, bytes: &[u8]) -> Stamper {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
        self
    }

    /// A text, with its length first, so that two texts in a row never read
    /// as one.
    pub(crate) fn text(self, text: &str) -> Stamper {
        self.number(text.len() as u64).bytes(text.as_bytes())
    }

    pub(crate) fn number(self, n: u64) -> Stamper {
        self.bytes(&n.to_le_bytes())
    }

    pub(crate) fn flag(self, yes: bool) -> Stamper {
        self.bytes(&[u8::from(yes)])
    }

    /// `value` as JSON. A value that cannot be written as JSON stamps as a
    /// marker of its own, which matches no other stamp of a value.
    pub(crate) fn json<T: Serialize + ?Sized>(mut self, value: &T) -> Stamper {
        if serde_json::to_writer(&mut self, value).is_err() {
            self = self.text("\u{0}unwritable");
        }
        self.bytes(b"\n")
    }

    pub(crate) fn done(self) -> u64 {
        self.0
    }
}

impl std::io::Write for Stamper {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        *self = self.bytes(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A glyph that a stamp names but the font lacks.
const MISSING: u64 = 0x6d69_7373_696e_6721;

/// How many steps the stamp of a glyph follows the glyphs that it is named
/// after (the base of `a.alt`, the letters of a ligature, the glyph that a
/// form is a form of): as many as the font follows to learn a glyph's script
/// and whether it stands on the em (see `Font::script_of_glyph`).
const NAMED_STEPS: usize = 4;

/// The stamps that a review of the whole font keys its results by.
pub(crate) struct Stamps<'f> {
    /// Each glyph with the glyphs that it is drawn from, to the last part,
    /// and the glyphs that it is named after, [`NAMED_STEPS`] steps deep.
    near: HashMap<&'f str, u64>,
    /// The glyphs that place each glyph as a part, by name.
    placed_by: HashMap<&'f str, Vec<&'f str>>,
    /// The glyphs that state themselves a position form of each glyph
    /// (`glyph position-form`), in the glyph order.
    stated: HashMap<&'f str, Vec<&'f str>>,
    /// The font's settings, as the review of a glyph set on the em reads
    /// them: everything but its glyphs, its kerning and its notes.
    font_on_em: u64,
    /// The font's settings, as the review of any other glyph reads them:
    /// everything but its glyphs and its notes.
    font_on_line: u64,
    /// Every glyph that is not set on the em, which the review of each such
    /// glyph is compared with.
    letters: u64,
    /// Whether each glyph is set on the em.
    on_em: HashMap<&'f str, bool>,
}

impl<'f> Stamps<'f> {
    /// The stamps of `font`'s glyphs and settings.
    pub(crate) fn of(font: &'f Font) -> Stamps<'f> {
        let own: HashMap<&str, u64> = font
            .glyphs
            .par_iter()
            .map(|(name, g)| (name.as_str(), Stamper::new("glyph").json(g).done()))
            .collect();
        let mut deep: HashMap<&str, u64> = HashMap::with_capacity(own.len());
        for name in font.glyphs.keys() {
            drawn_from(font, name, &own, &mut deep, &mut Vec::new());
        }
        // Each step stamps a glyph with the stamps of the glyphs that it is
        // named after, as the step before left them.
        let mut near = deep.clone();
        for _ in 0..NAMED_STEPS {
            near = font
                .glyphs
                .par_iter()
                .map(|(name, g)| {
                    let mut s = Stamper::new("near").number(deep[name.as_str()]);
                    for other in named_after(g) {
                        s = s
                            .text(other)
                            .number(near.get(other).copied().unwrap_or(MISSING));
                    }
                    (name.as_str(), s.done())
                })
                .collect();
        }
        let mut placed_by: HashMap<&str, Vec<&str>> = HashMap::new();
        for g in font.glyphs.values() {
            for c in &g.components {
                placed_by
                    .entry(c.base.as_str())
                    .or_default()
                    .push(g.name.as_str());
            }
        }
        let mut stated: HashMap<&str, Vec<&str>> = HashMap::new();
        for g in font.ordered_glyphs() {
            if let Some(form) = &g.position_form {
                stated
                    .entry(form.of.as_str())
                    .or_default()
                    .push(g.name.as_str());
            }
        }
        let on_em: HashMap<&str, bool> = font
            .glyphs
            .par_iter()
            .map(|(name, g)| (name.as_str(), font.full_width(g)))
            .collect();
        let (font_on_em, font_on_line) = font_stamps(font);
        let mut stamps = Stamps {
            near,
            placed_by,
            stated,
            font_on_em,
            font_on_line,
            letters: 0,
            on_em,
        };
        // Every letter, and the order that the font lists them in.
        let mut letters = Stamper::new("letters");
        for g in font
            .glyphs
            .values()
            .filter(|g| !stamps.on_em[g.name.as_str()])
        {
            letters = letters.text(&g.name).number(stamps.own_and_near(g));
        }
        for name in &font.glyph_order {
            if stamps.on_em.get(name.as_str()) == Some(&false) {
                letters = letters.text(name);
            }
        }
        stamps.letters = letters.done();
        stamps
    }

    /// Whether `glyph` is set on the em, as the review reads it.
    pub(crate) fn on_em(&self, glyph: &Glyph) -> bool {
        self.on_em
            .get(glyph.name.as_str())
            .copied()
            .unwrap_or(false)
    }

    /// The glyph's own stamp with the glyphs that it is drawn from and named
    /// after, and whether other glyphs place it.
    fn own_and_near(&self, glyph: &Glyph) -> u64 {
        let users = self
            .placed_by
            .get(glyph.name.as_str())
            .map_or(&[][..], Vec::as_slice);
        Stamper::new("glyph and near")
            .number(
                self.near
                    .get(glyph.name.as_str())
                    .copied()
                    .unwrap_or(MISSING),
            )
            .flag(!users.is_empty())
            .flag(users.iter().any(|u| *u != glyph.name))
            .done()
    }

    /// The stamp of what an ideograph's measures are read from (see
    /// `han_evenness::measure_han_glyph`).
    pub(crate) fn measure(&self, glyph: &Glyph) -> u64 {
        Stamper::new("measure")
            .number(self.font_on_em)
            .number(
                self.near
                    .get(glyph.name.as_str())
                    .copied()
                    .unwrap_or(MISSING),
            )
            .done()
    }

    /// The stamp of what the pen scale that a glyph draws its parts at is
    /// read from (see `part_ink::drawn_pen_scale`).
    pub(crate) fn drawn_pen(&self, glyph: &Glyph) -> u64 {
        Stamper::new("drawn pen")
            .number(self.font_on_em)
            .number(
                self.near
                    .get(glyph.name.as_str())
                    .copied()
                    .unwrap_or(MISSING),
            )
            .done()
    }

    /// The stamp of what the review of `glyph` reads, besides the measures
    /// that it is compared with, which `against` stamps. `font` is the font
    /// that the stamps were read from, with its parts read once (see
    /// `han_structure::with_parts_read`).
    pub(crate) fn review(&self, font: &Font, glyph: &Glyph, against: &Against) -> u64 {
        let s = Stamper::new("review")
            .number(self.own_and_near(glyph))
            .flag(against.mid);
        if !self.on_em(glyph) {
            return s.number(self.font_on_line).number(self.letters).done();
        }
        // A character set on the em reads the forms of its parts: the
        // forms that the font draws for each part, and the glyph that
        // carries each of their characters.
        let mut s = s.number(self.font_on_em).number(against.han_set);
        for c in &glyph.components {
            s = s.text(&c.base).number(self.forms_of_name(font, &c.base));
            if let Some(base) = font.glyphs.get(&c.base) {
                for ch in &base.unicodes {
                    s = s.number(self.forms_of_char(font, *ch));
                }
            }
        }
        if let Some(structure) = &glyph.structure {
            for ch in structure.chars() {
                s = s.number(self.forms_of_char(font, ch));
            }
        }
        s.done()
    }

    /// The stamp of the glyph named `name` and of every glyph that may stand
    /// for it in a slot: the glyphs named after it (`uni6C34.left`) and those
    /// that state themselves its form.
    fn forms_of_name(&self, font: &Font, name: &str) -> u64 {
        let mut s = Stamper::new("forms of a name").text(name).number(
            font.glyphs
                .get(name)
                .map_or(MISSING, |g| self.own_and_near(g)),
        );
        let prefix = format!("{name}.");
        for (other, g) in font
            .glyphs
            .range(prefix.clone()..)
            .take_while(|(n, _)| n.starts_with(&prefix))
        {
            s = s.text(other).number(self.own_and_near(g));
        }
        for other in self.stated.get(name).map_or(&[][..], Vec::as_slice) {
            let g = font.glyphs.get(*other);
            s = s
                .text(other)
                .number(g.map_or(MISSING, |g| self.own_and_near(g)));
        }
        s.done()
    }

    /// The stamp of the glyph that carries `c` and of its forms, and of the
    /// glyphs that carry the forms of `c` that Unicode encodes.
    fn forms_of_char(&self, font: &Font, c: char) -> u64 {
        let carrier = |c: char| crate::han_structure::glyph_for_char(font, c).map(|g| &g.name);
        let mut s = Stamper::new("forms of a character").number(u64::from(c));
        if let Some(name) = carrier(c) {
            s = s.number(self.forms_of_name(font, name));
        }
        for known in crate::han_structure::BUILT_IN_FORMS
            .iter()
            .filter(|k| k.of == c)
        {
            s = s.number(u64::from(known.form));
            if let Some(name) = carrier(known.form) {
                s = s.number(self.forms_of_name(font, name));
            }
        }
        s.done()
    }

    /// The stamp of what the review of part `part` where it is used reads:
    /// the part, and each glyph that places it with the stamp of its own
    /// review, whose faults the finding counts. `users` lists them as
    /// `part_in_users` reads them.
    pub(crate) fn part(
        &self,
        part: &Glyph,
        users: &[(&Glyph, usize)],
        reviewed: &HashMap<&str, u64>,
    ) -> u64 {
        let mut s = Stamper::new("part")
            .number(self.font_on_em)
            .number(self.own_and_near(part));
        for (user, i) in users {
            s = s
                .text(&user.name)
                .number(*i as u64)
                .number(reviewed.get(user.name.as_str()).copied().unwrap_or(MISSING));
        }
        s.done()
    }
}

/// What the review of every glyph is compared with, besides the font's
/// settings and its letters.
pub(crate) struct Against {
    /// The Han set's medians, and whether the set is large enough to judge.
    pub(crate) han_set: u64,
    /// Whether the font joins at the middle (see `cursive::with_mid_known`).
    pub(crate) mid: bool,
}

impl Against {
    pub(crate) fn of(set: &crate::han_evenness::HanSet, mid: bool) -> Against {
        Against {
            han_set: Stamper::new("han set")
                .flag(set.judges())
                .number(set.face_width.to_bits())
                .number(set.face_height.to_bits())
                .number(set.ink.to_bits())
                .number(set.inner_space.to_bits())
                .done(),
            mid,
        }
    }
}

/// The glyphs that the font reads in place of `glyph` to learn its script
/// and how it stands on a line: the base that its name is a form of, the
/// letters of a ligature, its parts, and the glyph that it is an alternate
/// or a position form of.
fn named_after(glyph: &Glyph) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let base = glyph.name.split_once('.').map(|(b, _)| b);
    let names = base
        .into_iter()
        .chain(glyph.ligature_of.iter().map(String::as_str))
        .chain(glyph.components.iter().map(|c| c.base.as_str()))
        .chain(glyph.alternate.iter().map(|a| a.of.as_str()))
        .chain(glyph.position_form.iter().map(|f| f.of.as_str()));
    for name in names {
        if name != glyph.name && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// The stamp of `name` with every glyph that it is drawn from, to the last
/// part, kept in `deep`. `path` holds the glyphs being stamped above this
/// one, so that a part that places itself again ends the walk.
fn drawn_from<'f>(
    font: &'f Font,
    name: &'f str,
    own: &HashMap<&'f str, u64>,
    deep: &mut HashMap<&'f str, u64>,
    path: &mut Vec<&'f str>,
) -> u64 {
    if let Some(stamp) = deep.get(name) {
        return *stamp;
    }
    let Some((key, glyph)) = font.glyphs.get_key_value(name) else {
        return MISSING;
    };
    if path.contains(&name) {
        return MISSING;
    }
    path.push(key.as_str());
    let mut s = Stamper::new("deep").number(own[key.as_str()]);
    for c in &glyph.components {
        let base = font
            .glyphs
            .get_key_value(c.base.as_str())
            .map(|(k, _)| k.as_str());
        let stamp = match base {
            Some(base) => drawn_from(font, base, own, deep, path),
            None => MISSING,
        };
        s = s.text(&c.base).number(stamp);
    }
    path.pop();
    let stamp = s.done();
    deep.insert(key.as_str(), stamp);
    stamp
}

/// The font without its glyphs as two stamps: as the review of a glyph set
/// on the em reads it, and as the review of any other glyph reads it. Every
/// field is named here, so that a field added to the font must be placed.
fn font_stamps(font: &Font) -> (u64, u64) {
    let Font {
        info,
        metrics,
        style,
        script_styles,
        classification,
        brief,
        template,
        monospace,
        target,
        frequency_list,
        axes,
        masters,
        // The order of the glyphs reaches a review only through the glyphs
        // that come first for a character or a form, which the stamps of
        // the forms cover, and through the letters, which their stamp covers.
        glyph_order: _,
        glyphs: _,
        kerning,
        hand_kerning,
        kern_marks,
        voice,
        auto_kerning,
        spacing,
        groups,
        // Notes and the sample phrases are never reviewed.
        notes: _,
        join_style,
        join_alternates,
        join_engine,
        draw_engine,
        join_marks,
        join_weights,
        reference_marks,
        exit_reaches,
        natural_variation,
        feature_names,
        vertical,
        proportional,
        vertical_kerning,
        vertical_hand_kerning,
        sample_phrases: _,
        weight_policy,
    } = font;
    let on_em = Stamper::new("font on the em")
        .json(info)
        .json(metrics)
        .json(style)
        .json(script_styles)
        .json(classification)
        .json(brief)
        .json(template)
        .json(monospace)
        .json(target)
        .json(frequency_list)
        .json(axes)
        .json(masters)
        .json(spacing)
        .json(join_style)
        .json(join_alternates)
        .json(join_engine)
        .json(draw_engine)
        .json(exit_reaches)
        .json(natural_variation)
        .json(feature_names)
        .json(vertical)
        .json(weight_policy);
    // The review of a glyph set on the em reads no kerning, no kerning
    // groups and no proportional advances. An edit kerns its letters again
    // or measures a kana's advance again, and the ideographs need not be
    // reviewed for that.
    let on_line = on_em
        .text("and on the line")
        .json(kerning)
        .json(hand_kerning)
        .json(kern_marks)
        .json(voice)
        .json(auto_kerning)
        .json(groups)
        .json(join_marks)
        .json(join_weights)
        .json(reference_marks)
        .json(proportional)
        .json(vertical_kerning)
        .json(vertical_hand_kerning);
    (on_em.done(), on_line.done())
}

/// The pen scale that each glyph draws its parts at, as the review of the
/// parts asks for it: kept by an earlier review while the glyph's stamp
/// stands, or worked out once in this review.
pub(crate) struct DrawnPens<'a, 'f> {
    font: &'f Font,
    stamps: &'a Stamps<'f>,
    kept: &'a RememberedReview,
    worked_out: std::sync::Mutex<HashMap<String, f64>>,
}

impl<'a, 'f> DrawnPens<'a, 'f> {
    pub(crate) fn new(
        font: &'f Font,
        stamps: &'a Stamps<'f>,
        kept: &'a RememberedReview,
    ) -> DrawnPens<'a, 'f> {
        DrawnPens {
            font,
            stamps,
            kept,
            worked_out: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// The pen scale that `glyph` draws its parts at.
    pub(crate) fn of(&self, glyph: &Glyph) -> crate::Result<f64> {
        if let Some(scale) = self.kept.pen(&glyph.name, self.stamps.drawn_pen(glyph)) {
            return Ok(scale);
        }
        let known = self
            .worked_out
            .lock()
            .ok()
            .and_then(|m| m.get(&glyph.name).copied());
        if let Some(scale) = known {
            return Ok(scale);
        }
        let scale = crate::part_ink::drawn_pen_scale(self.font, glyph)?;
        if let Ok(mut m) = self.worked_out.lock() {
            m.insert(glyph.name.clone(), scale);
        }
        Ok(scale)
    }

    /// Keep in `remembered` the pen scale of each of `glyphs` that this
    /// review worked out or that the earlier review kept and still holds.
    pub(crate) fn keep_in(self, remembered: &mut RememberedReview, glyphs: &[&Glyph]) {
        let worked_out = self.worked_out.into_inner().unwrap_or_default();
        for g in glyphs {
            let stamp = self.stamps.drawn_pen(g);
            let scale = worked_out
                .get(&g.name)
                .copied()
                .or_else(|| self.kept.pen(&g.name, stamp));
            if let Some(scale) = scale {
                remembered.keep_pen(&g.name, stamp, scale);
            }
        }
    }
}
