//! The fonts that a full proof sets, which the CLI and both apps read the same
//! way: every style of the family that the open style belongs to (or that
//! style alone), and the folder that holds the family's proof.

use std::path::PathBuf;

use loveletter_font::session::FontStore;
use loveletter_font::{Font, Result};

use crate::UfoStore;

/// The family to proof: the folder that keeps its proof (the folder whose
/// `.loveletter/` holds it), and each style by name, first style first.
#[derive(Debug, Clone)]
pub struct ProofFamily {
    pub root: PathBuf,
    pub styles: Vec<(String, Font)>,
}

/// Read the family that `store` belongs to. `open` is the open style as it is
/// now (the session's font); the other styles are read from disk. With
/// `only_this_style`, the family is the open style alone, and its proof is kept
/// beside it.
pub fn proof_family(store: &UfoStore, open: &Font, only_this_style: bool) -> Result<ProofFamily> {
    let own = || ProofFamily {
        root: store.root().to_path_buf(),
        styles: vec![(open.info.style_name.clone(), open.clone())],
    };
    let Some(ds) = store.designspace_path() else {
        return Ok(own());
    };
    let styles = UfoStore::family_styles(ds)?;
    if only_this_style || styles.len() < 2 {
        return Ok(own());
    }
    let names: Vec<String> = styles.into_iter().map(|s| s.name).collect();
    proof_family_of(store, open, &names)
}

/// The names of the styles that [`proof_family`] reads, first style first,
/// without reading the styles themselves.
pub fn family_style_names(store: &UfoStore, open: &Font) -> Result<Vec<String>> {
    let own = || vec![open.info.style_name.clone()];
    let Some(ds) = store.designspace_path() else {
        return Ok(own());
    };
    let styles = UfoStore::family_styles(ds)?;
    if styles.len() < 2 {
        return Ok(own());
    }
    Ok(styles.into_iter().map(|s| s.name).collect())
}

/// Read only the styles of the family that `names` lists (as
/// [`family_style_names`] gives them), in the family's order. A style that
/// is not read costs nothing, so a proof of one style of a large family
/// reads one font.
pub fn proof_family_of(store: &UfoStore, open: &Font, names: &[String]) -> Result<ProofFamily> {
    let own = || ProofFamily {
        root: store.root().to_path_buf(),
        styles: vec![(open.info.style_name.clone(), open.clone())],
    };
    let Some(ds) = store.designspace_path() else {
        return Ok(own());
    };
    let styles = UfoStore::family_styles(ds)?;
    if styles.len() < 2 {
        return Ok(own());
    }
    let mut fonts = Vec::new();
    for style in styles.iter().filter(|s| names.contains(&s.name)) {
        let font = if style.ufo == store.ufo_path() {
            open.clone()
        } else {
            UfoStore::open_style(ds, Some(&style.name))?.load()?
        };
        fonts.push((style.name.clone(), font));
    }
    Ok(ProofFamily {
        root: ds
            .parent()
            .map_or_else(|| store.root().to_path_buf(), std::path::Path::to_path_buf),
        styles: fonts,
    })
}
