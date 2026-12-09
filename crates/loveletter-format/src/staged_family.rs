//! The styles of a family, open together, taking changes in memory and
//! saving them together. `batch --commands` runs a file of commands this
//! way. Each command is worked out from the styles as the commands before it
//! left them, as if each had been saved. A shared edit reaches the other
//! styles as it does when it is saved on its own (see [`carry_to_family`]).
//! In the end each style saves once. The first style's change is the undo
//! step: every other style's part is carried from it, so undoing it there
//! undoes the whole family's change (see [`crate::step_in_family`]).
//!
//! [`carry_to_family`]: crate::carry_to_family

use std::path::PathBuf;

use loveletter_font::{CarriedFrom, Error, ErrorCode, Font, Op, Result, Session};
use serde::Serialize;

use crate::store::{in_parallel, no_style};
use crate::{FamilyStyle, StyleCarry, UfoStore};

#[derive(Debug)]
pub struct StagedFamily {
    /// The designspace that lists the styles; `None` for a font of one style.
    designspace: Option<PathBuf>,
    styles: Vec<FamilyStyle>,
    /// Each style's session once it is open, in the order of `styles`.
    sessions: Vec<Option<Session<UfoStore>>>,
    actor: String,
    /// Whether a change kerns again what it moved (see [`Session::set_rekern`]).
    rekern: bool,
}

/// What one style saved, or would save in a dry run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StyleSaved {
    pub style: String,
    /// The style's history entry for its part of the change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    /// How many glyphs the change touched in the style.
    pub glyphs: usize,
    /// The style whose entry this part is carried from: undoing that entry
    /// there undoes this part too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carried_from: Option<String>,
    /// How many kerning pairs moved because kerning follows the shapes.
    #[serde(skip_serializing_if = "is_zero")]
    pub rekerned: usize,
    /// Why the style could not save its part, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl StagedFamily {
    /// The family around `session`, which is open on one of its styles. The
    /// other styles open when a change first reaches them. Returns the family
    /// and the place of the session's style in it.
    pub fn around(session: Session<UfoStore>, actor: &str, rekern: bool) -> Result<(Self, usize)> {
        let ufo = session.store().ufo_path().to_path_buf();
        let (designspace, styles) = match session.store().designspace_path() {
            Some(ds) => (Some(ds.to_path_buf()), UfoStore::family_styles(ds)?),
            None => (
                None,
                vec![FamilyStyle {
                    name: session.font().info.style_name.clone(),
                    ufo: ufo.clone(),
                    location: Default::default(),
                    default: true,
                }],
            ),
        };
        let Some(here) = styles.iter().position(|s| s.ufo == ufo) else {
            return Err(Error::new(
                ErrorCode::NotFound,
                format!("the designspace does not list {}", ufo.display()),
            )
            .with_hint("Open the font through its .designspace."));
        };
        let mut sessions: Vec<Option<Session<UfoStore>>> =
            std::iter::repeat_with(|| None).take(styles.len()).collect();
        sessions[here] = Some(session);
        let family = StagedFamily {
            designspace,
            styles,
            sessions,
            actor: actor.to_owned(),
            rekern,
        };
        Ok((family, here))
    }

    /// The name of the style at `index`.
    pub fn style_name(&self, index: usize) -> &str {
        self.styles.get(index).map_or("", |s| s.name.as_str())
    }

    /// The place of the style named `name`, in any case.
    pub fn index_of(&self, name: &str) -> Result<usize> {
        self.styles
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| {
                let known: Vec<String> = self.styles.iter().map(|s| s.name.clone()).collect();
                no_style(name, &known)
            })
    }

    /// Take out the session of the style at `index`, opening the style first
    /// when it is not open yet. Give it back with [`Self::put_back`].
    pub fn take(&mut self, index: usize) -> Result<Session<UfoStore>> {
        match self.sessions.get_mut(index).and_then(Option::take) {
            Some(session) => Ok(session),
            None => self.open(index),
        }
    }

    /// Give back a session that [`Self::take`] took out.
    pub fn put_back(&mut self, index: usize, session: Session<UfoStore>) {
        if let Some(slot) = self.sessions.get_mut(index) {
            *slot = Some(session);
        }
    }

    fn open(&self, index: usize) -> Result<Session<UfoStore>> {
        open_style(
            self.designspace.as_ref(),
            &self.styles[index],
            &self.actor,
            self.rekern,
        )
    }

    /// Stage in every other style its share of `op`, an edit about to be
    /// staged in the style at `from`, whose font is `before`. The styles work
    /// out and apply their shares in parallel, in memory; styles that share a
    /// folder go one after another. A style that cannot take its share keeps
    /// its font as it was and says why in its row, as when the edit is saved
    /// on its own.
    pub fn carry_staged(&mut self, from: usize, op: &Op, before: &Font) -> Vec<StyleCarry> {
        let (designspace, actor, rekern) = (self.designspace.as_ref(), &self.actor, self.rekern);
        let items: Vec<_> = self
            .styles
            .iter()
            .zip(self.sessions.iter_mut())
            .enumerate()
            .filter(|(i, _)| *i != from)
            .map(|(_, (style, slot))| (style.ufo.as_path(), (style, slot)))
            .collect();
        in_parallel(items, false, |(style, slot)| {
            let mut opened = None;
            let staged = (|| -> Result<(bool, Vec<loveletter_font::family::Kept>)> {
                let session = match slot.as_mut() {
                    Some(session) => session,
                    None => opened.insert(open_style(designspace, style, actor, rekern)?),
                };
                let carried = loveletter_font::family::carry(op, before, session.font())?;
                let kept = carried.kept;
                match carried.op {
                    Some(op) => {
                        session.stage_carried(op)?;
                        Ok((true, kept))
                    }
                    None => Ok((false, kept)),
                }
            })();
            if let Some(session) = opened {
                *slot = Some(session);
            }
            match staged {
                Ok((carried, kept)) => StyleCarry {
                    style: style.name.clone(),
                    carried,
                    kept,
                    error: None,
                },
                Err(e) => StyleCarry {
                    style: style.name.clone(),
                    carried: false,
                    kept: Vec::new(),
                    error: Some(e.message),
                },
            }
        })
    }

    /// What each style would save: the styles whose fonts the staged ops
    /// changed, in the family's order.
    pub fn staged(&self) -> Vec<StyleSaved> {
        self.styles
            .iter()
            .zip(&self.sessions)
            .filter_map(|(style, slot)| {
                let session = slot.as_ref().filter(|s| s.has_staged())?;
                Some(StyleSaved {
                    style: style.name.clone(),
                    id: None,
                    glyphs: session.staged_glyphs(),
                    carried_from: None,
                    rekerned: 0,
                    error: None,
                })
            })
            .collect()
    }

    /// Save each style's staged ops as one change labelled `label`, and
    /// return what each style saved. The style at `first` saves first when it
    /// changed, else the first style that did. Its entry is the undo step,
    /// and every other style's part is carried from it.
    ///
    /// Every style is checked before any is saved. When another process saved
    /// a style while the ops were staged, nothing is saved. The other styles
    /// save in parallel. A style that cannot save its part after the first
    /// style saved says why in its row.
    pub fn commit(&mut self, first: usize, label: Option<String>) -> Result<Vec<StyleSaved>> {
        for (style, slot) in self.styles.iter().zip(&self.sessions) {
            if let Some(session) = slot.as_ref().filter(|s| s.has_staged())
                && session.files_moved()
            {
                return Err(Error::new(
                    ErrorCode::Conflict,
                    format!(
                        "another process saved {} while the commands ran, so nothing was saved",
                        style.name
                    ),
                )
                .with_detail("style", style.name.clone())
                .with_hint(
                    "Run the commands again: they are worked out again from the font as it is now.",
                ));
            }
        }
        let changed = |i: usize| self.sessions[i].as_ref().is_some_and(Session::has_staged);
        let Some(first) = std::iter::once(first)
            .chain(0..self.styles.len())
            .find(|&i| i < self.styles.len() && changed(i))
        else {
            return Ok(Vec::new());
        };
        let first_name = self.styles[first].name.clone();
        let first_row = match self.sessions[first].as_mut() {
            Some(session) => saved_row(&first_name, session, label.clone(), None)?,
            None => return Ok(Vec::new()),
        };
        let carried_from = first_row.id.map(|entry| CarriedFrom {
            style: first_name.clone(),
            entry,
        });
        let items: Vec<_> = self
            .styles
            .iter()
            .zip(self.sessions.iter_mut())
            .enumerate()
            .filter(|(i, (_, slot))| *i != first && slot.as_ref().is_some_and(Session::has_staged))
            .filter_map(|(_, (style, slot))| Some((style.ufo.as_path(), (style, slot.as_mut()?))))
            .collect();
        let rows = in_parallel(items, false, |(style, session)| {
            if let Some(from) = &carried_from {
                session.carry_from(from.clone());
            }
            saved_row(&style.name, session, label.clone(), carried_from.as_ref()).unwrap_or_else(
                |e| StyleSaved {
                    style: style.name.clone(),
                    id: None,
                    glyphs: 0,
                    carried_from: None,
                    rekerned: 0,
                    error: Some(e.message),
                },
            )
        });
        let mut all = vec![first_row];
        all.extend(rows);
        let order = |row: &StyleSaved| self.styles.iter().position(|s| s.name == row.style);
        all.sort_by_key(order);
        Ok(all)
    }
}

/// Save the staged ops of `session` (the style `style`) and say what it saved.
fn saved_row(
    style: &str,
    session: &mut Session<UfoStore>,
    label: Option<String>,
    carried_from: Option<&CarriedFrom>,
) -> Result<StyleSaved> {
    let glyphs = session.staged_glyphs();
    session.commit_staged(label)?;
    let id = session.next_undo_redo()?.0.map(|e| e.id);
    Ok(StyleSaved {
        style: style.to_owned(),
        id,
        glyphs,
        carried_from: carried_from.map(|c| c.style.clone()),
        rekerned: session.last_rekern(),
        error: None,
    })
}

/// Open `style` of the family that `designspace` lists (the font itself when
/// there is none), as `actor`.
fn open_style(
    designspace: Option<&PathBuf>,
    style: &FamilyStyle,
    actor: &str,
    rekern: bool,
) -> Result<Session<UfoStore>> {
    let store = match designspace {
        Some(ds) => UfoStore::open_style(ds, Some(&style.name))?,
        None => UfoStore::open(&style.ufo)?,
    };
    let mut session = Session::open(store, actor)?;
    session.set_rekern(rekern);
    Ok(session)
}
