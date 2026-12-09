//! How a part draws in the glyphs that place it. A part drawn from its
//! skeleton takes the pen of each glyph that places it, at that glyph's pen
//! scale and at the size that the glyph gives it. Two strokes that the
//! part's own pen joins may stand apart under a lighter pen, and the white
//! between them then reads as a crack. Two strokes with clean white between
//! them may close up under a heavier pen or in a smaller slot.
//!
//! So the review of a part also draws it as two of its users draw it: the
//! one that gives it the lightest pen and the one that gives it the
//! heaviest. To choose them, a pen is measured on the part's own drawing,
//! so a part drawn at nine tenths of its size counts as drawn with a pen a
//! ninth heavier. The two are chosen among the users that are frequent
//! characters (see [`FREQUENT`]), so that the finding names a character
//! that readers meet. The checks then run where the user draws the part, in
//! the user's units and against the user's pen, as a reader sees it there.
//! They give each position on the part's own drawing, where its fix moves
//! its strokes. The review reports what shows there and not on the part
//! alone, with the glyph and the pen. Each such finding takes the code of
//! what it found, with `_where_used` after it (`self_crowding_where_used`).
//!
//! The users' own reviews report the same faults on their own outlines. A
//! part's finding counts the users whose own review shows that kind of
//! fault on the part's ink, and names the most read of them. In a review of
//! the whole font those reviews are already made, and the count reads them;
//! a review of a few parts checks the outlines of their users.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use kurbo::{Affine, PathEl, Point};
use rayon::prelude::*;

use crate::Result;

use crate::model::{Font, Glyph, Stroke, SvgPath};
use crate::outline_checks::Located;
use crate::parts::{PartDrawn, is_mark, part_drawn};
use crate::review::Finding;

/// A user's pen differs from the part's own when it is lighter or heavier by
/// more than this fraction. Closer pens draw the same outline, near enough.
const SAME_PEN: f64 = 0.02;

/// A user counts as frequent when its character is among this many of the
/// most frequent (see `han_frequency::places`): the widest band of the
/// frequency order that `font coverage` reports.
const FREQUENT: usize = crate::han_frequency::BANDS[2];

/// The outline of a part is read as straight lines this close to its curves,
/// in units, to tell which part a fault lies on.
const FLATTEN: f64 = 1.0;

/// The kinds of fault that a check reads off a glyph's own strokes. A glyph
/// built from parts has none, so its own review never reports them, and a
/// part's finding of such a kind counts no users.
const READ_ON_OWN_STROKES: &[&str] = &["stroke_pokes_through"];

/// A fault that a glyph's own review found on its outline, and the points
/// that it was read at, in the glyph's units.
#[derive(Debug, Clone)]
pub(crate) struct Spot {
    pub(crate) code: String,
    pub(crate) at: Vec<Point>,
}

impl From<&Located> for Spot {
    fn from(l: &Located) -> Spot {
        Spot {
            code: l.finding.code.clone(),
            at: l.at.clone(),
        }
    }
}

/// The findings that show where each part is used, for the parts of one
/// review. A whole-font review reads them for every part at once.
#[derive(Debug, Default)]
pub(crate) struct WhereUsed {
    by_part: HashMap<String, Vec<Finding>>,
}

impl WhereUsed {
    /// For the glyphs named, each that is a part. The outlines of their
    /// users are checked here.
    pub(crate) fn of_glyphs(font: &Font, names: &[&str]) -> Result<WhereUsed> {
        Self::of_parts(font, Some(names), None)
    }

    fn of_parts(
        font: &Font,
        only: Option<&[&str]>,
        reviewed: Option<&HashMap<String, Vec<Spot>>>,
    ) -> Result<WhereUsed> {
        let scale_of = |user: &Glyph| crate::part_ink::drawn_pen_scale(font, user);
        Self::of_users(font, users_of_parts(font, only), reviewed, &scale_of)
    }

    /// For the parts that `users` names, each with the glyphs that place it
    /// (see [`users_of_parts`]). What shows for one part does not depend on
    /// which other parts are worked out with it, so a review that kept the
    /// findings of most parts works out the rest alone. `scale_of` gives the
    /// pen scale that a user draws its parts at
    /// ([`crate::part_ink::drawn_pen_scale`]), which a review keeps.
    pub(crate) fn of_users<'f>(
        font: &'f Font,
        users: BTreeMap<&'f str, Vec<(&'f Glyph, usize)>>,
        reviewed: Option<&HashMap<String, Vec<Spot>>>,
        scale_of: &(dyn Fn(&Glyph) -> Result<f64> + Sync),
    ) -> Result<WhereUsed> {
        let places = crate::han_frequency::places(font);
        let seen = crate::timing::timed("review: each part drawn where it is used", || {
            users
                .into_par_iter()
                .filter_map(|(part, users)| {
                    let part = font.glyphs.get(part)?;
                    Some(drawn_in_users(font, part, users, &places, scale_of))
                })
                .collect::<Result<Vec<_>>>()
        })?;
        let seen: Vec<PartSeen<'_>> = seen.into_iter().filter(|s| !s.seen.is_empty()).collect();
        let showing = crate::timing::timed("review: users that show a part's fault", || {
            Showing::of(font, &seen, reviewed)
        })?;
        let by_part = seen
            .iter()
            .map(|s| {
                let findings = s
                    .seen
                    .iter()
                    .map(|one| {
                        let shown = showing.users(&s.part.name, &one.finding.code);
                        where_used(one, s, shown, &places)
                    })
                    .collect();
                (s.part.name.clone(), findings)
            })
            .collect();
        Ok(WhereUsed { by_part })
    }

    /// What showed where `name` is used; nothing for a glyph that is no
    /// part, or one that draws the same in every user.
    pub(crate) fn of_part(&self, name: &str) -> &[Finding] {
        self.by_part.get(name).map_or(&[], Vec::as_slice)
    }
}

/// The glyphs that place each part (of the parts named in `only`, or of
/// every part), with the place of the part among each glyph's components.
/// A glyph that places itself, and a mark, are no such part. The lists are
/// sorted, so that two users with the same pen are chosen the same way on
/// every run.
pub(crate) fn users_of_parts<'f>(
    font: &'f Font,
    only: Option<&[&str]>,
) -> BTreeMap<&'f str, Vec<(&'f Glyph, usize)>> {
    let mut users: BTreeMap<&str, Vec<(&Glyph, usize)>> = BTreeMap::new();
    for glyph in font.glyphs.values() {
        for (i, c) in glyph.components.iter().enumerate() {
            let wanted = only.is_none_or(|names| names.contains(&c.base.as_str()));
            if wanted && c.base != glyph.name && !is_mark(font, &c.base) {
                users.entry(c.base.as_str()).or_default().push((glyph, i));
            }
        }
    }
    for list in users.values_mut() {
        list.sort_by(|a, b| a.0.name.cmp(&b.0.name).then(a.1.cmp(&b.1)));
    }
    users
}

/// One glyph that draws a part from its skeleton, and the pen that it
/// draws the part with.
#[derive(Clone, Copy)]
struct Use<'a> {
    user: &'a Glyph,
    component: usize,
    /// The user's pen scale, as it draws.
    scale: f64,
    /// How much the user scales the part across and up.
    size: [f64; 2],
    /// The user's pen width, in the user's units.
    width: f64,
    /// The same pen measured on the part's own drawing: the user's width
    /// divided by how much the user scales the part (the mean of the two
    /// sides). The lightest and the heaviest user are chosen by it.
    pen: f64,
}

/// A part, the glyphs that place it, and what showed where two of them
/// draw it.
struct PartSeen<'a> {
    part: &'a Glyph,
    users: Vec<(&'a Glyph, usize)>,
    /// How many glyphs place the part.
    glyphs: usize,
    /// How many of the glyphs that place it are frequent, when the lightest
    /// and the heaviest were chosen among those and some are not.
    frequent: Option<usize>,
    /// The part's own pen.
    own: f64,
    seen: Vec<Seen<'a>>,
}

/// One fault that showed where a user draws the part.
struct Seen<'a> {
    /// The check's finding, positions on the part's own drawing.
    finding: Finding,
    /// The check read it at points of the outline, and the users' own
    /// reviews report it, so their findings can be matched to it.
    located: bool,
    used: Use<'a>,
    which: &'static str,
}

/// The place of `glyph`'s character in the font's order, if it has one.
fn place_of(glyph: &Glyph, places: &HashMap<char, usize>) -> Option<usize> {
    glyph.unicodes.first().and_then(|c| places.get(c)).copied()
}

/// What shows when `part` is drawn as the users with the lightest and the
/// heaviest pen draw it, and not when it is drawn alone. The two are chosen
/// among the frequent users, or among all where none is frequent.
fn drawn_in_users<'a>(
    font: &Font,
    part: &'a Glyph,
    users: Vec<(&'a Glyph, usize)>,
    places: &HashMap<char, usize>,
    scale_of: &(dyn Fn(&Glyph) -> Result<f64> + Sync),
) -> Result<PartSeen<'a>> {
    let mut glyphs: Vec<&str> = users.iter().map(|(g, _)| g.name.as_str()).collect();
    glyphs.dedup();
    let own = font.pen_of(part).width;
    let mut out = PartSeen {
        part,
        glyphs: glyphs.len(),
        users,
        frequent: None,
        own,
        seen: Vec::new(),
    };
    if part.outline.is_empty() || part.status == crate::model::GlyphStatus::Placeholder {
        return Ok(out);
    }
    let mut uses = Vec::new();
    for (user, i) in &out.users {
        let component = &user.components[*i];
        if part_drawn(font, user, component).0 != PartDrawn::Skeleton {
            continue;
        }
        let [a, b, c, d, _, _] = component.transform;
        let area = (a * d - b * c).abs();
        if area < 1e-9 {
            continue;
        }
        let scale = scale_of(user)?;
        let width = match &user.pen {
            Some(pen) => pen.width,
            None => (font.style_of(user).pen.width * scale * 100.0).round() / 100.0,
        };
        uses.push(Use {
            user,
            component: *i,
            scale,
            size: [a.hypot(b), c.hypot(d)],
            width,
            pen: width / area.sqrt(),
        });
    }
    let is_frequent = |g: &Glyph| place_of(g, places).is_some_and(|p| p <= FREQUENT);
    let pool: Vec<Use<'a>> = if uses.iter().any(|u| is_frequent(u.user)) {
        let mut frequent: Vec<&str> = out
            .users
            .iter()
            .filter(|(g, _)| is_frequent(g))
            .map(|(g, _)| g.name.as_str())
            .collect();
        frequent.dedup();
        if frequent.len() < out.glyphs {
            out.frequent = Some(frequent.len());
        }
        uses.into_iter().filter(|u| is_frequent(u.user)).collect()
    } else {
        uses
    };
    let lightest = pool
        .iter()
        .enumerate()
        .filter(|(_, u)| u.pen < own * (1.0 - SAME_PEN))
        .min_by(|a, b| a.1.pen.total_cmp(&b.1.pen))
        .map(|(i, _)| i);
    let heaviest = pool
        .iter()
        .enumerate()
        .filter(|(_, u)| u.pen > own * (1.0 + SAME_PEN))
        .max_by(|a, b| a.1.pen.total_cmp(&b.1.pen))
        .map(|(i, _)| i);
    if lightest.is_none() && heaviest.is_none() {
        return Ok(out);
    }
    let han = font.full_width(part);
    let alone = crate::outline_checks::findings(font, part, own, &[], han)?;
    let count = |list: &[Finding], code: &str| list.iter().filter(|f| f.code == code).count();
    for (which, chosen) in [("lightest", lightest), ("heaviest", heaviest)] {
        let Some(used) = chosen.map(|i| pool[i]) else {
            continue;
        };
        // The part as the user draws it, in the user's units, so that the
        // white is measured as a reader sees it there, against the user's
        // pen. The positions are reported on the part's own drawing.
        let place = used.user.components[used.component].affine();
        let drawn = Glyph {
            strokes: placed_strokes(part, place)?,
            outline: crate::part_ink::part_contours(font, used.user, used.component)?,
            ..part.clone()
        };
        let there = crate::outline_checks::reporting_through(place.inverse(), || {
            crate::outline_checks::located(font, &drawn, used.width, &[], han)
        })?;
        let there_findings: Vec<Finding> = there.iter().map(|l| l.finding.clone()).collect();
        for l in &there {
            if count(&there_findings, &l.finding.code) <= count(&alone, &l.finding.code) {
                continue;
            }
            out.seen.push(Seen {
                finding: l.finding.clone(),
                located: !l.at.is_empty()
                    && !READ_ON_OWN_STROKES.contains(&l.finding.code.as_str()),
                used,
                which,
            });
        }
    }
    Ok(out)
}

/// The part's strokes placed as a user places them.
fn placed_strokes(part: &Glyph, place: Affine) -> Result<Vec<Stroke>> {
    part.strokes
        .iter()
        .map(|s| {
            Ok(Stroke {
                skeleton: SvgPath::from_bezpath(&(place * s.skeleton.to_bezpath()?)),
                ..s.clone()
            })
        })
        .collect()
}

/// For each part and kind of fault, the users whose own review shows that
/// fault on the part's ink.
struct Showing<'a> {
    by: HashMap<(String, String), Vec<&'a Glyph>>,
}

impl<'a> Showing<'a> {
    /// Built once for every part of the review that showed something where
    /// it is used. A fault lies on the part when every point that the user's
    /// check read it at lies nearest the part's ink, of all the user's
    /// parts. `reviewed` holds the users' own faults where the review has
    /// found them already; otherwise their outlines are checked here.
    fn of(
        font: &Font,
        seen: &[PartSeen<'a>],
        reviewed: Option<&HashMap<String, Vec<Spot>>>,
    ) -> Result<Showing<'a>> {
        // Each user that places a part with a fault, and the kinds of fault
        // to look for on it.
        let mut wanted: BTreeMap<&str, (&'a Glyph, BTreeSet<&str>)> = BTreeMap::new();
        for s in seen {
            for (user, _) in &s.users {
                let codes = &mut wanted
                    .entry(user.name.as_str())
                    .or_insert((user, BTreeSet::new()))
                    .1;
                codes.extend(
                    s.seen
                        .iter()
                        .filter(|one| one.located)
                        .map(|one| one.finding.code.as_str()),
                );
            }
        }
        wanted.retain(|_, (_, codes)| !codes.is_empty());
        let checked: HashMap<&str, Vec<Spot>> = match reviewed {
            Some(_) => HashMap::new(),
            None => wanted
                .par_iter()
                .map(|(name, (user, _))| Ok((*name, own_spots(font, user)?)))
                .collect::<Result<_>>()?,
        };
        let spots_of = |name: &str| -> &[Spot] {
            match reviewed {
                Some(r) => r.get(name).map_or(&[], Vec::as_slice),
                None => checked.get(name).map_or(&[], Vec::as_slice),
            }
        };
        // The outline of every part that those users place, read once.
        let bases: BTreeSet<&str> = wanted
            .values()
            .filter(|(user, codes)| {
                spots_of(&user.name)
                    .iter()
                    .any(|s| codes.contains(s.code.as_str()))
            })
            .flat_map(|(user, _)| user.components.iter().map(|c| c.base.as_str()))
            .collect();
        let outlines: HashMap<&str, Vec<Vec<Point>>> = bases
            .par_iter()
            .filter_map(|name| {
                let glyph = font.glyphs.get(*name)?;
                Some(polygons(glyph).map(|p| (*name, p)))
            })
            .collect::<Result<_>>()?;
        // Which part each of the users' faults lies on.
        let on: Vec<(&'a Glyph, Vec<(String, String)>)> = wanted
            .par_iter()
            .map(|(_, (user, codes))| {
                let found: Vec<(String, String)> = spots_of(&user.name)
                    .iter()
                    .filter(|s| codes.contains(s.code.as_str()))
                    .filter_map(|s| {
                        let base = lies_on(font, user, s, &outlines)?;
                        Some((base.to_owned(), s.code.clone()))
                    })
                    .collect();
                (*user, found)
            })
            .collect();
        let mut by: HashMap<(String, String), Vec<&'a Glyph>> = HashMap::new();
        for (user, found) in on {
            for key in found {
                let list = by.entry(key).or_default();
                if !list.iter().any(|g| g.name == user.name) {
                    list.push(user);
                }
            }
        }
        for list in by.values_mut() {
            list.sort_by(|a, b| a.name.cmp(&b.name));
        }
        Ok(Showing { by })
    }

    /// The users whose own review shows `code` on `part`, by name.
    fn users(&self, part: &str, code: &str) -> &[&'a Glyph] {
        self.by
            .get(&(part.to_owned(), code.to_owned()))
            .map_or(&[], Vec::as_slice)
    }
}

/// What the outline checks find on `glyph` itself, as its review would.
fn own_spots(font: &Font, glyph: &Glyph) -> Result<Vec<Spot>> {
    let han = font.full_width(glyph);
    let pen = font.pen_of(glyph).width;
    Ok(crate::outline_checks::located(font, glyph, pen, &[], han)?
        .iter()
        .map(Spot::from)
        .collect())
}

/// The stored outline of `glyph` as polygons, in its own units.
fn polygons(glyph: &Glyph) -> Result<Vec<Vec<Point>>> {
    let path = crate::outline_checks::outline_of(glyph)?;
    let mut out: Vec<Vec<Point>> = Vec::new();
    kurbo::flatten(path.elements().iter().copied(), FLATTEN, |el| match el {
        PathEl::MoveTo(p) => out.push(vec![p]),
        PathEl::LineTo(p) => {
            if let Some(poly) = out.last_mut() {
                poly.push(p);
            }
        }
        _ => {}
    });
    out.retain(|p| p.len() >= 2);
    Ok(out)
}

/// The part of `user` whose ink `spot` lies on: every point of the spot
/// lies nearest that part's outline, of all the user's parts, and within a
/// pen of it. `None` for a spot on the user's own strokes, or one that
/// lies between two parts.
fn lies_on<'f>(
    font: &Font,
    user: &'f Glyph,
    spot: &Spot,
    outlines: &HashMap<&str, Vec<Vec<Point>>>,
) -> Option<&'f str> {
    if spot.at.is_empty() {
        return None;
    }
    let reach = font.pen_of(user).width;
    let mut owner: Option<usize> = None;
    for p in &spot.at {
        let mut nearest: Option<(usize, f64)> = None;
        for (i, component) in user.components.iter().enumerate() {
            let Some(polys) = outlines.get(component.base.as_str()) else {
                continue;
            };
            // The point taken into the part's units, and the distance
            // measured back in the user's.
            let place = component.affine();
            let into = place.inverse() * *p;
            let d = polys
                .iter()
                .filter_map(|poly| nearest_on(poly, into))
                .map(|q| (place * q - *p).hypot())
                .fold(f64::INFINITY, f64::min);
            if nearest.is_none_or(|(_, best)| d < best) {
                nearest = Some((i, d));
            }
        }
        let (i, d) = nearest?;
        if d > reach || owner.is_some_and(|o| o != i) {
            return None;
        }
        owner = Some(i);
    }
    owner.map(|i| user.components[i].base.as_str())
}

/// The point of the closed polygon nearest `p`.
fn nearest_on(polygon: &[Point], p: Point) -> Option<Point> {
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            let ab = b - a;
            let len2 = ab.hypot2();
            let t = if len2 > 1e-12 {
                ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            a + ab * t
        })
        .min_by(|x, y| (*x - p).hypot2().total_cmp(&(*y - p).hypot2()))
}

fn tidy(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A glyph as a finding names it: its name, and its character when it has
/// one.
fn named(glyph: &Glyph) -> String {
    match glyph.unicodes.first() {
        Some(c) => format!("`{}` ({c})", glyph.name),
        None => format!("`{}`", glyph.name),
    }
}

/// A finding from the part drawn as `seen.used` draws it, saying so, and
/// how many of the part's users show the fault in their own review.
fn where_used(
    seen: &Seen<'_>,
    part: &PartSeen<'_>,
    shown: &[&Glyph],
    places: &HashMap<char, usize>,
) -> Finding {
    let f = &seen.finding;
    let used = &seen.used;
    let user = &used.user.name;
    let [sx, sy] = used.size.map(tidy);
    let size = if sx == 1.0 && sy == 1.0 {
        "its full size".to_owned()
    } else {
        format!("{sx} × {sy} of its size")
    };
    let glyphs = part.glyphs;
    let which = seen.which;
    let among = match part.frequent {
        _ if glyphs == 1 => "No other glyph places it".to_owned(),
        Some(1) => format!(
            "Of the {glyphs} glyphs that place it, only this one is among the {FREQUENT} most frequent characters"
        ),
        Some(k) => format!(
            "Of the {glyphs} glyphs that place it, {k} are among the {FREQUENT} most frequent characters. That is the {which} pen among those {k}"
        ),
        None => format!("That is the {which} pen among the {glyphs} glyphs that place it"),
    };
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let mut message = format!(
        "{}. This shows where {} draws it, at pen scale {} and {size}, with a pen of {} units. On the part's own drawing that pen is {} units, against its own {}. {among}",
        f.message,
        named(used.user),
        tidy(used.scale),
        tenth(used.width),
        tenth(used.pen),
        tenth(part.own),
    );
    if seen.located {
        message.push_str(". ");
        message.push_str(&showing_said(shown, glyphs, places));
    }
    // A fix that is a whole command was worked out on the strokes as the
    // user places them, so it would move the part's strokes wrongly.
    let fix = if f.fix.contains("--strokes '") {
        format!(
            "glyph set-skeleton {} with the stroke that pokes through drawn shorter; then `glyph review {user}` shows it where it is used",
            part.part.name
        )
    } else {
        format!(
            "{}; then `glyph review {user}` shows it where it is used",
            f.fix
        )
    };
    Finding {
        code: format!("{}_where_used", f.code),
        severity: f.severity,
        message,
        fix,
    }
}

/// How many of the `glyphs` that place a part show the fault on it in
/// their own review, naming the most read of them.
fn showing_said(shown: &[&Glyph], glyphs: usize, places: &HashMap<char, usize>) -> String {
    let most_read = shown
        .iter()
        .min_by_key(|g| (place_of(g, places).unwrap_or(usize::MAX), g.name.as_str()));
    match (shown.len(), most_read) {
        (_, None) if glyphs == 1 => {
            "That glyph does not show this fault on the part in its own review".to_owned()
        }
        (_, None) => format!(
            "None of the {glyphs} glyphs that place it shows this fault on the part in its own review"
        ),
        (1, Some(g)) if glyphs == 1 => format!(
            "{} shows this fault on the part in its own review too",
            named(g)
        ),
        (1, Some(g)) => format!(
            "1 of the {glyphs} glyphs that place it shows this fault on the part in its own review: {}",
            named(g)
        ),
        (n, Some(g)) if shown.iter().any(|g| place_of(g, places).is_some()) => format!(
            "{n} of the {glyphs} glyphs that place it show this fault on the part in their own review. The most read of them is {}",
            named(g)
        ),
        (n, Some(g)) => format!(
            "{n} of the {glyphs} glyphs that place it show this fault on the part in their own review, {} among them",
            named(g)
        ),
    }
}
