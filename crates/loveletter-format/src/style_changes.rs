//! Adding a style to its family and taking it out. The family's history
//! records both as changes, so undo can take either back.
//!
//! A family's designspace sits beside its first style, which cannot be
//! removed: the first style's history is the family's own. Adding a style
//! ([`Op::AddStyle`]) and removing one ([`Op::RemoveStyle`]) are entries
//! in that history. `loveletter undo` takes them back as it takes back any
//! change. So does Edit > Undo in both apps, once they show the first style.
//!
//! The entry holds everything that puts the style in or takes it out:
//! its source and place, the axes that come and go with it, and the axis
//! ranges that it widened. An axis comes and goes with the style when no
//! other style sits off the default on it, unless the first style names it.
//!
//! The style's files must be gone from the family, yet still be there for
//! undo. Keeping them in a different place resolves this. They move into
//! the family's history folder (`.loveletter/removed-styles/<folder>`),
//! beside the history that can bring them back, and return with the style.
//! They stay there as long as the entry does. Deleting that folder frees
//! the space for good, and the style can then no longer be put back.
//!
//! Every style that a family gains has a place of its own on every axis.
//! A name that gives no place (`Mono`), at a spot that another style holds,
//! gets an axis named after it, as `Monospace=1` would. So no source is
//! ever written without a location, and no two styles sit on one spot.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use loveletter_font::family::{AxisRange, NamedDimension, StyleAxis, StyleInFamily};
use loveletter_font::{Error, ErrorCode, FontStore, Op, Result, Session};
use norad::designspace::{Axis, DesignSpaceDocument, Dimension, Source};

use crate::UfoStore;
use crate::store::{
    FamilyStyle, axis_tag, file_safe, load_designspace, no_style, source_style, sync_instances,
};

/// Where the files of removed styles are kept, inside the family's history
/// folder.
pub const REMOVED_STYLES: &str = "removed-styles";

/// The format that a family needs once its history holds a family change.
/// An older build cannot read the entry, so it must not open the family
/// to edit it.
pub(crate) const FAMILY_CHANGE_FORMAT: u32 = 14;

/// A style taken out of its family, as `font remove-style` reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleRemoved {
    pub style: StyleInFamily,
    /// The history entry that undoes it, in the first style's history.
    pub entry: u64,
    /// The axes that were removed with it.
    pub axes: Vec<String>,
    /// Where its files are kept.
    pub kept_at: PathBuf,
}

/// A style added to its family, as `font add-style` reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleAdded {
    pub added: FamilyStyle,
    /// The history entry that undoes it, in the first style's history.
    pub entry: u64,
    /// The axes that were added with it.
    pub axes: Vec<String>,
}

/// A style whose files are written but that is not yet in the family: the
/// change that [`add`] records.
pub(crate) struct Prepared {
    pub style: StyleInFamily,
    pub added: FamilyStyle,
    /// The style's own folder, made for it. It is deleted when the add is
    /// called off.
    pub folder: PathBuf,
}

impl UfoStore {
    /// Add a style to the family at `designspace`, recorded as `actor` in
    /// the first style's history.
    ///
    /// The new style is a copy of the style `from` (the first style when
    /// `None`) under the new name. It lives in `styles/<Name>/<Family>-<Name>.ufo`,
    /// so that it keeps a history of its own. The designspace lists it as a
    /// source at `location` and at the default of every other axis.
    ///
    /// The axes that the location names are added (default 0, the first
    /// style's place) or widened to reach it. A style that would sit where
    /// another one does gets an axis named after it, at 1.
    pub fn add_style(
        designspace: &Path,
        name: &str,
        location: &BTreeMap<String, f64>,
        from: Option<&str>,
        actor: &str,
    ) -> Result<StyleAdded> {
        let prepared = prepare(designspace, name, location, from)?;
        add(designspace, prepared, actor)
    }

    /// Take the style `name` out of the family at `designspace`, recorded
    /// as `actor` in the first style's history. Its source and instance are
    /// removed from the designspace, with the axes that came with it. Its
    /// files move into the family's history folder, and stay there until
    /// the removal can no longer be undone. The first style cannot be
    /// removed.
    pub fn remove_style(designspace: &Path, name: &str, actor: &str) -> Result<StyleRemoved> {
        let style = removal(designspace, name)?;
        let entry = record(
            designspace,
            Op::RemoveStyle {
                style: style.clone(),
            },
            actor,
        )?;
        Ok(StyleRemoved {
            axes: axis_names(&style),
            kept_at: family_dir(designspace).join(&style.kept_at),
            entry,
            style,
        })
    }
}

/// Run `op` in the first style's session, as `actor`, and return the
/// number of the history entry.
fn record(designspace: &Path, op: Op, actor: &str) -> Result<u64> {
    let mut session = Session::open(UfoStore::open_style(designspace, None)?, actor)?;
    session.execute(op)?;
    Ok(session.next_undo_redo()?.0.map_or(0, |e| e.id))
}

/// Write the style's files, then record that it joined the family. When
/// the record fails, the style's folder is deleted again.
pub(crate) fn add(designspace: &Path, prepared: Prepared, actor: &str) -> Result<StyleAdded> {
    let op = Op::AddStyle {
        style: prepared.style.clone(),
    };
    match record(designspace, op, actor) {
        Ok(entry) => Ok(StyleAdded {
            axes: axis_names(&prepared.style),
            added: prepared.added,
            entry,
        }),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&prepared.folder);
            Err(e)
        }
    }
}

/// Write the files of a new style, a copy of `from` named `name`, and work
/// out its place in the family. The family itself is not changed yet.
pub(crate) fn prepare(
    designspace: &Path,
    name: &str,
    location: &BTreeMap<String, f64>,
    from: Option<&str>,
) -> Result<Prepared> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::new(ErrorCode::Validation, "a style needs a name")
            .with_hint("Pass a name such as Bold, Italic or Bold Italic."));
    }
    let ds = load_designspace(designspace)?;
    if ds
        .sources
        .iter()
        .any(|s| source_style(s).eq_ignore_ascii_case(name))
    {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("the family already has a style called `{name}`"),
        )
        .with_hint("Choose another name, or work in it with --in-style."));
    }
    let mut font = UfoStore::open_style(designspace, from)?.load()?;
    let dir = family_dir(designspace);
    let part = file_safe(name);
    let folder = PathBuf::from("styles").join(&part);
    let relative = folder.join(format!("{}-{}.ufo", file_safe(&font.info.family), part));
    let ufo = dir.join(&relative);
    if ufo.exists() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("{} already exists", ufo.display()),
        )
        .with_hint("Move it away or choose another style name."));
    }

    // Its place: the location given, every other axis at its default, and
    // an axis of its own when that is where another style sits.
    let mut place = location.clone();
    let mut with = ds.clone();
    widen(&mut with, &place);
    for axis in &with.axes {
        place.entry(axis.name.clone()).or_insert(axis.default);
    }
    let taken = ds
        .sources
        .iter()
        .find(|s| position(&with, s) == at(&with, &place))
        .map(source_style);
    if let Some(other) = taken {
        if with.axes.iter().any(|a| a.name.eq_ignore_ascii_case(name)) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("`{name}` would sit where {other} does ({})", spelled(&place)),
            )
            .with_hint(format!(
                "Give it a place of its own with --location, on one of the axes {} or a new one (Width=75).",
                with.axes
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        place.insert(name.to_owned(), 1.0);
        widen(&mut with, &place);
    }

    let family = font.info.family.clone();
    let source = Source {
        familyname: Some(family.clone()),
        stylename: Some(name.to_owned()),
        name: Some(format!("{family} {name}")),
        filename: slashed(&relative),
        location: with
            .axes
            .iter()
            .filter_map(|a| {
                place.get(&a.name).map(|v| Dimension {
                    name: a.name.clone(),
                    xvalue: Some(*v),
                    ..Default::default()
                })
            })
            .collect(),
        ..Default::default()
    };
    let axes = with
        .axes
        .iter()
        .enumerate()
        .filter(|(_, a)| !ds.axes.iter().any(|old| old.name == a.name))
        .map(|(index, axis)| {
            Ok(StyleAxis {
                index,
                axis: to_json(axis)?,
                named_by: Vec::new(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let ranges = ds
        .axes
        .iter()
        .filter_map(|old| {
            let new = with.axes.iter().find(|a| a.name == old.name)?;
            ((new.minimum, new.maximum) != (old.minimum, old.maximum)).then(|| AxisRange {
                axis: old.name.clone(),
                with: (new.minimum, new.maximum),
                without: (old.minimum, old.maximum),
            })
        })
        .collect();

    std::fs::create_dir_all(ufo.parent().unwrap_or(&dir))?;
    font.info.style_name = name.to_owned();
    UfoStore::lone(ufo.clone()).save(&font)?;
    let added = FamilyStyle {
        name: name.to_owned(),
        ufo,
        location: place,
        default: false,
    };
    Ok(Prepared {
        style: StyleInFamily {
            style: name.to_owned(),
            index: ds.sources.len(),
            source: to_json(&source)?,
            axes,
            ranges,
            files: slashed(&folder),
            kept_at: waiting_place(&dir, &part),
        },
        added,
        folder: dir.join(folder),
    })
}

/// Add the axes `place` names and widen the ones it reaches past.
fn widen(ds: &mut DesignSpaceDocument, place: &BTreeMap<String, f64>) {
    for (name, value) in place {
        let value = *value;
        match ds.axes.iter_mut().find(|a| &a.name == name) {
            Some(axis) => {
                axis.minimum = Some(axis.minimum.unwrap_or(axis.default).min(value));
                axis.maximum = Some(axis.maximum.unwrap_or(axis.default).max(value));
            }
            None => ds.axes.push(Axis {
                name: name.clone(),
                tag: axis_tag(name),
                default: 0.0,
                minimum: Some(0.0_f64.min(value)),
                maximum: Some(0.0_f64.max(value)),
                ..Default::default()
            }),
        }
    }
}

/// Where a source sits on every axis: its own value, or else the default.
fn position(ds: &DesignSpaceDocument, source: &Source) -> Vec<f64> {
    ds.axes
        .iter()
        .map(|a| {
            source
                .location
                .iter()
                .find(|d| d.name == a.name)
                .and_then(|d| d.xvalue)
                .unwrap_or(a.default)
        })
        .collect()
}

/// Where `place` sits on every axis.
fn at(ds: &DesignSpaceDocument, place: &BTreeMap<String, f64>) -> Vec<f64> {
    ds.axes
        .iter()
        .map(|a| place.get(&a.name).map_or(a.default, |v| *v))
        .collect()
}

/// `Weight=400, Mono=1`.
fn spelled(place: &BTreeMap<String, f64>) -> String {
    place
        .iter()
        .map(|(a, v)| format!("{a}={v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A free place for a style's files in the family's history folder.
fn waiting_place(dir: &Path, base: &str) -> String {
    let waiting = Path::new(loveletter_font::session::HISTORY_DIR).join(REMOVED_STYLES);
    let mut kept_at = waiting.join(base);
    let mut n = 2;
    while dir.join(&kept_at).exists() {
        kept_at = waiting.join(format!("{base}-{n}"));
        n += 1;
    }
    slashed(&kept_at)
}

/// Work out what removing the style `name` from the family at
/// `designspace` would take away, and where its files would be kept.
/// Nothing is changed.
pub fn removal(designspace: &Path, name: &str) -> Result<StyleInFamily> {
    let ds = load_designspace(designspace)?;
    let Some(index) = ds
        .sources
        .iter()
        .position(|s| source_style(s).eq_ignore_ascii_case(name))
    else {
        return Err(no_style(
            name,
            &ds.sources.iter().map(source_style).collect::<Vec<_>>(),
        ));
    };
    if index == 0 {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{name}` is the family's first style; the others are drawn from it"),
        )
        .with_hint("Remove the other styles instead, or start a new family."));
    }
    let source = &ds.sources[index];
    let others: Vec<&Source> = ds
        .sources
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != index)
        .map(|(_, s)| s)
        .collect();
    // An axis on which no other style sits off the default has nothing left
    // to vary. It stays when the first style names it (its home axes, such
    // as `Weight`), or when a style would be left with no place without it.
    let leaves = |axis: &Axis| {
        let off = |s: &Source| {
            s.location
                .iter()
                .any(|d| d.name == axis.name && d.xvalue.unwrap_or(axis.default) != axis.default)
        };
        let names = |s: &Source| s.location.iter().any(|d| d.name == axis.name);
        !others.iter().any(|s| off(s)) && !ds.sources.first().is_some_and(names)
    };
    let mut axes: Vec<StyleAxis> = Vec::new();
    for (i, axis) in ds.axes.iter().enumerate().filter(|(_, a)| leaves(a)) {
        let mut named_by = Vec::new();
        for s in &others {
            if let Some(k) = s.location.iter().position(|d| d.name == axis.name) {
                named_by.push(NamedDimension {
                    style: source_style(s),
                    index: k,
                    dimension: to_json(&s.location[k])?,
                });
            }
        }
        axes.push(StyleAxis {
            index: i,
            axis: to_json(axis)?,
            named_by,
        });
    }
    // A style that would be left with no place keeps the axes that it names.
    let leaving: Vec<String> = axes
        .iter()
        .filter_map(|a| axis_of(&a.axis).ok().map(|a| a.name))
        .collect();
    let stranded = others
        .iter()
        .any(|s| !s.location.is_empty() && s.location.iter().all(|d| leaving.contains(&d.name)));
    if stranded {
        axes.retain(|a| a.named_by.is_empty());
    }
    let dir = family_dir(designspace);
    let files = style_files(source, &others);
    let base = Path::new(&files)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| source_style(source));
    Ok(StyleInFamily {
        style: source_style(source),
        index,
        source: to_json(source)?,
        axes,
        ranges: Vec::new(),
        files,
        kept_at: waiting_place(&dir, &base),
    })
}

/// The style's files: its own folder when it has one (`styles/Mono`, the
/// UFO and its history), or else its UFO alone.
fn style_files(source: &Source, others: &[&Source]) -> String {
    let ufo = Path::new(&source.filename);
    if let Some(folder) = ufo.parent().filter(|f| {
        !f.as_os_str().is_empty()
            && !f
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            && !others.iter().any(|s| Path::new(&s.filename).starts_with(f))
    }) {
        return slashed(folder);
    }
    source.filename.clone()
}

/// Carry out a family change in the family whose first style `store`
/// holds (see [`FontStore::change_family`]).
pub(crate) fn change_family(store: &UfoStore, op: &Op) -> Result<()> {
    let Some(designspace) = store.designspace_path() else {
        return Err(Error::new(
            ErrorCode::Usage,
            format!("{}: a lone UFO has no family", op.summary()),
        )
        .with_hint("Open the font through its .designspace."));
    };
    let mut ds = load_designspace(designspace)?;
    let dir = family_dir(designspace);
    let first = ds.sources.first().map(|s| dir.join(&s.filename));
    if first.as_deref() != Some(store.ufo_path()) {
        return Err(Error::new(
            ErrorCode::Usage,
            format!(
                "{}: a family change is recorded in the first style's history",
                op.summary()
            ),
        )
        .with_hint("Run it without --in-style, on the family's first style."));
    }
    match op {
        Op::RemoveStyle { style } => take_out(&mut ds, designspace, style)?,
        Op::AddStyle { style } | Op::RestoreStyle { style } => {
            put_back(&mut ds, designspace, style)?
        }
        _ => return Ok(()),
    }
    mark_format(store.ufo_path())
}

/// Take the style out: move its files to where they are kept, then update
/// the designspace.
fn take_out(ds: &mut DesignSpaceDocument, designspace: &Path, style: &StyleInFamily) -> Result<()> {
    let dir = family_dir(designspace);
    let Some(index) = ds
        .sources
        .iter()
        .position(|s| source_style(s).eq_ignore_ascii_case(&style.style))
    else {
        return Err(no_style(
            &style.style,
            &ds.sources.iter().map(source_style).collect::<Vec<_>>(),
        ));
    };
    if index == 0 {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{}` is the family's first style", style.style),
        ));
    }
    let (files, kept_at) = (dir.join(&style.files), dir.join(&style.kept_at));
    let moving = files.exists();
    if moving && kept_at.exists() {
        return Err(Error::new(
            ErrorCode::Conflict,
            format!("{} is already taken", kept_at.display()),
        )
        .with_hint("Move it away, then try again."));
    }
    ds.sources.remove(index);
    let names = axis_names(style);
    ds.axes.retain(|a| !names.contains(&a.name));
    for s in &mut ds.sources {
        s.location.retain(|d| !names.contains(&d.name));
    }
    for range in &style.ranges {
        if let Some(axis) = ds.axes.iter_mut().find(|a| a.name == range.axis) {
            (axis.minimum, axis.maximum) = range.without;
        }
    }
    sync_instances(ds);
    if moving {
        if let Some(parent) = kept_at.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(&files, &kept_at)?;
    }
    if let Err(e) = save(ds, designspace) {
        if moving {
            std::fs::rename(&kept_at, &files)?;
        }
        return Err(e);
    }
    Ok(())
}

/// Put the style in. First its files go back where they belong. Then its
/// axes return, with the places that other styles had on them, followed by
/// its ranges and its source.
fn put_back(ds: &mut DesignSpaceDocument, designspace: &Path, style: &StyleInFamily) -> Result<()> {
    let dir = family_dir(designspace);
    if ds
        .sources
        .iter()
        .any(|s| source_style(s).eq_ignore_ascii_case(&style.style))
    {
        return Err(Error::new(
            ErrorCode::Conflict,
            format!("the family has a style called `{}` again", style.style),
        )
        .with_hint(format!(
            "Remove or rename that style first (`font remove-style {0}`, `font rename-style {0} <new name>`), then try again.",
            style.style
        )));
    }
    let (files, kept_at) = (dir.join(&style.files), dir.join(&style.kept_at));
    let moving = kept_at.exists();
    if moving && files.exists() {
        return Err(Error::new(
            ErrorCode::Conflict,
            format!("{} is in the way of the style coming back", files.display()),
        )
        .with_hint("Move it away, then try again."));
    }
    if !moving && !files.exists() {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!(
                "the files of the style {} are no longer at {}",
                style.style,
                kept_at.display()
            ),
        )
        .with_hint("Put them back there (or at their old place) and try again."));
    }
    let source: Source = from_json(&style.source)?;
    for a in &style.axes {
        let axis = axis_of(&a.axis)?;
        if !ds.axes.iter().any(|x| x.name == axis.name) {
            ds.axes.insert(a.index.min(ds.axes.len()), axis);
        }
        for named in &a.named_by {
            let dimension: Dimension = from_json(&named.dimension)?;
            if let Some(s) = ds
                .sources
                .iter_mut()
                .find(|s| source_style(s).eq_ignore_ascii_case(&named.style))
                && !s.location.iter().any(|d| d.name == dimension.name)
            {
                let k = named.index.min(s.location.len());
                s.location.insert(k, dimension);
            }
        }
    }
    for range in &style.ranges {
        if let Some(axis) = ds.axes.iter_mut().find(|a| a.name == range.axis) {
            (axis.minimum, axis.maximum) = range.with;
        }
    }
    ds.sources
        .insert(style.index.clamp(1, ds.sources.len().max(1)), source);
    sync_instances(ds);
    if moving {
        if let Some(parent) = files.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(&kept_at, &files)?;
    }
    if let Err(e) = save(ds, designspace) {
        if moving {
            std::fs::rename(&files, &kept_at)?;
        }
        return Err(e);
    }
    Ok(())
}

/// Mark the first style as needing a build that can read family changes
/// in its history. An older build then refuses to open the style, instead
/// of failing on the entry after it has saved an edit. The save that
/// follows keeps the mark.
fn mark_format(ufo: &Path) -> Result<()> {
    let path = ufo.join("lib.plist");
    let mut lib = if path.exists() {
        plist::Value::from_file(&path)
            .ok()
            .and_then(plist::Value::into_dictionary)
            .unwrap_or_default()
    } else {
        plist::Dictionary::new()
    };
    let written = lib
        .get(crate::FORMAT_KEY)
        .and_then(plist::Value::as_unsigned_integer)
        .unwrap_or(1);
    if written >= u64::from(FAMILY_CHANGE_FORMAT) {
        return Ok(());
    }
    lib.insert(
        crate::FORMAT_KEY.to_owned(),
        plist::Value::Integer(u64::from(FAMILY_CHANGE_FORMAT).into()),
    );
    plist::Value::Dictionary(lib)
        .to_file_xml(&path)
        .map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot write {}: {e}", path.display()),
            )
        })
}

fn axis_names(style: &StyleInFamily) -> Vec<String> {
    style
        .axes
        .iter()
        .filter_map(|a| axis_of(&a.axis).ok().map(|a| a.name))
        .collect()
}

/// The folder of the family, spelled as the store spells it. A designspace
/// named without a folder (`--font Demo.designspace`) has an empty parent,
/// and the store reads that as `.`: with two spellings the first style's
/// UFO did not equal itself, and a family change was refused.
fn family_dir(designspace: &Path) -> PathBuf {
    crate::store::folder_of(designspace)
}

fn save(ds: &DesignSpaceDocument, designspace: &Path) -> Result<()> {
    ds.save(designspace)
        .map_err(|e| Error::new(ErrorCode::Io, format!("cannot write designspace: {e}")))
}

/// A path inside the family as the designspace and the replies spell it:
/// with forward slashes on every platform, so a family written on Windows
/// opens on a Mac.
pub(crate) fn slashed(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

fn from_json<T: serde::de::DeserializeOwned>(value: &serde_json::Value) -> Result<T> {
    serde_json::from_value(value.clone()).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("the style's designspace entry cannot be read: {e}"),
        )
    })
}

fn axis_of(value: &serde_json::Value) -> Result<Axis> {
    from_json(value)
}

// Why not the CLI or the UI: moves up to the CLI: the CLI test of `font remove-style` and
// `undo` already gets the designspace back byte for byte, so this test can go.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    // A designspace entry that is kept in a history entry is read back
    // exactly.
    #[test]
    fn a_source_and_an_axis_survive_the_history_unchanged() {
        let source = Source {
            familyname: Some("Demo".into()),
            stylename: Some("Mono".into()),
            name: Some("Demo Mono".into()),
            filename: "styles/Mono/Demo-Mono.ufo".into(),
            location: vec![Dimension {
                name: "Monospace".into(),
                xvalue: Some(1.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let axis = Axis {
            name: "Monospace".into(),
            tag: "MONO".into(),
            default: 0.0,
            minimum: Some(0.0),
            maximum: Some(1.0),
            ..Default::default()
        };
        let back: Source = from_json(&to_json(&source).unwrap()).unwrap();
        assert_eq!(back, source);
        assert_eq!(axis_of(&to_json(&axis).unwrap()).unwrap(), axis);
    }
}
