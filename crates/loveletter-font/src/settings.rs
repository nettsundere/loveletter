//! The person's settings: one small JSON file beside the recent list. The CLI
//! and both apps share it, so the others see a change made in one. It holds
//! the language of the apps' text, the neighbours that the editor sets each
//! font's glyphs between, the reader of a blind read, and the width of the
//! main window's vertical preview pane. The CLI itself
//! always answers in English JSON, because agents read it.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::recent::config_dir;
use crate::{Error, ErrorCode, Result};

/// A language that the apps are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
pub enum Language {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "ru")]
    Ru,
    #[serde(rename = "zh-Hans")]
    ZhHans,
}

impl Language {
    /// Every language, in the order that a picker lists them.
    pub const ALL: [Language; 3] = [Language::En, Language::Ru, Language::ZhHans];

    /// The tag that the settings file and the CLI use.
    pub fn tag(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Ru => "ru",
            Language::ZhHans => "zh-Hans",
        }
    }

    /// The language's name in itself, as a platform's language picker shows it.
    pub fn own_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::Ru => "Русский",
            Language::ZhHans => "简体中文",
        }
    }

    /// A tag as written in the settings file or on the command line.
    pub fn of_tag(tag: &str) -> Result<Language> {
        Language::ALL
            .into_iter()
            .find(|l| l.tag().eq_ignore_ascii_case(tag.trim()))
            .ok_or_else(|| {
                let known: Vec<&str> = Language::ALL.iter().map(|l| l.tag()).collect();
                Error::new(
                    ErrorCode::Validation,
                    format!("`{}` is not a language loveletter speaks", tag.trim()),
                )
                .with_hint(format!("Use one of: {}.", known.join(", ")))
            })
    }

    /// The first of a platform's preferred languages that loveletter is
    /// translated into. Tags come in every spelling that platforms use: `ru-RU`,
    /// `ru_RU.UTF-8`, `zh-Hans-CN`, `zh_CN`, `en`. Traditional Chinese is not
    /// Simplified, so `zh-Hant` and `zh-TW` are passed over rather than misread.
    pub fn first_spoken<S: AsRef<str>>(preferred: &[S]) -> Option<Language> {
        preferred
            .iter()
            .find_map(|tag| Self::of_locale(tag.as_ref()))
    }

    fn of_locale(tag: &str) -> Option<Language> {
        let tag = tag.split('.').next().unwrap_or_default().replace('_', "-");
        let mut parts = tag.split('-').map(str::to_ascii_lowercase);
        match parts.next()?.as_str() {
            "en" => Some(Language::En),
            "ru" => Some(Language::Ru),
            "zh" => {
                let rest: Vec<String> = parts.collect();
                let traditional = rest
                    .iter()
                    .any(|p| matches!(p.as_str(), "hant" | "tw" | "hk" | "mo"));
                (!traditional).then_some(Language::ZhHans)
            }
            _ => None,
        }
    }

    /// The language that the process environment names, for surfaces with no
    /// platform language service (the CLI). It reads `LC_ALL`, then
    /// `LC_MESSAGES`, then `LANG`, in the order that POSIX gives them.
    pub fn of_environment() -> Option<Language> {
        let tags: Vec<String> = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .filter(|v| !v.is_empty() && v != "C" && v != "POSIX")
            .collect();
        Self::first_spoken(&tags)
    }
}

/// Where the language in effect came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LanguageSource {
    /// The person chose it.
    Settings,
    /// The system's preferred languages named one that loveletter is
    /// translated into.
    System,
    /// Neither named a language that loveletter is translated into, so English.
    Default,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The language of the apps' text; `None` follows the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    /// The neighbours that the editor sets each font's glyphs between, as the
    /// person left them, by family name. A font with no entry gets the defaults.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub neighbours: std::collections::BTreeMap<String, NeighbourChoice>,
    /// The command that reads a sheet of a blind read (`font reading read`),
    /// as the person saved it with `settings set reader`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader: Option<String>,
    /// The width that the person dragged the main window's vertical preview
    /// pane to, in whole points (pixels on Linux). `None`: the apps fit the
    /// pane to its column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_pane_width: Option<u32>,
    /// Where the main window stood when the person last left it, as the
    /// platform writes a frame (`{{x, y}, {w, h}}` on macOS, `w x h` on
    /// Linux and Windows). `None`: the window opens at its own size and place. It lives
    /// here, not in the system's store, so a test run's window is its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_frame: Option<String>,
}

/// The neighbours that the person chose for a font: the context typed in the
/// editor (`None`: each glyph's default, see
/// [`crate::neighbours::default_context`]) and whether they are shown
/// (`None`: shown in a joined font, hidden otherwise).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeighbourChoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<bool>,
}

fn file() -> PathBuf {
    config_dir().join("settings.json")
}

impl Settings {
    /// The settings as saved. A missing or unreadable file gives the defaults:
    /// settings are a convenience, never a reason to fail.
    pub fn load() -> Self {
        std::fs::read(file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = file();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
        // The file is written beside itself and moved into place, so another
        // process (an app, a command) reads the old settings or the new ones,
        // never half a file. Half a file reads as no settings at all, and
        // the reader's next save would then write the defaults over
        // everything.
        let beside = path.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&beside, text)?;
        if let Err(e) = std::fs::rename(&beside, &path) {
            let _ = std::fs::remove_file(&beside);
            return Err(e.into());
        }
        Ok(())
    }

    /// Load, apply `f`, save: the whole edit in one call.
    pub fn update(f: impl FnOnce(&mut Settings)) -> Result<Self> {
        let mut settings = Self::load();
        f(&mut settings);
        settings.save()?;
        Ok(settings)
    }

    /// The language in effect, and why: the chosen one, else the first of the
    /// system's that loveletter is translated into, else English.
    pub fn language_in_effect(&self, system: Option<Language>) -> (Language, LanguageSource) {
        match (self.language, system) {
            (Some(chosen), _) => (chosen, LanguageSource::Settings),
            (None, Some(system)) => (system, LanguageSource::System),
            (None, None) => (Language::En, LanguageSource::Default),
        }
    }

    /// The file's path, for replies that report where a setting was written.
    pub fn path() -> PathBuf {
        file()
    }
}

// Why not the CLI or the UI: each platform spells its locales its own way, and the system
// language comes from the OS. A test on one machine sees one spelling and cannot set the other.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn locale_spellings_from_every_platform_are_read() {
        assert_eq!(Language::first_spoken(&["ru-RU"]), Some(Language::Ru));
        assert_eq!(Language::first_spoken(&["ru_RU.UTF-8"]), Some(Language::Ru));
        assert_eq!(
            Language::first_spoken(&["zh-Hans-CN"]),
            Some(Language::ZhHans)
        );
        assert_eq!(
            Language::first_spoken(&["zh_CN.UTF-8"]),
            Some(Language::ZhHans)
        );
        assert_eq!(Language::first_spoken(&["en-GB"]), Some(Language::En));
        // Traditional Chinese and unknown languages are passed over for the
        // next preference, not misread.
        assert_eq!(
            Language::first_spoken(&["zh-Hant-TW", "de-DE", "ru"]),
            Some(Language::Ru)
        );
        assert_eq!(Language::first_spoken(&["fr", "de"]), None);
    }

    #[test]
    fn tags_round_trip_and_an_unknown_one_lists_the_known() {
        for l in Language::ALL {
            assert_eq!(Language::of_tag(l.tag()).unwrap(), l);
        }
        assert_eq!(Language::of_tag("ZH-hans").unwrap(), Language::ZhHans);
        let e = Language::of_tag("de").unwrap_err();
        assert!(
            e.hint.as_deref().unwrap().contains("en, ru, zh-Hans"),
            "{e:?}"
        );
    }

    #[test]
    fn the_chosen_language_wins_then_the_system_then_english() {
        let chosen = Settings {
            language: Some(Language::Ru),
            ..Settings::default()
        };
        assert_eq!(
            chosen.language_in_effect(Some(Language::ZhHans)),
            (Language::Ru, LanguageSource::Settings)
        );
        let follow = Settings::default();
        assert_eq!(
            follow.language_in_effect(Some(Language::ZhHans)),
            (Language::ZhHans, LanguageSource::System)
        );
        assert_eq!(
            follow.language_in_effect(None),
            (Language::En, LanguageSource::Default)
        );
    }
}
