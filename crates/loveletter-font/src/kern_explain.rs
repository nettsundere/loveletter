//! Why a pair is kerned as it is. The explanation comes from the same
//! function that the kerning itself reads its kern from
//! (`spacing::kern_reasons`). So what this module reports cannot contradict
//! what `kern auto` does. Beside it, the reply shows what the font holds for
//! the pair, and whether the two match.

use schemars::JsonSchema;
use serde::Serialize;

use crate::layout::{KERN_GROUP_LEFT, KERN_GROUP_RIGHT, kern_entry};
use crate::model::{Font, Glyph, Voice};
use crate::spacing::{
    KernDecision, KernPolicy, KernReasons, PairKind, VoiceSource, effective_model,
    explain_pairs_with, never_kerned, stands_as,
};
use crate::word_spacing::{word_pairs, words_hold};
use crate::{Error, ErrorCode, Result};

/// The entry of the kerning table that text reads a pair's kern from.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct KernEntry {
    /// The entry's sides: the glyphs themselves or their kerning classes.
    pub left: String,
    pub right: String,
    pub value: f64,
    /// Whether a person set it.
    pub by_hand: bool,
}

/// One pair explained: the steps that the measure went through for it, what
/// the font holds, and whether the two match.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct KernExplanation {
    /// The requested sides: glyph names or kerning class names.
    pub left: String,
    pub right: String,
    /// The glyphs that the measure read. A kerning class is read by its
    /// first member, and so is a glyph that belongs to a class. That is the
    /// glyph that `kern auto` measured for the whole class.
    pub measured: [String; 2],
    /// For a glyph without a code point that stands for another in text:
    /// the glyph that its side facing the other glyph is kerned as.
    /// - A ligature of letters: its last letter on the left of the pair, its
    ///   first on the right (`f_i` after T is kerned as `f`).
    /// - An alternate of a letter or a mark (`a.alt`): its base.
    ///
    /// `None` for any other glyph, and for a class.
    pub stands_as: [Option<String>; 2],
    /// The voice that the measure ran in: the one that `kern auto` kerns the
    /// font in.
    pub voice: Voice,
    /// Where that voice comes from.
    pub voice_source: VoiceSource,
    /// The steps that the measure went through, in font units, with numbers
    /// to a tenth.
    pub measure: KernReasons,
    /// Whether the font's kerning is kept up to date with its shapes (a
    /// whole-font `kern auto` ran and was not turned off). If so, the
    /// measure is read with the settings that the run used.
    pub follows: bool,
    /// Whether the font's run keeps only the pairs that occur in words, and
    /// no word contains this pair. If so, the run leaves the pair out,
    /// whatever the measure gives.
    pub left_out_by_words: bool,
    /// The entry that text reads the pair's kern from: its own, or its
    /// classes'. `None` when the font holds nothing for the pair.
    pub entry: Option<KernEntry>,
    /// The kern that text set in the font shows for the pair.
    pub effective: f64,
    /// Whether the font shows the kern that its kerning run gives the pair.
    pub agrees: bool,
    /// A capital in the pair whose ink passes its advance on the side that
    /// faces the other glyph (Г's arm before Р). The shape, not the kern, is
    /// the problem, and `because` says so and gives the fix. Empty for any
    /// other pair.
    pub overhang: Vec<crate::overhang::Overhang>,
    /// Why the measure gives the value that it gives, in a sentence.
    pub because: String,
    /// What the font holds beside that, in a sentence.
    pub in_font: String,
    /// The next step where the two differ.
    pub next: Option<String>,
}

/// Explain one pair in the voice that `kern auto` kerns the font in, with
/// the settings that the font's own run used. A side is a glyph name or a
/// kerning class name. A class is read by its first member. So is a glyph
/// that belongs to a class on that side, because `kern auto` measured that
/// member for it. The exception is when the table holds a pair of the
/// glyph's own on that side (a class member whose own ink differs from its
/// class). For that glyph, the run read the glyph itself. The explanation
/// covers the kern that the table holds for the pair, not a reading that
/// the run never made.
pub fn explain_pair(font: &Font, left: &str, right: &str) -> Result<KernExplanation> {
    let (left_side, l) = side(font, left, KERN_GROUP_LEFT)?;
    let (right_side, r) = side(font, right, KERN_GROUP_RIGHT)?;
    let own = kern_entry(font, left, right).map(|(el, er, _)| (el == left, er == right));
    let is_glyph = |name: &str| font.glyphs.contains_key(name);
    let l = match own {
        Some((true, _)) if is_glyph(left) => left.to_owned(),
        _ => l,
    };
    let r = match own {
        Some((_, true)) if is_glyph(right) => right.to_owned(),
        _ => r,
    };
    let (model, voice, voice_source) = effective_model(font)?;
    let run = font.auto_kerning.as_ref();
    // A glyph that the whole-font run never pairs is left alone before any
    // measuring. Otherwise the explanation is the measure's own. Where the
    // request named a glyph, the rule is about that glyph.
    let asked = |side: &str, read: &String| {
        if font.glyphs.contains_key(side) {
            side.to_owned()
        } else {
            read.clone()
        }
    };
    let alone = [asked(left, &l), asked(right, &r)]
        .into_iter()
        .find_map(|name| {
            let glyph = font.glyphs.get(name.as_str())?;
            let policy = never_kerned(font, glyph)
                .or_else(|| glyph.outline.is_empty().then_some(KernPolicy::NoOutline))?;
            Some((policy, name))
        });
    let (measure, about) = match alone {
        Some((policy, name)) => (KernReasons::left_alone(policy), Some(name)),
        None => {
            let pair = [(l.clone(), r.clone())];
            let tightness = run.and_then(|run| run.tightness);
            let read = explain_pairs_with(&model, font, &pair, tightness)?
                .into_iter()
                .next()
                .flatten();
            (
                read.unwrap_or_else(|| KernReasons::left_alone(KernPolicy::NoOutline)),
                None,
            )
        }
    };
    let measure = to_a_tenth(measure);
    // A run limited to words leaves out a pair that no word contains.
    let left_out_by_words = match run {
        Some(run) if run.words && measure.kern.is_some() => {
            let pairs = word_pairs(font, &run.own_words)?;
            let members = |side: &str| -> Vec<String> {
                font.groups
                    .get(side)
                    .cloned()
                    .unwrap_or_else(|| vec![side.to_owned()])
            };
            !words_hold(font, &members, &pairs.weight, &left_side, &right_side)
        }
        _ => false,
    };
    let given = match measure.kern {
        Some(_) if left_out_by_words => Given::LeftOut,
        Some(kern) => Given::Kern(kern),
        None => Given::Alone,
    };
    let entry = kern_entry(font, left, right).map(|(el, er, value)| KernEntry {
        left: el.to_owned(),
        right: er.to_owned(),
        value,
        by_hand: font.kerned_by_hand(el, er),
    });
    let effective = entry.as_ref().map_or(0.0, |e| e.value);
    let agrees = given.kern() == effective;
    // A ligature of letters is kerned by the letter on the side that faces
    // the other glyph, and an alternate by its base.
    let stands_as = [
        font.glyphs.get(left).and_then(|g| stands_as(font, g, 0)),
        font.glyphs.get(right).and_then(|g| stands_as(font, g, 1)),
    ];
    let mut because = because(left, right, &measure, about.as_deref());
    for (name, as_glyph, which, beside) in [
        (left, &stands_as[0], "last", "what follows it"),
        (right, &stands_as[1], "first", "what stands before it"),
    ] {
        let Some(as_glyph) = as_glyph else { continue };
        let ligature = font
            .glyphs
            .get(name)
            .is_some_and(|g| !g.ligature_of.is_empty());
        because.push_str(&if ligature {
            format!(
                ". `{name}` is a ligature of letters: beside {beside} it is kerned as its {which} letter, `{as_glyph}`"
            )
        } else {
            format!(
                ". `{name}` has no code point of its own: it is an alternate, kerned as `{as_glyph}` is, by its own shape"
            )
        });
    }
    for name in [left, right] {
        if let Some(note) = font.glyphs.get(name).and_then(private_use_note) {
            because.push_str(&note);
        }
    }
    // A capital whose arm passes its advance toward the other glyph: no kern
    // fixes the pair, and the explanation says what does.
    let (overhang, shape) = crate::overhang::explain(font, &l, &r)?;
    because.push_str(&shape);
    let in_font = in_font(given, entry.as_ref(), effective);
    let next = next_step(font, entry.as_ref(), agrees);
    Ok(KernExplanation {
        left: left.to_owned(),
        right: right.to_owned(),
        measured: [l, r],
        stands_as,
        voice,
        voice_source,
        measure,
        follows: run.is_some(),
        left_out_by_words,
        entry,
        effective,
        agrees,
        overhang,
        because,
        in_font,
        next,
    })
}

/// What a glyph at a Private Use code point means to kerning, as a sentence
/// to add to an explanation. It is either a character of a script that the
/// tool knows there (see [`crate::private_use_scripts`]), or a symbol.
/// `None` for a glyph outside the Private Use Area.
fn private_use_note(glyph: &Glyph) -> Option<String> {
    use crate::private_use_scripts::{PrivateUseRole, in_private_use_area, private_use_char};
    let name = &glyph.name;
    let c = *glyph.unicodes.iter().find(|c| in_private_use_area(**c))?;
    let at = format!("U+{:04X}", u32::from(c));
    let Some(known) = private_use_char(c) else {
        return Some(format!(
            ". `{name}` is at {at}, in the Private Use Area, where no script the tool knows is placed: it is taken for a symbol (a logo, an icon)"
        ));
    };
    let mut script = known.script.to_owned();
    if let Some(first) = script.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let what = match known.role {
        PrivateUseRole::Letter => "a letter, kerned with the letters of its script",
        PrivateUseRole::Figure => "a figure, kerned as a letter is, with the figures of its script",
        PrivateUseRole::Mark => "a mark that rides on its letter, never kerned",
        PrivateUseRole::SentencePunctuation => {
            "punctuation, kerned as a question or exclamation mark is"
        }
    };
    Some(format!(
        ". `{name}` is {script} at {at}, in the Private Use Area where the ConScript registry places it: {what}"
    ))
}

/// What the font's kerning run gives a pair.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Given {
    Kern(f64),
    /// The measure leaves the pair alone.
    Alone,
    /// The measure kerns it, and a run that keeps only the pairs that occur
    /// in words leaves it out.
    LeftOut,
}

impl Given {
    fn kern(self) -> f64 {
        match self {
            Given::Kern(kern) => kern,
            Given::Alone | Given::LeftOut => 0.0,
        }
    }
}

/// A side as the table names it, and the glyph that it is measured by. For
/// a class, and for a glyph in a class whose name starts with `prefix` (the
/// side of the pair that it is on), this is the class and its first member.
/// Otherwise it is the glyph, twice.
fn side(font: &Font, side: &str, prefix: &str) -> Result<(String, String)> {
    if side.starts_with(KERN_GROUP_LEFT) || side.starts_with(KERN_GROUP_RIGHT) {
        let first = font.groups.get(side).and_then(|members| members.first());
        return first
            .map(|first| (side.to_owned(), first.clone()))
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::NotFound,
                    format!("the font has no kerning class `{side}`"),
                )
                .with_hint("Run `kern list` to see the sides the font kerns on, or name a glyph.")
            });
    }
    let glyph = font.glyph(side)?;
    let class = font
        .groups
        .iter()
        .find(|(name, members)| name.starts_with(prefix) && members.contains(&glyph.name));
    Ok(
        match class.and_then(|(name, members)| Some((name, members.first()?))) {
            Some((name, first)) => (name.clone(), first.clone()),
            None => (glyph.name.clone(), glyph.name.clone()),
        },
    )
}

/// The explanation with its numbers rounded to a tenth of a unit, as a reply
/// shows them.
fn to_a_tenth(mut why: KernReasons) -> KernReasons {
    // Adding 0 turns a rounded -0 into 0.
    let tenth = |x: f64| (x * 10.0).round() / 10.0 + 0.0;
    for number in [
        &mut why.slack,
        &mut why.slack_needed,
        &mut why.white,
        &mut why.near,
        &mut why.open,
        &mut why.near_floor,
        &mut why.white_area,
        &mut why.depth,
        &mut why.pull,
        &mut why.wanted,
        &mut why.clearance,
        &mut why.tightest,
        &mut why.touch,
        &mut why.pushed,
        &mut why.smallest,
        &mut why.padding,
        &mut why.kern,
    ] {
        *number = number.map(tenth);
    }
    why.share = why.share.map(|s| (s * 1000.0).round() / 1000.0 + 0.0);
    why
}

/// A number as written in a sentence: whole where it is whole.
fn said(x: f64) -> String {
    format!("{}", (x * 10.0).round() / 10.0 + 0.0)
}

fn said_or_none(x: Option<f64>) -> String {
    said(x.unwrap_or(0.0))
}

/// A fraction as written in a sentence: to a hundredth.
fn said_share(x: Option<f64>) -> String {
    format!("{}", (x.unwrap_or(0.0) * 100.0).round() / 100.0 + 0.0)
}

/// Why the measure gives the pair the value that it gives. `about` names
/// the one glyph that a rule of the policy is about, where the rule is
/// about one glyph.
fn because(left: &str, right: &str, why: &KernReasons, about: Option<&str>) -> String {
    let n = said_or_none;
    match why.decided {
        KernDecision::NeverKerned => left_alone(left, right, why.policy, about),
        KernDecision::NoSlack => match why.slack_needed {
            Some(needed) => format!(
                "`{left}`·`{right}` is not kerned: the two sides' extremes face each other, so there is no room to close up ({} units of slack, {} needed); the sidebearings set this distance",
                n(why.slack),
                said(needed)
            ),
            None => format!(
                "`{left}`·`{right}` is not kerned: the mark has nothing to tuck under or over; the sidebearings set this distance"
            ),
        },
        KernDecision::SlackUnderGate => match why.kind {
            Some(PairKind::MarkLow | PairKind::MarkMid | PairKind::MarkHigh) => format!(
                "`{left}`·`{right}` is not kerned: the mark has {} units of slack, under the {} it needs before it closes up; the sidebearings set this distance",
                n(why.slack),
                n(why.slack_needed)
            ),
            _ => format!(
                "`{left}`·`{right}` is not kerned: it has {} units of slack, under the {} two letters need before they close up; the sidebearings set this distance",
                n(why.slack),
                n(why.slack_needed)
            ),
        },
        KernDecision::WhiteNoGreater => match why.slack {
            Some(slack) => format!(
                "`{left}`·`{right}` is not kerned: it has {} units of slack but shows no more white than two of the font's stems",
                said(slack)
            ),
            None => format!(
                "`{left}`·`{right}` is not kerned: it shows the white two of the font's stems show"
            ),
        },
        KernDecision::NoShare => format!(
            "`{left}`·`{right}` is not kerned: the font's voice gives this kind of pair a share of 0, whatever its pull ({}); `kern voice set` changes the share",
            n(why.pull)
        ),
        KernDecision::HeldByClearance => match why.kern {
            Some(kern) => format!(
                "`{left}`·`{right}` is kerned {}: it wants {}, but ink would come nearer than {} units, so it gets what that leaves",
                said(kern),
                n(why.wanted),
                n(why.clearance)
            ),
            None => format!(
                "`{left}`·`{right}` is not kerned: it wants {}, but ink would come nearer than {} units, and what that leaves is under {}, the smallest kern kept",
                n(why.wanted),
                n(why.clearance),
                n(why.smallest)
            ),
        },
        KernDecision::PushedApart => format!(
            "`{left}`·`{right}` is kerned {}: unkerned, their ink comes within {} units, so they are pushed apart",
            n(why.kern),
            n(why.touch)
        ),
        KernDecision::KeepsItsWidth => format!(
            "`{left}`·`{right}` is not kerned: tabular figures keep their common width so columns line up, and only two figures both padded beyond the figures' own spacing (two 1s) close up"
        ),
        KernDecision::UnderDeadband => format!(
            "`{left}`·`{right}` is not kerned: it wants {}, which is under {}, the smallest kern kept",
            n(why.wanted),
            n(why.smallest)
        ),
        // Under the smallest kern kept, but kept in reduced form: the wanted
        // kern, or what the clearance leaves of it.
        KernDecision::ShrunkUnderDeadband => match (why.wanted, why.tightest) {
            (Some(wanted), Some(tightest)) if wanted < tightest => format!(
                "`{left}`·`{right}` is kerned {}: it wants {}, but ink would come nearer than {} units, and what that leaves is under {}, the smallest kern kept, so it is kept shrunk rather than dropped",
                n(why.kern),
                said(wanted),
                n(why.clearance),
                n(why.smallest)
            ),
            _ => format!(
                "`{left}`·`{right}` is kerned {}: it wants {}, under {}, the smallest kern kept, so it is kept shrunk rather than dropped and does not stand unkerned beside pairs that want a little more",
                n(why.kern),
                n(why.wanted),
                n(why.smallest)
            ),
        },
        // Two tabular figures padded beyond the figures' own spacing: a
        // fraction of the padding is closed.
        KernDecision::KernedAsWanted if why.padding.is_some() => {
            let padding = why.padding.unwrap_or(0.0);
            let closed = -why.wanted.unwrap_or(0.0) / padding.max(f64::MIN_POSITIVE);
            format!(
                "`{left}`·`{right}` is kerned {}: as tabular figures they stand {} units further apart than the figures' own spacing, and {} of that is closed; a column of figures holding the pair shifts by as much",
                n(why.kern),
                said(padding),
                said_share(Some(closed))
            )
        }
        KernDecision::KernedAsWanted => match (why.kind, why.slack_needed) {
            // Beside full-width CJK punctuation: a fraction of the white.
            (None, _) => format!(
                "`{left}`·`{right}` is kerned {}: {} of the {} the white asks, the empty half of the mark's em",
                n(why.kern),
                said_share(why.share),
                n(why.white)
            ),
            // Two letters: the pull is made of slack and white.
            (Some(_), Some(_)) => format!(
                "`{left}`·`{right}` is kerned {}: a pull of {} (slack {}, the white asks {}) by this kind of pair's share of {}",
                n(why.kern),
                n(why.pull),
                n(why.slack),
                n(why.white.map(|w| w.min(0.0))),
                said_share(why.share)
            ),
            // A mark: its slack alone.
            (Some(_), None) => format!(
                "`{left}`·`{right}` is kerned {}: the mark has {} units to tuck in, by this kind of pair's share of {}",
                n(why.kern),
                n(why.slack),
                said_share(why.share)
            ),
        },
    }
}

/// Why the kerning policy leaves `left`·`right` alone, in a sentence. The
/// sentence is about the glyph that the rule is about (the figure, the
/// symbol, the glyph without an outline) when there is one, and otherwise
/// about the pair. It is for a reply that names pairs that a run did not
/// kern (`kern auto --pairs`).
pub fn left_alone_because(font: &Font, left: &str, right: &str, policy: KernPolicy) -> String {
    let about = [left, right].into_iter().find(|name| {
        font.glyphs.get(*name).is_some_and(|glyph| {
            let rule = never_kerned(font, glyph)
                .or_else(|| glyph.outline.is_empty().then_some(KernPolicy::NoOutline));
            rule == Some(policy)
        })
    });
    left_alone(left, right, Some(policy), about)
}

/// The policy's rule, written about the glyph that it is about, or about
/// the pair.
fn left_alone(left: &str, right: &str, policy: Option<KernPolicy>, about: Option<&str>) -> String {
    let pair = format!("`{left}`·`{right}` is never kerned");
    match (policy.unwrap_or(KernPolicy::NoOutline), about) {
        (KernPolicy::NoOutline, Some(g)) => {
            format!("`{g}` has no outline, so there is nothing to measure")
        }
        (KernPolicy::NoOutline, None) => {
            format!("{pair}: one of them has no outline to measure")
        }
        (KernPolicy::Figure, Some(g)) => format!(
            "`{g}` is a numeral outside the ten figures of text (a superior, a fraction, a numeral of another script): it keeps its spacing and is never kerned"
        ),
        (KernPolicy::TabularFigure, Some(g)) => format!(
            "`{g}` is a figure of the tabular set: it keeps its width so the columns it sets line up, and is never kerned"
        ),
        (KernPolicy::TabularFigure, None) => format!(
            "{pair}: a figure of the tabular set keeps its width beside a mark, so the columns it sets line up"
        ),
        (KernPolicy::FigureBesideLetter, _) => {
            format!("{pair}: a figure beside a letter is left to its spacing")
        }
        (KernPolicy::CombiningMark, Some(g)) => {
            format!("`{g}` is a combining mark: it sits on its anchor and is never kerned")
        }
        (KernPolicy::JoinedForm, Some(g)) => format!(
            "`{g}` is a joined form: it carries a join a kern would break, and is never kerned"
        ),
        (KernPolicy::Emoji, Some(g)) => format!("`{g}` is an emoji: emoji are never kerned"),
        (KernPolicy::Symbol, Some(g)) => format!(
            "`{g}` is neither a letter nor a mark of punctuation: symbols keep their spacing and are never kerned"
        ),
        (KernPolicy::HeadlineLetter, Some(g)) => format!(
            "`{g}` is a letter of a script whose headline joins its letters: it is left to its spacing"
        ),
        (KernPolicy::HeadlineLetter, None) => {
            format!(
                "{pair}: a headline joins the letters of this script, so they are left to their spacing"
            )
        }
        (KernPolicy::TwoMarks, _) => {
            format!("{pair}: two marks of punctuation are left to their spacing")
        }
        (KernPolicy::Ideographs, Some(g)) => format!(
            "`{g}` is set full width, as Han text is: it stands on the em and the line is set solid, so it is never kerned (squeezing its punctuation is the `halt` feature's job, not the kern table's)"
        ),
        (KernPolicy::Ideographs, None) => format!(
            "{pair}: Han text is set solid on the em, so an ideograph or a mark of its text is never kerned"
        ),
        (KernPolicy::AcrossScripts, _) => {
            format!("{pair}: the gap between two scripts is the layout's, not kerning's")
        }
        (KernPolicy::MarkDoesNotTuck, _) => {
            format!("{pair}: the mark does not tuck under or over a letter")
        }
        // A rule about one glyph, without knowing which glyph: written about
        // the pair.
        (
            KernPolicy::Figure
            | KernPolicy::CombiningMark
            | KernPolicy::JoinedForm
            | KernPolicy::Emoji
            | KernPolicy::Symbol,
            None,
        ) => format!("{pair}: one of them is a glyph the policy never kerns"),
    }
}

/// What the font holds for the pair beside what its run gives.
fn in_font(given: Given, entry: Option<&KernEntry>, effective: f64) -> String {
    let says = match given {
        Given::Kern(kern) => format!("the measure gives {}", said(kern)),
        Given::Alone => "the measure leaves the pair alone".to_owned(),
        Given::LeftOut => "no word holds the pair, so the font's kerning leaves it out".to_owned(),
    };
    match entry {
        Some(e) if e.by_hand && e.value == given.kern() => format!(
            "the font holds {} set by hand, and the measure agrees",
            said(e.value)
        ),
        Some(e) if e.by_hand => {
            format!("the font holds {} set by hand where {says}", said(e.value))
        }
        Some(e) if e.value == given.kern() => format!(
            "the font agrees: text shows {} through `{}`·`{}`",
            said(e.value),
            e.left,
            e.right
        ),
        None if given == Given::LeftOut => format!("the font agrees: {says}"),
        None if given.kern() == 0.0 => "the font agrees: the pair has no kern".to_owned(),
        _ => format!("text shows {} where {says}", said(effective)),
    }
}

/// What to run where the font and its run differ. A hand pair goes back to
/// the measured value when it is cleared (and, in a font whose kerning is
/// not kept up to date, when the font is kerned again). Anything else goes
/// back when the font is kerned again with the same settings as before.
fn next_step(font: &Font, entry: Option<&KernEntry>, agrees: bool) -> Option<String> {
    if agrees {
        return None;
    }
    let run = font.auto_kerning.as_ref();
    let mut again = "kern auto".to_owned();
    if let Some(tightness) = run.and_then(|run| run.tightness) {
        again.push_str(&format!(" --tightness {tightness}"));
    }
    if run.is_some_and(|run| run.words) {
        again.push_str(" --words");
    }
    Some(match entry {
        Some(e) if e.by_hand && run.is_some() => format!(
            "Run `kern delete {} {}` to hand the pair back to the measure.",
            e.left, e.right
        ),
        Some(e) if e.by_hand => format!(
            "Run `kern delete {} {}`, then `{again}`, to go back to the measure.",
            e.left, e.right
        ),
        _ if run.is_some() => format!("Run `{again}` to kern the font again."),
        _ => "Run `kern auto` to kern the font.".to_owned(),
    })
}

// Why not the CLI or the UI: `kern explain` explains one pair per run, so only a test in the
// crate can check every pair after a kerning run, and find the pairs that a run from words
// leaves out.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::auto_kerning::auto_kern_run;
    use crate::model::{AutoKerning, Metrics};
    use crate::ops::apply;
    use crate::spacing::representative;
    use crate::template;

    /// The Latin template, kerned by a whole-font run with the settings in
    /// `run`.
    fn kerned(run: &AutoKerning) -> Font {
        let t = template::builtin("latin-basic").unwrap();
        let mut font =
            Font::from_template("Test", "Regular", Metrics::default(), Some(&t)).unwrap();
        let (model, _, _) = effective_model(&font).unwrap();
        let ran = auto_kern_run(&model, &font, run).unwrap();
        for op in &ran.kerning.ops {
            apply(&mut font, op).unwrap();
        }
        font
    }

    /// The template kerned by a plain run, kerned once and shared by every
    /// test.
    fn plain() -> &'static Font {
        static FONT: std::sync::OnceLock<Font> = std::sync::OnceLock::new();
        FONT.get_or_init(|| kerned(&AutoKerning::default()))
    }

    #[test]
    fn after_a_run_every_pair_explained_is_what_text_shows() {
        let font = plain();
        let names: Vec<&str> = font
            .ordered_glyphs()
            .filter(|g| !g.outline.is_empty())
            .map(|g| g.name.as_str())
            .collect();
        let (mut pairs, mut kerned_pairs, mut through_classes) = (0, 0, 0);
        for (i, l) in names.iter().enumerate() {
            for (j, r) in names.iter().enumerate() {
                // One pair in nineteen, spread over every row and column.
                if (i * 31 + j * 17) % 19 != 0 {
                    continue;
                }
                let e = explain_pair(font, l, r).unwrap();
                assert!(e.agrees, "{l} {r}: {} / {}", e.because, e.in_font);
                assert_eq!(e.next, None, "{l} {r}");
                assert_eq!(e.effective, crate::layout::kern_value(font, l, r));
                assert_eq!(e.measure.kern.unwrap_or(0.0), e.effective, "{l} {r}");
                pairs += 1;
                kerned_pairs += usize::from(e.measure.kern.is_some());
                through_classes += usize::from(e.measured != [l.to_string(), r.to_string()]);
            }
        }
        assert!(pairs > 500 && kerned_pairs > 20 && through_classes > 100);
    }

    #[test]
    fn a_pair_no_word_holds_is_said_to_be_left_out_by_a_run_from_words() {
        let plain = plain();
        let words = kerned(&AutoKerning::new(None, true, &[]));
        let held = |font: &Font, l: &str, r: &str| {
            font.kerning.get(l).is_some_and(|row| row.contains_key(r))
        };
        // A pair of sides that the plain run kerned and the words run left
        // out. Which pair that is depends on the drawing. So the test goes
        // through the candidates until it finds one that the words run really
        // leaves out. The first candidate whose representatives still kern
        // proves nothing either way.
        let found = plain
            .kerning
            .iter()
            .flat_map(|(l, row)| row.keys().map(move |r| (l.as_str(), r.as_str())))
            .filter(|(l, r)| !held(&words, l, r))
            .filter_map(|(l, r)| {
                let gl = representative(&words, l)?;
                let gr = representative(&words, r)?;
                let out = explain_pair(&words, &gl, &gr).ok()?;
                out.left_out_by_words
                    .then_some((l.to_owned(), r.to_owned(), gl, gr, out))
            })
            .next();
        let Some((l, r, gl, gr, out)) = found else {
            panic!("no pair the plain run kerns and the words run leaves out");
        };
        assert!(out.measure.kern.is_some(), "{gl} {gr}: {out:?}");
        assert_eq!(out.effective, 0.0);
        assert!(out.agrees);
        assert_eq!(
            out.in_font,
            "the font agrees: no word holds the pair, so the font's kerning leaves it out"
        );
        assert_eq!(out.next, None);
        // A pair that occurs in words stays in the words run, and matches.
        let to = explain_pair(&words, "T", "o").unwrap();
        assert!(
            !to.left_out_by_words && to.agrees && to.effective < 0.0,
            "{to:?}"
        );
        // If the left-out pair were in the table anyway, the reply would say
        // how to kern the font again with the same settings.
        let mut stale = words.clone();
        stale.kerning.entry(l).or_default().insert(r, -15.0);
        let off = explain_pair(&stale, &gl, &gr).unwrap();
        assert!(!off.agrees);
        // Which of the two phrases the reply uses depends on whether the pair
        // still measures as left out once the table holds it. So the test
        // checks what the phrase is for: the reply says that the font shows a
        // value that the measure does not give.
        assert!(
            off.in_font.starts_with("text shows -15 where"),
            "{}",
            off.in_font
        );
        assert_eq!(
            off.next.as_deref(),
            Some("Run `kern auto --words` to kern the font again.")
        );
    }

    #[test]
    fn a_number_is_said_whole_where_it_is_whole_and_never_as_minus_zero() {
        assert_eq!(said(-75.0), "-75");
        assert_eq!(said(73.86), "73.9");
        assert_eq!(said(-0.04), "0");
        assert_eq!(said(0.5), "0.5");
        assert_eq!(said_share(Some(0.45)), "0.45");
        assert_eq!(said_share(Some(0.5)), "0.5");
    }
}
