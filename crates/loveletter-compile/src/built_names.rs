//! The names that a built font gives the source's glyphs, and the way back.
//! A glyph whose source name PostScript refuses is renamed in the build (see
//! `loveletter_font::production_names`); every reader of the built `post`
//! table goes through this map, so the font's own names stay the ones that
//! the replies and the hints speak of.

use std::collections::BTreeMap;

use loveletter_font::Font;

#[derive(Debug, Clone, Default)]
pub struct BuiltNames {
    to_built: BTreeMap<String, String>,
    to_source: BTreeMap<String, String>,
}

impl BuiltNames {
    pub fn of(font: &Font) -> Self {
        let to_built = loveletter_font::production_names(font);
        let to_source = to_built
            .iter()
            .map(|(source, built)| (built.clone(), source.clone()))
            .collect();
        BuiltNames {
            to_built,
            to_source,
        }
    }

    /// The name that the built font gives `source`.
    pub fn built<'a>(&'a self, source: &'a str) -> &'a str {
        self.to_built.get(source).map_or(source, String::as_str)
    }

    /// The source's name for a glyph the built font calls `built`.
    pub fn source<'a>(&'a self, built: &'a str) -> &'a str {
        self.to_source.get(built).map_or(built, String::as_str)
    }
}
