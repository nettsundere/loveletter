use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// What kind of typeface this is. It chooses presets and steers suggestions.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Classification {
    #[serde(default)]
    pub category: Category,
    #[serde(default)]
    pub class: Option<VoxClass>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Serif,
    #[default]
    SansSerif,
    Slab,
    Script,
    Display,
    Monospace,
}

/// Vox-ATypI classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VoxClass {
    Humanist,
    Garalde,
    Transitional,
    Didone,
    Slab,
    Grotesque,
    NeoGrotesque,
    Geometric,
    HumanistSans,
    Glyphic,
    Script,
    Graphic,
    Blackletter,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Serif,
        Category::SansSerif,
        Category::Slab,
        Category::Script,
        Category::Display,
        Category::Monospace,
    ];

    /// The spelling that the JSON and the CLI use: `sans_serif`.
    pub fn name(self) -> &'static str {
        match self {
            Category::Serif => "serif",
            Category::SansSerif => "sans_serif",
            Category::Slab => "slab",
            Category::Script => "script",
            Category::Display => "display",
            Category::Monospace => "monospace",
        }
    }

    /// Reads a category the way a person writes it: `sans-serif`, `Sans Serif`
    /// and `sans_serif` are one category. An unknown word is refused, and the
    /// error names the nearest known spelling.
    pub fn parse(s: &str) -> Result<Self> {
        let names: Vec<&str> = Self::ALL.iter().map(|c| c.name()).collect();
        parse_named(s, &names)
            .map(|i| Self::ALL[i])
            .map_err(|near| refusal(s, "`{}` is not a known category", near, &names))
    }
}

impl VoxClass {
    pub const ALL: [VoxClass; 13] = [
        VoxClass::Humanist,
        VoxClass::Garalde,
        VoxClass::Transitional,
        VoxClass::Didone,
        VoxClass::Slab,
        VoxClass::Grotesque,
        VoxClass::NeoGrotesque,
        VoxClass::Geometric,
        VoxClass::HumanistSans,
        VoxClass::Glyphic,
        VoxClass::Script,
        VoxClass::Graphic,
        VoxClass::Blackletter,
    ];

    /// The spelling that the JSON and the CLI use: `neo_grotesque`.
    pub fn name(self) -> &'static str {
        match self {
            VoxClass::Humanist => "humanist",
            VoxClass::Garalde => "garalde",
            VoxClass::Transitional => "transitional",
            VoxClass::Didone => "didone",
            VoxClass::Slab => "slab",
            VoxClass::Grotesque => "grotesque",
            VoxClass::NeoGrotesque => "neo_grotesque",
            VoxClass::Geometric => "geometric",
            VoxClass::HumanistSans => "humanist_sans",
            VoxClass::Glyphic => "glyphic",
            VoxClass::Script => "script",
            VoxClass::Graphic => "graphic",
            VoxClass::Blackletter => "blackletter",
        }
    }

    /// Reads a Vox class the way a person writes it: `neo-grotesque`,
    /// `Neo Grotesque` and `neo_grotesque` are one class. An unknown word is
    /// refused, and the error names the nearest known spelling.
    pub fn parse(s: &str) -> Result<Self> {
        let names: Vec<&str> = Self::ALL.iter().map(|c| c.name()).collect();
        parse_named(s, &names)
            .map(|i| Self::ALL[i])
            .map_err(|near| refusal(s, "`{}` is not a known Vox class", near, &names))
    }
}

/// Folds case, treats hyphens and spaces as underscores, and then finds the
/// name. On a miss, it returns the index of the nearest name by edit distance.
fn parse_named(s: &str, names: &[&str]) -> std::result::Result<usize, usize> {
    let folded: String = s
        .trim()
        .chars()
        .map(|c| match c {
            '-' | ' ' => '_',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    if let Some(i) = names.iter().position(|n| *n == folded) {
        return Ok(i);
    }
    // Words written together (`neogrotesque`) are the same word.
    let squeezed = folded.replace('_', "");
    if let Some(i) = names.iter().position(|n| n.replace('_', "") == squeezed) {
        return Ok(i);
    }
    let nearest = names
        .iter()
        .enumerate()
        .min_by_key(|(_, n)| edit_distance(&folded, n))
        .map_or(0, |(i, _)| i);
    Err(nearest)
}

fn refusal(s: &str, template: &str, near: usize, names: &[&str]) -> Error {
    Error::new(ErrorCode::Validation, template.replacen("{}", s, 1))
        .with_hint(format!("Did you mean `{}`?", names[near]))
        .with_detail("known", names.to_vec())
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(ca != *cb))
                .min(row[j] + 1)
                .min(above + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}
