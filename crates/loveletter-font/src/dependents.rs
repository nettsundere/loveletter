//! Which glyphs are built on which. A glyph refers to others by name: the
//! parts that it places, the letters that a ligature replaces, the glyph
//! that an alternate stands in for, the base that a position form or a
//! joining form is a form of, the consonants of a conjunct, and the
//! characters that a composed character's structure names. This module is
//! the one place that knows every kind of reference. Three parts of
//! loveletter read it:
//!
//! - Deleting a glyph ([`delete_op`]). Deleting a glyph that others are
//!   built on is refused with the list of those glyphs, unless the person
//!   says to delete them too or to keep each one drawn as it stands. So a
//!   delete never leaves the font broken.
//! - `check` ([`dangling_problems`]). When a font already refers to a glyph
//!   that it does not have (saved before such deletes were refused), `check`
//!   reports it, with the fix.
//! - Following a change ([`Following`]). The glyphs drawn from a changed
//!   one are looked up in an index, which is kept up to date as each op of
//!   a batch applies. Reading every glyph after every op instead made large
//!   batches quadratic. The index also holds the characters that each
//!   composed character's structure names: a character can be drawn from a
//!   part without placing it (啊 places the parts of 阿, not 阿).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Font, Glyph, GlyphStatus, joining_base};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// How one glyph refers to another.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceKind {
    /// It places the other glyph as a part (a component: a radical, a
    /// mark, a whole letter).
    Part,
    /// It is a ligature of the other glyph and its neighbours.
    Ligature,
    /// It is a piece of a coding ligature's run of the other glyph.
    RunPiece,
    /// It stands in for the other glyph under a feature (a stylistic, a
    /// regional or a vertical form).
    Alternate,
    /// It is the form of the other glyph that one slot of a composed
    /// character takes (氵 of 水).
    PositionForm,
    /// It is a conjunct of the other glyph and other consonants.
    Conjunct,
    /// Its name makes it a form of the other glyph (`beh.init`, `ka.half`).
    Form,
    /// It was composed from a structure that names the other glyph's
    /// character, and is composed again from it when a part changes.
    Structure,
}

impl ReferenceKind {
    /// How a dependent stands to the glyph it refers to, in words, for a
    /// message: "`uni3041` places it as a part".
    pub fn words(self) -> &'static str {
        match self {
            ReferenceKind::Part => "places it as a part",
            ReferenceKind::Ligature => "is a ligature of it",
            ReferenceKind::RunPiece => "is a piece of a run of it",
            ReferenceKind::Alternate => "is an alternate of it",
            ReferenceKind::PositionForm => "is a position form of it",
            ReferenceKind::Conjunct => "is a conjunct of it",
            ReferenceKind::Form => "is a form of it",
            ReferenceKind::Structure => "is composed from it",
        }
    }
}

/// One glyph built on another: `glyph` refers to `on` as `kind` says.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct Dependent {
    /// The glyph that refers.
    pub glyph: String,
    pub kind: ReferenceKind,
    /// The glyph it refers to.
    pub on: String,
}

/// The glyphs that `glyph` refers to by name, each with the kind of
/// reference, in the order that its fields hold them. A name that it refers
/// to twice in the same way is given once.
/// A structure names characters, not glyphs: see [`structure_chars`].
pub fn named_references(glyph: &Glyph) -> Vec<(ReferenceKind, &str)> {
    let mut out: Vec<(ReferenceKind, &str)> = Vec::new();
    fn push<'a>(out: &mut Vec<(ReferenceKind, &'a str)>, kind: ReferenceKind, name: &'a str) {
        if !out.iter().any(|(k, n)| *k == kind && *n == name) {
            out.push((kind, name));
        }
    }
    for c in &glyph.components {
        push(&mut out, ReferenceKind::Part, &c.base);
    }
    for letter in &glyph.ligature_of {
        push(&mut out, ReferenceKind::Ligature, letter);
    }
    if let Some(piece) = &glyph.run_piece {
        push(&mut out, ReferenceKind::RunPiece, &piece.of);
        push(&mut out, ReferenceKind::RunPiece, &piece.run);
    }
    if let Some(alternate) = &glyph.alternate {
        push(&mut out, ReferenceKind::Alternate, &alternate.of);
    }
    if let Some(form) = &glyph.position_form {
        push(&mut out, ReferenceKind::PositionForm, &form.of);
    }
    if let Some(reordering) = &glyph.reordering {
        for letter in &reordering.conjunct_of {
            push(&mut out, ReferenceKind::Conjunct, letter);
        }
    }
    let named_form = glyph.shaping.is_some()
        || glyph
            .reordering
            .as_ref()
            .is_some_and(|r| r.half_form.is_some() || r.reph);
    if named_form && let Some(base) = joining_base(&glyph.name) {
        push(&mut out, ReferenceKind::Form, base);
    }
    out
}

/// The characters a composed glyph's structure is built from: the parts of
/// an ideographic description (`⿰氵每`), or the jamo of a Hangul syllable.
/// Empty for a glyph composed from nothing, or for a structure that cannot
/// be parsed.
pub fn structure_chars(glyph: &Glyph) -> Vec<char> {
    let Some(structure) = glyph.structure.as_deref() else {
        return Vec::new();
    };
    if let Some(jamo) = crate::hangul::parse_structure(structure) {
        return [Some(jamo.initial), Some(jamo.vowel), jamo.last]
            .into_iter()
            .flatten()
            .collect();
    }
    crate::han_structure::Structure::parse(structure)
        .map(|s| s.parts())
        .unwrap_or_default()
}

/// The glyph that each character stands for, as composition finds it: the
/// first glyph in display order that carries it, else the glyph named for
/// it. Built once for a whole font rather than once per character.
struct CharGlyphs<'a> {
    by_char: HashMap<char, &'a str>,
    font: &'a Font,
}

impl<'a> CharGlyphs<'a> {
    fn of(font: &'a Font) -> Self {
        let mut by_char = HashMap::new();
        for g in font.ordered_glyphs() {
            for c in &g.unicodes {
                by_char.entry(*c).or_insert(g.name.as_str());
            }
        }
        CharGlyphs { by_char, font }
    }

    /// The glyph name that a character resolves to, or the name that a glyph
    /// for it would have when the font has none.
    fn name(&self, c: char) -> (String, bool) {
        if let Some(name) = self.by_char.get(&c) {
            return ((*name).to_owned(), true);
        }
        let named = crate::model::glyph_name_for(c);
        let found = self.font.glyphs.contains_key(&named);
        (named, found)
    }
}

/// Every reference in the font, each as one [`Dependent`], in glyph order:
/// by name, and through a structure's characters.
/// Every reference between two glyphs of the font, read once. A reply that
/// lists the users of many glyphs groups these instead of asking
/// [`dependents_of`] for each glyph.
pub fn all_references(font: &Font) -> Vec<Dependent> {
    let chars = CharGlyphs::of(font);
    let mut out = Vec::new();
    for g in font.ordered_glyphs() {
        for (kind, on) in named_references(g) {
            out.push(Dependent {
                glyph: g.name.clone(),
                kind,
                on: on.to_owned(),
            });
        }
        let mut seen = BTreeSet::new();
        for c in structure_chars(g) {
            let (on, _) = chars.name(c);
            if on != g.name && seen.insert(on.clone()) {
                out.push(Dependent {
                    glyph: g.name.clone(),
                    kind: ReferenceKind::Structure,
                    on,
                });
            }
        }
    }
    out
}

/// The glyphs built directly on `name`, each with how, in glyph order.
/// A glyph's own forms that the font draws from it (its joined forms, its
/// natural variants) are not among them: see [`generated_forms`].
pub fn dependents_of(font: &Font, name: &str) -> Vec<Dependent> {
    all_references(font)
        .into_iter()
        .filter(|d| d.on == name && d.glyph != name)
        .collect()
}

/// The glyphs that a delete of `name` asks about, each with how it is built
/// on `name`. These are every glyph built on it except the forms that the
/// font draws from it, which go with it. Empty when `name` can be deleted
/// alone. The apps list these in their Delete Glyph question, as `glyph
/// delete` lists them when it refuses.
pub fn built_on(font: &Font, name: &str) -> Vec<Dependent> {
    let forms = generated_forms(font, name);
    holding_work(dependents_of(font, name), &forms)
}

/// `direct` without the forms drawn from the letter: those are not built on
/// it in the sense that matters to a delete; they go with it.
fn holding_work(direct: Vec<Dependent>, forms: &[String]) -> Vec<Dependent> {
    direct
        .into_iter()
        .filter(|d| !forms.contains(&d.glyph))
        .collect()
}

/// The forms the font draws from `letter` by itself and keeps in step with
/// it: its joined forms (`a.init`) and its natural variants (`a.v2`,
/// `a.init.v2`). They are the letter's own, not glyphs built on it, so they
/// go with it when it is deleted and come back with it on undo.
pub fn generated_forms(font: &Font, letter: &str) -> Vec<String> {
    let prefix = format!("{letter}.");
    font.glyphs
        .range(prefix.clone()..)
        .take_while(|(n, _)| n.starts_with(&prefix))
        .filter(|(_, g)| generated_form_of(g).is_some_and(|l| l == letter))
        .map(|(n, _)| n.clone())
        .collect()
}

/// The letter that a generated form is drawn from, or `None` for a glyph
/// that is not a generated form.
fn generated_form_of(glyph: &Glyph) -> Option<&str> {
    let mut name = glyph.name.as_str();
    if let Some((base, _)) = crate::natural_variation::variant_of(name) {
        name = base;
        if !name.contains('.') {
            return Some(name);
        }
    }
    let (letter, _) = crate::cursive::JoinForm::of_name(name)?;
    // A joined form carries the anchors it joins by; a name alone is not
    // enough (a glyph may be called `a.init` and be a person's own).
    glyph
        .anchors
        .iter()
        .any(|a| a.name == crate::cursive::ENTRY || a.name == crate::cursive::EXIT)
        .then_some(letter)
}

/// Every reference to a glyph that the font does not have, in glyph order.
pub fn dangling(font: &Font) -> Vec<Dependent> {
    let chars = CharGlyphs::of(font);
    let mut out = Vec::new();
    for g in font.ordered_glyphs() {
        for (kind, on) in named_references(g) {
            if !font.glyphs.contains_key(on) {
                out.push(Dependent {
                    glyph: g.name.clone(),
                    kind,
                    on: on.to_owned(),
                });
            }
        }
        let mut seen = BTreeSet::new();
        for c in structure_chars(g) {
            let (on, found) = chars.name(c);
            if !found && seen.insert(on.clone()) {
                out.push(Dependent {
                    glyph: g.name.clone(),
                    kind: ReferenceKind::Structure,
                    on,
                });
            }
        }
    }
    out
}

/// The command that fixes a reference to `missing`, for `check`.
fn repair_command(missing: &str) -> String {
    format!(
        "glyph delete {missing} --detach (each glyph keeps its drawing), or glyph delete {missing} --with-dependents (deletes them)"
    )
}

/// `check`'s problems for references to glyphs that the font does not have.
/// Such a font was saved before deletes like this were refused, or was
/// edited by another tool. `check` already reports a joining or reordering
/// form whose letter is missing, in its own words.
pub fn dangling_problems(font: &Font) -> Vec<crate::lint::Problem> {
    dangling(font)
        .into_iter()
        .filter(|d| !matches!(d.kind, ReferenceKind::Form | ReferenceKind::Conjunct))
        .map(|d| crate::lint::Problem {
            message: format!(
                "{} `{}`, which the font does not have",
                missing_words(d.kind),
                d.on
            ),
            fix: repair_command(&d.on),
            glyph: d.glyph,
            code: "missing_reference".into(),
        })
        .collect()
}

/// How a glyph refers to a missing one, as the start of a sentence.
fn missing_words(kind: ReferenceKind) -> &'static str {
    match kind {
        ReferenceKind::Part => "places as a part",
        ReferenceKind::Ligature => "is a ligature of",
        ReferenceKind::RunPiece => "is a piece of a run of",
        ReferenceKind::Alternate => "is an alternate of",
        ReferenceKind::PositionForm => "is a position form of",
        ReferenceKind::Conjunct => "is a conjunct of",
        ReferenceKind::Form => "is a form of",
        ReferenceKind::Structure => "is composed from",
    }
}

/// What deleting a glyph does to the glyphs built on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OnDependents {
    /// Refuse while any glyph is built on it, and name those glyphs: nothing
    /// is lost by surprise.
    #[default]
    Refuse,
    /// Delete them too, and the glyphs built on those.
    Delete,
    /// Keep each one drawn as it stands: a part's drawing copied in (or
    /// the outline kept, baked), and the reference dropped.
    Detach,
    /// Lay out again from its structure each one that was composed, and
    /// keep the others as [`OnDependents::Detach`] keeps them: a deleted
    /// position form gives its place back to the part it was the form of.
    Recompose,
}

/// A delete worked out: the op, one undo step, and what it does.
#[derive(Debug, Clone, PartialEq)]
pub struct Deletion {
    pub op: Op,
    /// Every glyph the op deletes, the asked one last; empty when the
    /// asked one was already gone and only its references were repaired.
    pub deleted: Vec<String>,
    /// The glyphs kept, each now drawn as it stood, no longer built on a
    /// deleted one.
    pub detached: Vec<String>,
    /// The glyphs laid out again from their structures
    /// ([`OnDependents::Recompose`]).
    pub recomposed: Vec<String>,
    /// The references that were there, as found before the delete.
    pub dependents: Vec<Dependent>,
}

/// The longest list of dependents that a message names; the details hold
/// all of them.
const NAMED_IN_MESSAGE: usize = 6;

/// `glyph delete <name>`: delete a glyph, and decide what becomes of the
/// glyphs built on it, according to `on_dependents`. By default, the delete
/// is refused while any glyph is built on it, with the list and both ways
/// forward. Its kerning, its joined forms and its natural variants go with
/// it either way. A glyph that is already gone, but whose name others still
/// refer to, is repaired the same way. So `check`'s fix for an old dangling
/// reference is this command.
pub fn delete_op(font: &Font, name: &str, on_dependents: OnDependents) -> Result<Deletion> {
    let present = font.glyphs.contains_key(name);
    let refs = all_references(font);
    let direct: Vec<Dependent> = refs
        .iter()
        .filter(|d| d.on == name && d.glyph != name)
        .cloned()
        .collect();
    if !present && direct.is_empty() {
        return Err(crate::model::glyph_not_found(name));
    }
    let forms = if present {
        generated_forms(font, name)
    } else {
        Vec::new()
    };
    let blocking = holding_work(direct.clone(), &forms);
    if blocking.is_empty() {
        return Ok(plain_delete(name, forms, direct));
    }
    match on_dependents {
        OnDependents::Refuse => Err(refusal(name, present, &blocking)),
        OnDependents::Delete => {
            let order = deletion_order(font, &refs, name);
            let deleted: Vec<String> = order
                .iter()
                .filter(|n| font.glyphs.contains_key(n.as_str()))
                .cloned()
                .collect();
            let ops = deleted
                .iter()
                .map(|n| Op::DeleteGlyph { name: n.clone() })
                .collect();
            let others = deleted.iter().filter(|n| *n != name).count();
            Ok(Deletion {
                op: Op::Batch {
                    label: Some(if present {
                        format!(
                            "delete glyph {name} and {others} {} built on it",
                            glyphs_word(others)
                        )
                    } else {
                        format!(
                            "delete {others} {} built on the missing {name}",
                            glyphs_word(others)
                        )
                    }),
                    ops,
                },
                deleted,
                detached: Vec::new(),
                recomposed: Vec::new(),
                dependents: direct,
            })
        }
        OnDependents::Detach | OnDependents::Recompose => {
            let mut ops = Vec::new();
            let mut detached = Vec::new();
            let mut users: Vec<&str> = blocking.iter().map(|d| d.glyph.as_str()).collect();
            users.dedup();
            // A composed user is laid out again after the delete instead of
            // being detached: it then still follows its structure in every
            // style, so the change reaches the whole family.
            let relaid: Vec<String> = if on_dependents == OnDependents::Recompose {
                users
                    .iter()
                    .filter(|u| font.glyphs.get(**u).is_some_and(|g| g.structure.is_some()))
                    .map(|u| (*u).to_owned())
                    .collect()
            } else {
                Vec::new()
            };
            users.retain(|u| !relaid.iter().any(|r| r == u));
            for user in users {
                let kinds: BTreeSet<ReferenceKind> = blocking
                    .iter()
                    .filter(|d| d.glyph == user)
                    .map(|d| d.kind)
                    .collect();
                let glyph = detached_glyph(font, user, name, &kinds)?;
                ops.push(Op::RestoreGlyph { glyph });
                detached.push(user.to_owned());
            }
            let mut deleted: Vec<String> = Vec::new();
            for form in &forms {
                ops.push(Op::DeleteGlyph { name: form.clone() });
                deleted.push(form.clone());
            }
            if present {
                ops.push(Op::DeleteGlyph {
                    name: name.to_owned(),
                });
                deleted.push(name.to_owned());
            }
            // Laid out again once the deleted glyph is gone, so that the
            // layout finds the part in its place.
            let mut recomposed = Vec::new();
            for user in relaid {
                if let Some(structure) = font.glyphs.get(&user).and_then(|g| g.structure.clone()) {
                    ops.push(Op::SetStructure {
                        glyph: user.clone(),
                        structure: Some(structure),
                    });
                    recomposed.push(user);
                }
            }
            let n = detached.len();
            Ok(Deletion {
                op: Op::Batch {
                    label: Some(if present {
                        format!(
                            "delete glyph {name}, keeping {n} {} as drawn",
                            glyphs_word(n)
                        )
                    } else {
                        format!("detach {n} {} from the missing {name}", glyphs_word(n))
                    }),
                    ops,
                },
                deleted,
                detached,
                recomposed,
                dependents: direct,
            })
        }
    }
}

fn glyphs_word(n: usize) -> &'static str {
    if n == 1 { "glyph" } else { "glyphs" }
}

/// A batch that deletes glyphs must delete everything built on each one, as
/// `glyph delete --with-dependents` does. `batch --ops` applies raw ops, so
/// this is where its `delete_glyph` ops get the same refusal that `glyph
/// delete` gives. A batch that would leave behind a dependent of a deleted
/// glyph is refused before anything applies.
pub fn refuse_orphaning_batch(font: &Font, ops: &[Op]) -> Result<()> {
    let deleted: BTreeSet<&str> = ops
        .iter()
        .filter_map(|op| match op {
            Op::DeleteGlyph { name } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    if deleted.is_empty() {
        return Ok(());
    }
    let refs = all_references(font);
    for name in &deleted {
        let present = font.glyphs.contains_key(*name);
        let direct: Vec<Dependent> = refs
            .iter()
            .filter(|d| d.on == *name && d.glyph != *name)
            .cloned()
            .collect();
        let forms = if present {
            generated_forms(font, name)
        } else {
            Vec::new()
        };
        // A dependent that the batch also deletes is fine. A form drawn from
        // the glyph goes with it, so it is not left behind either.
        let blocking: Vec<Dependent> = holding_work(direct, &forms)
            .into_iter()
            .filter(|d| !deleted.contains(d.glyph.as_str()))
            .collect();
        if !blocking.is_empty() {
            return Err(refusal(name, present, &blocking));
        }
    }
    Ok(())
}

/// A delete of a glyph that nothing is built on: the glyph, after the forms
/// drawn from it.
fn plain_delete(name: &str, forms: Vec<String>, dependents: Vec<Dependent>) -> Deletion {
    if forms.is_empty() {
        return Deletion {
            op: Op::DeleteGlyph {
                name: name.to_owned(),
            },
            deleted: vec![name.to_owned()],
            detached: Vec::new(),
            recomposed: Vec::new(),
            dependents,
        };
    }
    let mut deleted = forms;
    deleted.push(name.to_owned());
    Deletion {
        op: Op::Batch {
            label: Some(format!("delete glyph {name}")),
            ops: deleted
                .iter()
                .map(|n| Op::DeleteGlyph { name: n.clone() })
                .collect(),
        },
        deleted,
        detached: Vec::new(),
        recomposed: Vec::new(),
        dependents,
    }
}

/// The error that refuses a delete: who is built on the glyph, and the two
/// ways forward.
fn refusal(name: &str, present: bool, blocking: &[Dependent]) -> Error {
    let mut glyphs: Vec<&str> = blocking.iter().map(|d| d.glyph.as_str()).collect();
    glyphs.dedup();
    let named: Vec<String> = blocking
        .iter()
        .take(NAMED_IN_MESSAGE)
        .map(|d| format!("`{}` {}", d.glyph, d.kind.words()))
        .collect();
    let more = blocking.len().saturating_sub(NAMED_IN_MESSAGE);
    let list = if more > 0 {
        format!("{}, and {more} more", named.join(", "))
    } else {
        named.join(", ")
    };
    let n = glyphs.len();
    let message = if present {
        format!(
            "glyph `{name}` cannot be deleted alone: {n} {} built on it ({list})",
            if n == 1 { "glyph is" } else { "glyphs are" }
        )
    } else {
        format!(
            "glyph `{name}` is gone, but {n} {} still built on it ({list})",
            if n == 1 { "glyph is" } else { "glyphs are" }
        )
    };
    Error::new(ErrorCode::Validation, message)
        .with_detail("glyph", name)
        .with_detail(
            "dependents",
            serde_json::to_value(blocking).unwrap_or_default(),
        )
        .with_hint(if n == 1 {
            format!(
                "Run `glyph delete {name} --detach` to keep it drawn as it stands (a part's \
                 drawing is copied in), or `glyph delete {name} --with-dependents` to delete it \
                 too. Either is one undo step."
            )
        } else {
            format!(
                "Run `glyph delete {name} --detach` to keep each of them drawn as it stands (a \
                 part's drawing is copied in), or `glyph delete {name} --with-dependents` to \
                 delete them too. Either is one undo step."
            )
        })
}

/// Refuse a change, as applied to `font`, that deleted a glyph that others
/// are still built on. This is `glyph delete`'s own refusal, whatever
/// surface sent the op (a raw `delete_glyph` in `batch --ops`, an app, a
/// script). The check runs on the font after the whole change. So a change
/// stands if it deletes a glyph and the glyphs built on it, in any order,
/// or deletes one and adds it back. A reference that dangled before the
/// change is for `check` to report; this change did not cause it.
pub(crate) fn refuse_left_built_on(font: &Font, op: &Op) -> Result<()> {
    fn deleted_names<'a>(op: &'a Op, out: &mut BTreeSet<&'a str>) {
        match op {
            Op::DeleteGlyph { name } => {
                out.insert(name);
            }
            Op::Batch { ops, .. } => ops.iter().for_each(|op| deleted_names(op, out)),
            _ => {}
        }
    }
    let mut deleted = BTreeSet::new();
    deleted_names(op, &mut deleted);
    deleted.retain(|name| !font.glyphs.contains_key(*name));
    if deleted.is_empty() {
        return Ok(());
    }
    let left = dangling(font);
    for name in deleted {
        let blocking: Vec<Dependent> = left.iter().filter(|d| d.on == name).cloned().collect();
        if !blocking.is_empty() {
            return Err(refusal(name, true, &blocking));
        }
    }
    Ok(())
}

/// Every glyph that deleting `name` with its dependents deletes, each after
/// everything built on it: the dependents furthest out first, each glyph's
/// generated forms before the glyph, and `name` last.
fn deletion_order(font: &Font, refs: &[Dependent], name: &str) -> Vec<String> {
    let mut users: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for d in refs {
        if d.glyph != d.on {
            users
                .entry(d.on.as_str())
                .or_default()
                .push(d.glyph.as_str());
        }
    }
    let mut order: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    // Depth first, in post-order, without recursion: a glyph is written once
    // every glyph built on it (and every form drawn from it) has been written.
    let mut stack: Vec<(String, bool)> = vec![(name.to_owned(), false)];
    while let Some((glyph, expanded)) = stack.pop() {
        if expanded {
            order.push(glyph);
            continue;
        }
        if !seen.insert(glyph.clone()) {
            continue;
        }
        stack.push((glyph.clone(), true));
        let mut next: Vec<String> = users
            .get(glyph.as_str())
            .map(|u| u.iter().map(|s| (*s).to_owned()).collect())
            .unwrap_or_default();
        next.extend(generated_forms(font, &glyph));
        next.sort();
        next.dedup();
        for n in next.into_iter().rev() {
            if !seen.contains(&n) {
                stack.push((n, false));
            }
        }
    }
    order
}

/// `user` as it is kept when `on` is deleted: drawn as it stands, no longer
/// referring to `on` in any of `kinds`.
fn detached_glyph(
    font: &Font,
    user: &str,
    on: &str,
    kinds: &BTreeSet<ReferenceKind>,
) -> Result<Glyph> {
    let mut glyph = font.glyph(user)?.clone();
    if kinds.contains(&ReferenceKind::Part) {
        glyph = part_copied_in(font, &glyph, on)?;
    }
    for kind in kinds {
        match kind {
            ReferenceKind::Part => {}
            ReferenceKind::Ligature => {
                glyph.ligature_of.clear();
                glyph.ligature_kind = Default::default();
                glyph.composed = false;
            }
            ReferenceKind::RunPiece => {
                glyph.run_piece = None;
                glyph.composed = false;
            }
            ReferenceKind::Alternate => glyph.alternate = None,
            ReferenceKind::PositionForm => glyph.position_form = None,
            ReferenceKind::Conjunct => glyph.reordering = None,
            ReferenceKind::Form => {
                glyph.shaping = None;
                glyph.reordering = None;
            }
            ReferenceKind::Structure => {
                glyph.structure = None;
                glyph.layout_engine = 0;
            }
        }
    }
    // A character composed from `on` is drawn by hand from now on: composing
    // it again would need the glyph that is going.
    if kinds.contains(&ReferenceKind::Part) {
        glyph.structure = None;
        glyph.layout_engine = 0;
    }
    Ok(glyph)
}

/// `glyph` with its part `on` drawn into it. Where possible, the part's
/// strokes are copied in where it is placed (`glyph detach --part`), so the
/// glyph stays editable. Where there is nothing to copy (a mark, a baked
/// outline, a part already gone, a glyph that is itself baked), the drawing
/// is kept as it shows now, baked, and the reference is dropped. A glyph
/// that shows nothing (its part was gone when it was saved) only drops the
/// reference.
fn part_copied_in(font: &Font, glyph: &Glyph, on: &str) -> Result<Glyph> {
    if font.glyphs.contains_key(on)
        && !glyph.baked
        && let Ok(Op::Batch { ops, .. }) = crate::parts::detach_op(font, &glyph.name, Some(on))
        && let [Op::RestoreGlyph { glyph: copied }] = ops.as_slice()
    {
        return Ok(copied.clone());
    }
    let mut kept = glyph.clone();
    kept.components.retain(|c| c.base != on);
    // Nothing shows (a part already gone took its drawing with it): there is
    // nothing to keep, only the reference to drop.
    if kept.outline.is_empty() {
        return Ok(kept);
    }
    kept.baked = true;
    kept.status = GlyphStatus::Designed;
    Ok(kept)
}

/// The index of which glyphs refer to which, kept up to date while one
/// change applies. The follows that redraw what a changed glyph is drawn
/// into look their glyphs up here. The index is built on first use from the
/// font as it then stands. Every op of a batch then tells it what the op
/// touched.
#[derive(Debug, Default)]
pub(crate) struct Following {
    index: Option<Index>,
    /// The change being applied is a run that draws the joined forms itself
    /// (`font join on`, `font join on --glyph`, or the undo of one). So a
    /// letter that it restores is not followed by its forms. The batch
    /// places every form that it wants. A follow that drew them from the
    /// letter would draw over the run's forms with its own forms (tuned
    /// against the partners as they stand, not all together). The font would
    /// then hold forms that the run never recorded (see
    /// `cursive::follow_forms`).
    pub(crate) draws_joins: bool,
    /// The change being applied puts recorded glyphs back as they were (an
    /// undo, or a refused change taken back). A ligature's hand mark comes
    /// back with the ligature, so a letter put back marks no ligature (see
    /// `compose::mark_hand_ligature`). And undo restores the files as they
    /// were, whatever order the batch puts its glyphs back in.
    pub(crate) puts_back: bool,
    /// In such a run, the glyphs that it put back with their outlines. The
    /// record keeps an outline only where drawing the glyph again would not
    /// give it, so the run leaves these glyphs as recorded. It does not draw
    /// them again when a part of theirs is put back after them.
    pub(crate) kept_as_recorded: BTreeSet<String>,
    /// In such a run, every glyph that a batch of the run puts back, read
    /// from the batch before its first op applies. Each comes back as
    /// recorded. No follow of the run draws it again from its letters,
    /// whether the batch puts the letters back before the glyph or after it
    /// (see `compose::follow_letters`).
    pub(crate) put_back_by_the_batch: BTreeSet<String>,
    /// Set while a run of ops is applied one after another (a rebuild
    /// replaying an entry): the composed characters each op moves are
    /// noted here and laid out once, together, when the run ends (see
    /// `han_compose::follow_deferred`), not after every op.
    pub(crate) deferred_han: Option<DeferredHan>,
    /// Set in the same run: the glyphs that each op changed, each with the
    /// number of the op that last changed it. Their users (the glyphs that
    /// place them) are drawn again once, together, when the run ends (see
    /// `ops::redraw_deferred_users`), not after every op. A user that an op
    /// of the run set itself, after the last change to what it places, stays
    /// as that op left it.
    pub(crate) deferred_users: Option<BTreeMap<String, usize>>,
    /// How many ops the run has applied: the number the next change gets.
    pub(crate) ops_applied: usize,
    /// Set while a batch that only accepts drawings applies (`glyph derive
    /// --all`): the glyphs that the ops drew again and whose joined forms
    /// and variants still wait, in the order of the ops. The batch draws
    /// those forms and variants together, before an op on a form or a
    /// variant and when its ops are through (see
    /// `ops::follow_drawings_together`), not after every op.
    pub(crate) deferred_drawings: Option<Vec<String>>,
    /// The joined forms and variants that a new pen left undrawn, each as it
    /// stood then, because the follows of the change draw them again from
    /// new strokes (see `ops::draw_what_is_owed`).
    pub(crate) owed: Vec<crate::model::Glyph>,
    /// The glyphs that hold outline overrides, read once in a change, when
    /// an op of it first reshapes a stroke (see
    /// `outline_overrides::drop_unanchored`). `None` until then.
    pub(crate) overridden: Option<BTreeSet<String>>,
    /// How many times the index was built: the scaling test counts them.
    #[cfg(test)]
    builds: usize,
}

/// What a run of ops moved that composed characters must follow, kept
/// until the run ends.
#[derive(Debug, Default)]
pub(crate) struct DeferredHan {
    /// The glyphs the ops changed.
    pub(crate) moved: BTreeSet<String>,
    /// The glyphs whose own em or pen an op changed.
    pub(crate) own: BTreeSet<String>,
    /// Whether an op moved every face (a new style or metrics): every
    /// composed character is then laid out again.
    pub(crate) everything: bool,
    /// The bases of the position forms that the ops made, changed or took
    /// away. Only the characters whose structure uses one of these bases are
    /// read for them, as a single `glyph position-form` reads them.
    pub(crate) forms_of: BTreeSet<String>,
    /// The skeleton bounds of each changed glyph before the run's first
    /// change to it: a glyph that places it squeezed keeps that box (see
    /// `han_compose::refit_placed`).
    pub(crate) before_bounds: BTreeMap<String, kurbo::Rect>,
    /// In a run that puts recorded glyphs back (an undo), the glyphs that it
    /// put back. Each comes back exactly as recorded. The run does not lay
    /// it out or draw it again from its parts, even where a part of it is put
    /// back later in the run. A character that an older rule laid out would
    /// otherwise come back in this rule's layout.
    pub(crate) put_back: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Index {
    /// Each glyph, and the names it refers to.
    refers: BTreeMap<String, Vec<String>>,
    /// Each name referred to, and the glyphs that refer to it.
    users: HashMap<String, BTreeSet<String>>,
    /// Each composed Han character, and the characters that its kept
    /// structure names at any depth (⿰口阿 names 口 and 阿).
    names: BTreeMap<String, Vec<char>>,
    /// Each character that a structure names, and the composed characters
    /// whose structures name it.
    named_by: HashMap<char, BTreeSet<String>>,
    /// The glyphs that carry a join anchor (`entry` or `exit`): every
    /// glyph that can make a font joined is among them.
    anchored: BTreeSet<String>,
}

impl Index {
    fn build(font: &Font) -> Index {
        let mut index = Index::default();
        for g in font.glyphs.values() {
            index.add(g);
        }
        index
    }

    fn add(&mut self, g: &Glyph) {
        let targets: Vec<String> = named_references(g)
            .into_iter()
            .map(|(_, n)| n.to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for t in &targets {
            self.users
                .entry(t.clone())
                .or_default()
                .insert(g.name.clone());
        }
        self.refers.insert(g.name.clone(), targets);
        let named = han_structure_chars(g);
        if !named.is_empty() {
            for c in &named {
                self.named_by.entry(*c).or_default().insert(g.name.clone());
            }
            self.names.insert(g.name.clone(), named);
        }
        if carries_join_anchor(g) {
            self.anchored.insert(g.name.clone());
        }
    }

    fn remove(&mut self, name: &str) {
        if let Some(old) = self.refers.remove(name) {
            for t in old {
                if let Some(users) = self.users.get_mut(&t) {
                    users.remove(name);
                    if users.is_empty() {
                        self.users.remove(&t);
                    }
                }
            }
        }
        if let Some(old) = self.names.remove(name) {
            for c in old {
                if let Some(users) = self.named_by.get_mut(&c) {
                    users.remove(name);
                    if users.is_empty() {
                        self.named_by.remove(&c);
                    }
                }
            }
        }
        self.anchored.remove(name);
    }

    /// Read `name` again, and every glyph named as a form of it
    /// (`name.<suffix>`), since follows redraw those forms with it.
    fn refresh(&mut self, font: &Font, name: &str) {
        let prefix = format!("{name}.");
        let mut names: BTreeSet<String> = font
            .glyphs
            .range(prefix.clone()..)
            .take_while(|(n, _)| n.starts_with(&prefix))
            .map(|(n, _)| n.clone())
            .collect();
        names.extend(
            self.refers
                .range(prefix.clone()..)
                .take_while(|(n, _)| n.starts_with(&prefix))
                .map(|(n, _)| n.clone()),
        );
        names.insert(name.to_owned());
        for n in names {
            self.remove(&n);
            if let Some(g) = font.glyphs.get(&n) {
                self.add(g);
            }
        }
    }
}

/// The characters that a composed Han character's kept structure names, at
/// any depth, each once. Empty for a glyph without such a structure. A
/// Hangul syllable's jamo are left out: only a Han layout draws a part as
/// the parts that the part places (see `han_compose::drawn_apart_parts`).
fn han_structure_chars(glyph: &Glyph) -> Vec<char> {
    let Some(text) = glyph.structure.as_deref() else {
        return Vec::new();
    };
    if crate::hangul::parse_structure(text).is_some() {
        return Vec::new();
    }
    let mut chars = crate::han_structure::Structure::parse(text)
        .map(|s| s.parts())
        .unwrap_or_default();
    chars.sort_unstable();
    chars.dedup();
    chars
}

/// Whether a glyph carries a join anchor.
fn carries_join_anchor(g: &Glyph) -> bool {
    g.anchors
        .iter()
        .any(|a| a.name == crate::cursive::ENTRY || a.name == crate::cursive::EXIT)
}

impl Following {
    fn index(&mut self, font: &Font) -> &mut Index {
        #[cfg(test)]
        if self.index.is_none() {
            self.builds += 1;
        }
        self.index.get_or_insert_with(|| Index::build(font))
    }

    /// Every glyph that refers to any of `names` by name, in glyph-name
    /// order (the order that the font's map holds them in): a superset of
    /// the glyphs that a follow looks for. The follow then reads each one as
    /// it is.
    pub(crate) fn users_of<'a>(
        &mut self,
        font: &Font,
        names: impl IntoIterator<Item = &'a str>,
    ) -> BTreeSet<String> {
        let index = self.index(font);
        let mut out = BTreeSet::new();
        for n in names {
            if let Some(users) = index.users.get(n) {
                out.extend(users.iter().cloned());
            }
        }
        out
    }

    /// Every composed Han character whose kept structure names a character
    /// that one of `names` carries, in glyph-name order. A character can be
    /// drawn from such a glyph without placing it (see
    /// `han_compose::drawn_apart_parts`), so this is the superset that the
    /// layout reads besides [`Following::users_of`].
    pub(crate) fn named_in_structures<'a>(
        &mut self,
        font: &Font,
        names: impl IntoIterator<Item = &'a str>,
    ) -> BTreeSet<String> {
        let index = self.index(font);
        let mut out = BTreeSet::new();
        for n in names {
            let Some(g) = font.glyphs.get(n) else {
                continue;
            };
            for c in &g.unicodes {
                if let Some(users) = index.named_by.get(c) {
                    out.extend(users.iter().filter(|u| u.as_str() != n).cloned());
                }
            }
        }
        out
    }

    /// Whether the font's letters are joined, as [`crate::cursive::is_joined`]
    /// decides, read off only the glyphs that carry a join anchor.
    pub(crate) fn is_joined(&mut self, font: &Font) -> bool {
        let index = self.index(font);
        crate::cursive::is_joined_among(
            font,
            index.anchored.iter().filter_map(|n| font.glyphs.get(n)),
        )
    }

    /// An op applied (or a follow drew again) and touched `op`'s glyphs,
    /// the reply's and the inverse's: read them again. An op that redraws
    /// the whole font drops the index, which is built again when next needed.
    pub(crate) fn touched(
        &mut self,
        font: &Font,
        op: &Op,
        reply: &crate::ops::Reply,
        inverse: &Op,
    ) {
        // A batch's ops each told the index what they touched as they applied.
        if self.index.is_none() || matches!(op, Op::Batch { .. }) {
            return;
        }
        let mut names: Vec<&str> = Vec::new();
        if !local_names(op, &mut names) || !local_names(inverse, &mut names) {
            self.index = None;
            return;
        }
        match reply {
            crate::ops::Reply::Changed { glyphs } => {
                names.extend(glyphs.iter().map(String::as_str))
            }
            crate::ops::Reply::Glyph { glyph } => names.push(glyph.name.as_str()),
        }
        self.refresh(font, names);
    }

    /// Forget the index: the font changed behind it (an op put back by a
    /// path with an index of its own), so it is built again when next needed.
    pub(crate) fn refresh_all(&mut self) {
        self.index = None;
    }

    /// Read these glyphs again: a follow drew them anew.
    pub(crate) fn refresh<'a>(&mut self, font: &Font, names: impl IntoIterator<Item = &'a str>) {
        let Some(index) = &mut self.index else {
            return;
        };
        let names: BTreeSet<&str> = names.into_iter().collect();
        for n in names {
            index.refresh(font, n);
        }
        // A glyph added or taken out that no op named: start again.
        if index.refers.len() != font.glyphs.len() {
            self.index = None;
        }
    }

    /// In a debug build, on a font small enough to read whole after every
    /// batch, check that the index is the one that the font builds. A follow
    /// that drew a glyph without reporting it then shows up in every test
    /// that exercises it.
    pub(crate) fn debug_check(&self, font: &Font) {
        if cfg!(debug_assertions)
            && font.glyphs.len() <= 600
            && let Some(index) = &self.index
        {
            let built = Index::build(font);
            debug_assert!(
                *index == built,
                "the dependency index drifted from the font: {:?}",
                drift(index, &built)
            );
        }
    }
}

/// The first glyph that the kept index reads differently from a fresh one.
fn drift(kept: &Index, built: &Index) -> Option<String> {
    let names: BTreeSet<&String> = kept.refers.keys().chain(built.refers.keys()).collect();
    names
        .into_iter()
        .find(|n| {
            kept.refers.get(*n) != built.refers.get(*n)
                || kept.names.get(*n) != built.names.get(*n)
                || kept.anchored.contains(*n) != built.anchored.contains(*n)
        })
        .cloned()
}

/// The glyphs that `op` names by itself, as [`local_names`] reads them; none
/// for an op that redraws the whole font.
pub(crate) fn glyphs_of(op: &Op) -> Vec<&str> {
    let mut names = Vec::new();
    if local_names(op, &mut names) {
        names
    } else {
        Vec::new()
    }
}

/// The glyphs that `op` names by itself, and whether they are all that it
/// touches (see [`local_names`]). A view of a recorded change reads both.
pub(crate) fn named_and_whether_all(op: &Op) -> (Vec<&str>, bool) {
    let mut names = Vec::new();
    let all = local_names(op, &mut names);
    (names, all)
}

/// Push the glyph names that `op` touches by itself onto `names`, and report
/// whether that is all it touches: an op that redraws the whole font (a
/// new pen, new lines, a monospace cell, vertical or joined forms for
/// every glyph, natural variation) is not local.
fn local_names<'a>(op: &'a Op, names: &mut Vec<&'a str>) -> bool {
    match op {
        Op::SetMetrics { .. }
        | Op::SetStyle { .. }
        | Op::SetScriptStyle { .. }
        | Op::SetMonospace { .. }
        | Op::SetVertical { .. }
        | Op::SetJoinStyle { .. }
        | Op::SetNaturalVariation { .. } => false,
        Op::Batch { ops, .. } => ops.iter().all(|o| local_names(o, names)),
        Op::AddGlyph { name, .. } | Op::DeleteGlyph { name } => {
            names.push(name);
            true
        }
        Op::RestoreGlyph { glyph } => {
            names.push(&glyph.name);
            true
        }
        Op::SetStrokes { glyph, .. }
        | Op::TransformGlyph { glyph, .. }
        | Op::SetSegmentCurve { glyph, .. }
        | Op::ComposeFromLetter { glyph, .. }
        | Op::SetGlyphPen { glyph, .. }
        | Op::SetPenScale { glyph, .. }
        | Op::SetGlyphApex { glyph, .. }
        | Op::SetGlyphJoins { glyph, .. }
        | Op::SetExitReach { glyph, .. }
        | Op::SetAdvance { glyph, .. }
        | Op::SetSidebearings { glyph, .. }
        | Op::SetUnicodes { glyph, .. }
        | Op::SetAnchors { glyph, .. }
        | Op::SetLigature { glyph, .. }
        | Op::SetComponents { glyph, .. }
        | Op::SetStructure { glyph, .. }
        | Op::SetLayoutEngine { glyph, .. }
        | Op::SetPositionForm { glyph, .. }
        | Op::SetShapes { glyph, .. }
        | Op::SetShaping { glyph, .. }
        | Op::SetReordering { glyph, .. }
        | Op::SetAlternate { glyph, .. }
        | Op::Bake { glyph }
        | Op::Unbake { glyph }
        | Op::ExtractStrokes { glyph }
        | Op::DeriveGlyph { glyph }
        | Op::SetOutline { glyph, .. }
        | Op::SetOverrides { glyph, .. }
        | Op::SetLayers { glyph, .. }
        | Op::SetBackground { glyph, .. }
        | Op::SetForeground { glyph, .. } => {
            names.push(glyph);
            true
        }
        Op::SetKern { left, right, .. } => {
            names.push(left);
            names.push(right);
            true
        }
        Op::SetInfo { .. }
        | Op::SetClassification { .. }
        | Op::SetBrief { .. }
        | Op::SetSamplePhrases { .. }
        | Op::SetWeightPolicy { .. }
        | Op::SetTarget { .. }
        | Op::SetFrequencyList { .. }
        | Op::SetAxes { .. }
        | Op::SetMaster { .. }
        | Op::RemoveMaster { .. }
        | Op::SetFeatureName { .. }
        | Op::SetJoinAlternates { .. }
        | Op::SetJoinEngine { .. }
        | Op::SetDrawEngine { .. }
        | Op::SetJoinMark { .. }
        | Op::SetJoinWeights { .. }
        | Op::SetReferenceMark { .. }
        | Op::SetKernMark { .. }
        | Op::SetProportional { .. }
        | Op::SetVerticalKern { .. }
        | Op::SetVoice { .. }
        | Op::SetAutoKerning { .. }
        | Op::SetSpacing { .. }
        | Op::SetGroup { .. }
        | Op::SetNote { .. }
        | Op::AddStyle { .. }
        | Op::RemoveStyle { .. }
        | Op::RestoreStyle { .. }
        | Op::MoveGlyph { .. } => true,
    }
}

// Why not the CLI or the UI: how often a batch reads the whole font is internal, and a timing
// on a shared machine proves nothing. The test counts the reads, and checks that the batch
// draws what the same ops draw one by one.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::model::{Component, Metrics, Stroke, StrokeRole, SvgPath};

    fn stroke(d: &str) -> Stroke {
        Stroke {
            flourish: None,
            id: "stem".into(),
            role: StrokeRole::Stem,
            skeleton: SvgPath::new(d),
            start: None,
            end: None,
            width: Default::default(),
        }
    }

    fn ops(n: usize) -> Vec<Op> {
        let mut ops = vec![
            Op::AddGlyph {
                name: "o".into(),
                unicodes: vec!['o'],
                advance: 500.0,
            },
            Op::SetStrokes {
                glyph: "o".into(),
                strokes: vec![stroke("M 250 0 L 250 500")],
            },
        ];
        for i in 0..n {
            let name = format!("g{i}");
            ops.push(Op::AddGlyph {
                name: name.clone(),
                unicodes: Vec::new(),
                advance: 500.0,
            });
            ops.push(Op::SetComponents {
                glyph: name,
                components: vec![Component {
                    base: if i % 2 == 0 {
                        "o".into()
                    } else {
                        format!("g{}", i - 1)
                    },
                    transform: [1.0, 0.0, 0.0, 1.0, 10.0, 0.0],
                }],
            });
        }
        // A change to the part every other glyph is built on, followed
        // through the chain.
        ops.push(Op::SetStrokes {
            glyph: "o".into(),
            strokes: vec![stroke("M 200 0 L 260 500")],
        });
        ops
    }

    #[test]
    fn a_batch_reads_the_whole_font_once_however_many_ops_it_has() {
        let n = 400;
        let mut batched = Font::new("T", "Regular", Metrics::default());
        let mut following = Following::default();
        crate::ops::apply_following(
            &mut batched,
            &Op::Batch {
                label: None,
                ops: ops(n),
            },
            &mut following,
        )
        .unwrap();
        assert_eq!(following.builds, 1, "the index is built once per batch");

        let mut one_by_one = Font::new("T", "Regular", Metrics::default());
        for op in ops(n) {
            crate::ops::apply(&mut one_by_one, &op).unwrap();
        }
        assert_eq!(batched, one_by_one);
        assert!(
            !batched
                .glyph(&format!("g{}", n - 1))
                .unwrap()
                .outline
                .is_empty(),
            "the change reached the end of the chain"
        );
    }
}
