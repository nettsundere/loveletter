//! Alternates: a glyph that stands in for another under a named OpenType
//! feature. `U.salt` is the stylistic alternate of `U`, `F.swsh` its swash,
//! `r.init` the form that `r` takes at the start of a word. The glyph records
//! which glyph it is an alternate of and under which feature, the same way a
//! ligature records what it replaces. The feature code, the layout and the
//! apps all read that one record.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// The feature that an alternate ships in. Each feature is one switch in a
/// text engine:
///
/// - a stylistic alternate (`salt`);
/// - one of twenty stylistic sets (`ss01`–`ss20`);
/// - swashes (`swsh`);
/// - the form at the start (`init`) or the end (`fina`) of a word;
/// - the form beside capitals (`case`);
/// - the forms of figures (`zero`, `numr`, `dnom`, `sups`, `subs`, `tnum`,
///   `pnum`);
/// - small capitals (`smcp`, `c2sc`);
/// - a language's own forms (`locl`);
/// - the forms that vertical text takes (`vert`: a bracket turned, a full
///   stop moved to the top right of its cell).
///
/// Two features are rules over other alternates rather than alternates of
/// their own. `frac` sets a fraction from the numerators and denominators,
/// and `ordn` raises the letters after a figure to their superiors. No glyph
/// is an alternate under them, but they are switched on like the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AlternateFeature {
    /// A language's own form of a letter (Bulgarian, Serbian, Turkish). It is
    /// on wherever text is tagged with the language.
    Locl,
    Numr,
    Dnom,
    /// Fractions: a rule over `numr`, `dnom` and the fraction slash.
    Frac,
    Sups,
    Subs,
    /// Ordinals: a rule over the superior letters.
    Ordn,
    Smcp,
    C2sc,
    Case,
    Zero,
    Tnum,
    Pnum,
    Salt,
    /// One of the twenty stylistic sets, `ss01` to `ss20`.
    Set(u8),
    Swsh,
    Init,
    Fina,
    /// The form that a glyph takes in vertical text. It is on wherever a text
    /// engine sets a column (`font vertical on` derives these forms).
    Vert,
}

/// The order in which alternates apply, which is also the order in which
/// their lookups are written:
///
/// - a language's forms first;
/// - then the figure forms and small capitals;
/// - then the styles (`salt`, the sets, `swsh`);
/// - then the forms that depend on the word around them;
/// - last the vertical forms, which a text engine switches on for a column.
///
/// The layout and the compiled font follow the same list.
pub fn feature_order() -> Vec<AlternateFeature> {
    use AlternateFeature::*;
    let mut all = vec![
        Locl, Numr, Dnom, Frac, Sups, Subs, Ordn, Smcp, C2sc, Case, Zero, Tnum, Pnum, Salt,
    ];
    all.extend((1..=20).map(Set));
    all.extend([Swsh, Init, Fina, Vert]);
    all
}

impl AlternateFeature {
    /// The four-letter OpenType tag.
    pub fn tag(self) -> String {
        use AlternateFeature::*;
        match self {
            Set(n) => return format!("ss{n:02}"),
            Locl => "locl",
            Numr => "numr",
            Dnom => "dnom",
            Frac => "frac",
            Sups => "sups",
            Subs => "subs",
            Ordn => "ordn",
            Smcp => "smcp",
            C2sc => "c2sc",
            Case => "case",
            Zero => "zero",
            Tnum => "tnum",
            Pnum => "pnum",
            Salt => "salt",
            Swsh => "swsh",
            Init => "init",
            Fina => "fina",
            Vert => "vert",
        }
        .into()
    }

    /// The feature that a tag names: `salt`, `ss01`…`ss20`, `swsh`, `init`,
    /// `fina`, `case` or `vert`.
    pub fn parse(tag: &str) -> Result<AlternateFeature> {
        let tag = tag.trim();
        let feature = match feature_order().into_iter().find(|f| f.tag() == tag) {
            Some(f) => Some(f),
            None => tag
                .strip_prefix("ss")
                .filter(|n| n.len() == 2)
                .and_then(|n| n.parse::<u8>().ok())
                .filter(|n| (1..=20).contains(n))
                .map(AlternateFeature::Set),
        };
        feature.ok_or_else(|| {
            Error::new(
                ErrorCode::Validation,
                format!("`{tag}` is not a feature an alternate can ship in"),
            )
            .with_detail("feature", tag)
            .with_hint("Use salt, ss01 to ss20, swsh, init, fina, case, zero, numr, dnom, frac, sups, subs, ordn, tnum, pnum, smcp, c2sc, locl or vert.")
        })
    }

    /// Whether the feature is a rule over other alternates (`frac`,
    /// `ordn`), so no glyph is an alternate under it.
    pub fn is_rule(self) -> bool {
        matches!(self, AlternateFeature::Frac | AlternateFeature::Ordn)
    }

    /// Whether the alternate replaces its glyph only at one end of a word
    /// (`init`, `fina`) rather than wherever the feature is on.
    pub fn is_contextual(self) -> bool {
        matches!(self, AlternateFeature::Init | AlternateFeature::Fina)
    }

    /// Whether the feature is a stylistic set, which may carry a name of
    /// its own for the menus of the apps that use the font.
    pub fn is_set(self) -> bool {
        matches!(self, AlternateFeature::Set(_))
    }

    /// The name that a person sees for the feature when the font gives none,
    /// in the words that a type menu uses.
    pub fn plain_name(self) -> String {
        use AlternateFeature::*;
        match self {
            Set(n) => return format!("Stylistic set {n}"),
            Locl => "Language forms",
            Numr => "Numerators",
            Dnom => "Denominators",
            Frac => "Fractions",
            Sups => "Superscript",
            Subs => "Subscript",
            Ordn => "Ordinals",
            Smcp => "Small capitals",
            C2sc => "Capitals to small capitals",
            Case => "Case-sensitive forms",
            Zero => "Slashed zero",
            Tnum => "Tabular figures",
            Pnum => "Proportional figures",
            Salt => "Stylistic alternates",
            Swsh => "Swashes",
            Init => "Word-initial forms",
            Fina => "Word-final forms",
            Vert => "Vertical forms",
        }
        .into()
    }
}

impl fmt::Display for AlternateFeature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.tag())
    }
}

impl Serialize for AlternateFeature {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.tag())
    }
}

impl<'de> Deserialize<'de> for AlternateFeature {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let tag = String::deserialize(d)?;
        AlternateFeature::parse(&tag).map_err(|e| serde::de::Error::custom(e.message))
    }
}

impl JsonSchema for AlternateFeature {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "AlternateFeature".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "The OpenType feature an alternate ships in: salt, ss01 to ss20, swsh, init, fina, case, zero, numr, dnom, sups, subs, tnum, pnum, smcp, c2sc, locl or vert; frac and ordn are rules over them, switched on but carried by no glyph.",
            "pattern": "^(salt|swsh|case|init|fina|zero|numr|dnom|frac|sups|subs|ordn|tnum|pnum|smcp|c2sc|locl|vert|ss(0[1-9]|1[0-9]|20))$"
        })
    }
}

/// What a glyph is an alternate of, and under which feature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Alternate {
    /// The glyph this one stands in for.
    pub of: String,
    /// The feature that switches it in.
    pub feature: AlternateFeature,
    /// For `locl`, the OpenType language whose text uses the alternate
    /// (`JAN`, `BGR`, `TRK`); [`parse_language`] reads the BCP 47 spelling
    /// too. `None` for every other feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// One language whose own forms `locl` carries. It holds:
///
/// - the OpenType language tag that the font registers the forms under;
/// - the BCP 47 tag that a person (and a text engine) uses for the language;
/// - the OpenType script that its text is written in;
/// - its name in English.
///
/// A form is stored under the OpenType tag. Every surface accepts either
/// spelling ([`parse_language`]) and shows both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locale {
    /// The OpenType language tag: `JAN`, `BGR`.
    pub tag: &'static str,
    /// The BCP 47 tag: `ja`, `zh-Hant`, `bg`.
    pub bcp47: &'static str,
    /// The OpenType scripts that the language's forms are registered under.
    /// The script that its text is written in comes first (`hani`, `cyrl`,
    /// `latn`). Then comes the script that a text engine files the language
    /// itself under, when that differs. Core Text looks Japanese up under
    /// `kana` and Korean under `hang`, whatever the characters are. For
    /// neither language does it find an entry under `hani` alone. HarfBuzz
    /// goes by the characters and finds `hani`. Both engines must find the
    /// forms.
    pub scripts: &'static [&'static str],
    /// The language's name in English, for the CLI; the apps translate it.
    pub name: &'static str,
}

/// Every language that `locl` carries here, in the order in which the lists
/// show them: the Han languages, whose regional forms differ most, then
/// Cyrillic, then Latin, then Arabic (Persian and Urdu digits) and Devanagari
/// (Marathi, registered under both of the script's tags).
///
/// Han text with no language set gets the base glyphs. So a Simplified
/// Chinese design draws the bases, and the Japanese, Traditional and Korean
/// glyphs are its forms. A design that puts Japanese first does the reverse,
/// with `zh-Hans` as a form.
const LOCALES: &[Locale] = &[
    Locale {
        tag: "JAN",
        bcp47: "ja",
        scripts: &["hani", "kana"],
        name: "Japanese",
    },
    Locale {
        tag: "ZHS",
        bcp47: "zh-Hans",
        scripts: &["hani"],
        name: "Simplified Chinese",
    },
    Locale {
        tag: "ZHT",
        bcp47: "zh-Hant",
        scripts: &["hani"],
        name: "Traditional Chinese",
    },
    Locale {
        tag: "ZHH",
        bcp47: "zh-HK",
        scripts: &["hani"],
        name: "Hong Kong Chinese",
    },
    Locale {
        tag: "KOR",
        bcp47: "ko",
        scripts: &["hani", "hang"],
        name: "Korean",
    },
    // OpenType registers one Korean language (`KOR`). So a North Korean form
    // goes under a tag of the project's own (`KPN`), and text tagged `ko-KP`
    // uses it. The jamo are the same, so this is a locale flag, not new
    // letters.
    Locale {
        tag: "KPN",
        bcp47: "ko-KP",
        scripts: &["hani", "hang"],
        name: "North Korean",
    },
    Locale {
        tag: "BGR",
        bcp47: "bg",
        scripts: &["cyrl"],
        name: "Bulgarian",
    },
    Locale {
        tag: "SRB",
        bcp47: "sr",
        scripts: &["cyrl"],
        name: "Serbian",
    },
    Locale {
        tag: "MKD",
        bcp47: "mk",
        scripts: &["cyrl"],
        name: "Macedonian",
    },
    Locale {
        tag: "RUS",
        bcp47: "ru",
        scripts: &["cyrl"],
        name: "Russian",
    },
    Locale {
        tag: "UKR",
        bcp47: "uk",
        scripts: &["cyrl"],
        name: "Ukrainian",
    },
    Locale {
        tag: "BEL",
        bcp47: "be",
        scripts: &["cyrl"],
        name: "Belarusian",
    },
    Locale {
        tag: "TRK",
        bcp47: "tr",
        scripts: &["latn"],
        name: "Turkish",
    },
    Locale {
        tag: "AZE",
        bcp47: "az",
        scripts: &["latn"],
        name: "Azerbaijani",
    },
    Locale {
        tag: "CRT",
        bcp47: "crh",
        scripts: &["latn"],
        name: "Crimean Tatar",
    },
    Locale {
        tag: "KAZ",
        bcp47: "kk",
        scripts: &["latn"],
        name: "Kazakh",
    },
    Locale {
        tag: "TAT",
        bcp47: "tt",
        scripts: &["latn"],
        name: "Tatar",
    },
    Locale {
        tag: "ROM",
        bcp47: "ro",
        scripts: &["latn"],
        name: "Romanian",
    },
    Locale {
        tag: "MOL",
        bcp47: "mo",
        scripts: &["latn"],
        name: "Moldavian",
    },
    Locale {
        tag: "CAT",
        bcp47: "ca",
        scripts: &["latn"],
        name: "Catalan",
    },
    Locale {
        tag: "NLD",
        bcp47: "nl",
        scripts: &["latn"],
        name: "Dutch",
    },
    Locale {
        tag: "PLK",
        bcp47: "pl",
        scripts: &["latn"],
        name: "Polish",
    },
    Locale {
        tag: "FAR",
        bcp47: "fa",
        scripts: &["arab"],
        name: "Persian",
    },
    Locale {
        tag: "URD",
        bcp47: "ur",
        scripts: &["arab"],
        name: "Urdu",
    },
    Locale {
        tag: "MAR",
        bcp47: "mr",
        scripts: &["dev2", "deva"],
        name: "Marathi",
    },
];

impl Locale {
    /// The OpenType script that the language's text is written in: `hani`,
    /// `cyrl`, `latn`.
    pub fn script(&self) -> &'static str {
        self.scripts[0]
    }
}

/// Every language that `locl` carries here, in the order in which the lists
/// show them.
pub fn locales() -> &'static [Locale] {
    LOCALES
}

/// The language that an OpenType tag names (`JAN`, `BGR`), or `None` for a
/// tag that this list does not know.
pub fn locale(language: &str) -> Option<&'static Locale> {
    LOCALES.iter().find(|l| l.tag == language)
}

/// The OpenType language tag that a person typed, in either spelling: the
/// tag itself (`JAN`) or the BCP 47 tag (`ja`, `zh-Hant`). Case does not
/// matter. Any other word is refused, and the error lists every language. So
/// a typo never becomes a language that the font registers nothing under.
pub fn parse_language(text: &str) -> Result<&'static str> {
    let typed = text.trim();
    LOCALES
        .iter()
        .find(|l| l.tag.eq_ignore_ascii_case(typed) || l.bcp47.eq_ignore_ascii_case(typed))
        .map(|l| l.tag)
        .ok_or_else(|| unknown_language(typed))
}

fn unknown_language(language: &str) -> Error {
    let known: Vec<String> = LOCALES
        .iter()
        .map(|l| format!("{} ({})", l.bcp47, l.tag))
        .collect();
    Error::new(
        ErrorCode::Validation,
        format!("`{language}` is not a language whose forms `locl` carries here"),
    )
    .with_detail("language", language)
    .with_detail(
        "languages",
        LOCALES
            .iter()
            .map(|l| l.bcp47)
            .collect::<Vec<_>>()
            .join(","),
    )
    .with_hint(format!(
        "Use a language tag, BCP 47 or OpenType: {}.",
        known.join(", ")
    ))
}

/// The script that a language's text is written in, for the OpenType
/// languages whose own forms `locl` carries:
///
/// - `hani` for Japanese, Simplified, Traditional and Hong Kong Chinese and
///   Korean;
/// - `cyrl` for Bulgarian, Serbian, Macedonian, Russian, Ukrainian,
///   Belarusian;
/// - `latn` for Turkish, Azeri, Crimean Tatar, Kazakh (Latin), Tatar,
///   Romanian, Moldavian, Catalan, Dutch, Polish;
/// - `arab` for Persian and Urdu;
/// - `dev2` for Marathi.
///
/// `None` for a tag that this list does not know.
pub fn language_script(language: &str) -> Option<&'static str> {
    locale(language).map(Locale::script)
}

/// Every OpenType script that a language's forms are registered under. The
/// script that its text is written in comes first: `hani` and `kana` for
/// Japanese, `hani` and `hang` for Korean, and one script for every other
/// language (see [`Locale::scripts`]). `None` for a tag that this list does
/// not know.
pub fn language_scripts(language: &str) -> Option<&'static [&'static str]> {
    locale(language).map(|l| l.scripts)
}

/// The BCP 47 tag of an OpenType language (`ja` for `JAN`). A text engine is
/// given this tag, and a person reads it. `None` for a tag that this list
/// does not know.
pub fn language_bcp47(language: &str) -> Option<&'static str> {
    locale(language).map(|l| l.bcp47)
}

/// The English name of an OpenType language (`Japanese` for `JAN`).
pub fn language_name(language: &str) -> Option<&'static str> {
    locale(language).map(|l| l.name)
}

/// Check an OpenType language tag for `locl`, as a form stores it.
pub fn validate_language(language: &str) -> Result<()> {
    if locale(language).is_none() {
        return Err(unknown_language(language));
    }
    Ok(())
}
