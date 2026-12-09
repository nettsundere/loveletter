//! A path that starts with `~` names a place in the person's home folder.
//! On Unix the shell turns `~/fonts` into the full path before loveletter
//! sees it. On Windows, `cmd` and some versions of PowerShell leave the `~`
//! as it is, so loveletter turns it into the home folder there itself. It
//! does so for a word that starts with `~/` or `~\`, and for the value after
//! the `=` of `--flag=~/…`. A word that is `~` alone stays as it is: it may
//! be the text to show, not a path.

use std::ffi::OsString;
#[cfg(any(windows, test))]
use std::path::Path;

/// The command's words, with `~` turned into the home folder on Windows.
pub(crate) fn expanded(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    #[cfg(windows)]
    {
        let home = std::env::home_dir();
        args.into_iter()
            .map(|arg| expand(arg, home.as_deref()))
            .collect()
    }
    #[cfg(not(windows))]
    {
        args.into_iter().collect()
    }
}

/// `arg` with a leading `~/` or `~\`, or one after the `=` of a flag, turned
/// into `home`.
#[cfg(any(windows, test))]
fn expand(arg: OsString, home: Option<&Path>) -> OsString {
    let (Some(text), Some(home)) = (arg.to_str(), home) else {
        return arg;
    };
    let in_home = |word: &str| -> Option<String> {
        let rest = word
            .strip_prefix("~/")
            .or_else(|| word.strip_prefix("~\\"))?;
        Some(home.join(rest).display().to_string())
    };
    if let Some(path) = in_home(text) {
        return path.into();
    }
    if text.starts_with("--")
        && let Some((flag, value)) = text.split_once('=')
        && let Some(path) = in_home(value)
    {
        return format!("{flag}={path}").into();
    }
    arg
}

// Why not the CLI or the UI: the CLI turns `~` into the home folder only on
// Windows, whose tests run later in the Windows machine; here the rule runs
// on every platform.
#[cfg(test)]
mod tests {
    use super::*;

    fn expanded_word(word: &str) -> String {
        expand(word.into(), Some(Path::new("/home/ann")))
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn a_word_that_starts_in_the_home_folder_names_the_whole_path() {
        let home = Path::new("/home/ann");
        assert_eq!(
            expanded_word("~/fonts/a.ufo"),
            home.join("fonts/a.ufo").display().to_string()
        );
        assert_eq!(
            expanded_word("~\\fonts"),
            home.join("fonts").display().to_string()
        );
        assert_eq!(
            expanded_word("--out=~/sheets"),
            format!("--out={}", home.join("sheets").display())
        );
    }

    #[test]
    fn other_words_stay_as_they_are() {
        for word in ["~", "a~/b", "-~/x", "--text=~", "text ~/x", "fonts/a.ufo"] {
            assert_eq!(expanded_word(word), word);
        }
        assert_eq!(expand("~/x".into(), None), OsString::from("~/x"));
    }
}
