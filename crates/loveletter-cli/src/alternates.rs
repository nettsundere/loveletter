//! Alternates are glyphs that replace other glyphs under a feature. This
//! module is the CLI half of them. The ops come from the font crate
//! (`loveletter_font::alternates`), so the apps make exactly the same ones.

use loveletter_font::alternates::{alternate_op_in, features, remove_alternate_op};
use loveletter_font::feature_forms::add_features_op;
use loveletter_font::{AlternateFeature, Error, ErrorCode, Font, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::commands::execute;

/// The arguments that `glyph alternate` was given.
pub(crate) struct AlternateArgs<'a> {
    pub of: Option<&'a str>,
    pub feature: Option<&'a str>,
    pub name: Option<&'a str>,
    pub language: Option<&'a str>,
    pub remove: bool,
}

/// `glyph alternate <glyph> --of <base> --feature <tag> [--name <text>]
/// [--language <tag>]`, or `glyph alternate <glyph> --remove`.
pub(crate) fn alternate(
    session: &mut Session<UfoStore>,
    glyph: &str,
    args: AlternateArgs<'_>,
    dry_run: bool,
) -> Result<Value> {
    let (op, change) = if args.remove {
        remove_alternate_op(session.font(), glyph)?
    } else {
        let (Some(of), Some(feature)) = (args.of, args.feature) else {
            return Err(Error::new(
                ErrorCode::Usage,
                "say which glyph this one stands in for, and under which feature",
            )
            .with_detail("glyph", glyph)
            .with_hint(format!(
                "Pass both, as in `glyph alternate {glyph} --of U --feature salt`, or --remove to make it an ordinary glyph."
            )));
        };
        let feature = AlternateFeature::parse(feature)?;
        alternate_op_in(session.font(), glyph, of, feature, args.language, args.name)?
    };
    let reply = execute(session, op, dry_run)?;
    Ok(json!({ "alternate": change, "reply": reply }))
}

/// `font features add <feature>...`: the standard features made from the
/// font's own glyphs, as one undo step.
pub(crate) fn add_features(
    session: &mut Session<UfoStore>,
    features: &[String],
    dry_run: bool,
) -> Result<Value> {
    let features = features
        .iter()
        .map(|f| f.trim())
        .filter(|f| !f.is_empty())
        .map(AlternateFeature::parse)
        .collect::<Result<Vec<_>>>()?;
    let (op, added) = add_features_op(session.font(), &features)?;
    let reply = execute(session, op, dry_run)?;
    Ok(json!({
        "added": added,
        "features": features_reply(session.font())["features"],
        "reply": reply,
    }))
}

/// The language that `--language` names, in either spelling (`ja` or `JAN`),
/// as the OpenType tag under which the font stores its forms.
pub(crate) fn language_arg(language: Option<&str>) -> Result<Option<&'static str>> {
    language.map(loveletter_font::parse_language).transpose()
}

/// `font features`: every feature under which the font has alternates, with
/// the names of its stylistic sets and the alternates that each one switches in.
pub(crate) fn features_reply(font: &Font) -> Value {
    let list = features(font);
    let hint = list.is_empty().then_some(
        "The font has no alternates yet: `glyph alternate <glyph> --of <base> --feature salt` makes one.",
    );
    json!({
        "features": list,
        "aalt": !list.is_empty(),
        "hint": hint,
    })
}

/// The features that `--features ss01,swsh` names, parsed for layout.
pub(crate) fn feature_args(tags: &[String]) -> Result<Vec<AlternateFeature>> {
    loveletter_font::alternates::parse_features(tags)
}
