//! Reading with Tesseract, the recogniser that a Linux desktop has. Its word
//! boxes come from the `tsv` output. On a spaced alphabet sheet, each letter
//! reads as a word. `font import-glyphs` splits anything longer into letters
//! itself, from the ink.

use std::process::Command;

use crate::{Line, Reading};

pub fn read(path: &str, languages: Option<&str>) -> Result<Reading, String> {
    let languages = tesseract_languages(languages.unwrap_or("ru-RU,en-US"));
    let out = Command::new("tesseract")
        .arg(path)
        .arg("stdout")
        .args(["--psm", "6", "-l", &languages, "tsv"])
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                "Tesseract is not installed: `apt install tesseract-ocr tesseract-ocr-rus \
                 tesseract-ocr-chi-sim tesseract-ocr-jpn tesseract-ocr-kor`"
                    .to_string()
            }
            _ => format!("cannot run tesseract: {e}"),
        })?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        if let Some(missing) = missing_language(&why) {
            return Err(format!(
                "Tesseract has no data for the language `{missing}`: `apt install {}`",
                package_of(&missing)
            ));
        }
        return Err(if why.is_empty() {
            "tesseract could not read the picture".to_string()
        } else {
            why
        });
    }
    Ok(parse_tsv(&String::from_utf8_lossy(&out.stdout)))
}

/// Tesseract loads its language data on every run and compiles nothing, so
/// there is nothing to prepare: `--warm` only makes sure it runs.
pub fn warm(_languages: Option<&str>) -> Result<(), String> {
    let out = Command::new("tesseract")
        .arg("--version")
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                "Tesseract is not installed: `apt install tesseract-ocr tesseract-ocr-rus \
                 tesseract-ocr-chi-sim tesseract-ocr-jpn tesseract-ocr-kor`"
                    .to_string()
            }
            _ => format!("cannot run tesseract: {e}"),
        })?;
    if out.status.success() {
        Ok(())
    } else {
        Err("tesseract is installed but does not run".to_string())
    }
}

/// The page's size and one box per word, from Tesseract's tab-separated
/// output. The output has a header row, then one row per unit. The level
/// column tells whether the row is the page (1) or a word (5).
fn parse_tsv(text: &str) -> Reading {
    let mut reading = Reading {
        width: 0,
        height: 0,
        lines: Vec::new(),
    };
    for row in text.lines().skip(1) {
        let cells: Vec<&str> = row.split('\t').collect();
        if cells.len() < 12 {
            continue;
        }
        let number = |i: usize| cells[i].trim().parse::<f64>().ok();
        let (Some(level), Some(left), Some(top), Some(width), Some(height)) =
            (number(0), number(6), number(7), number(8), number(9))
        else {
            continue;
        };
        let word = cells[11].trim();
        match level as usize {
            1 => {
                reading.width = width as usize;
                reading.height = height as usize;
            }
            5 if !word.is_empty() => reading.lines.push(Line {
                text: word.to_owned(),
                bounds: [left, top, width, height],
            }),
            _ => {}
        }
    }
    reading
}

/// The language that Tesseract could not load, read from its message: `Failed
/// loading language 'chi_sim'`.
fn missing_language(said: &str) -> Option<String> {
    let rest = said.split("Failed loading language '").nth(1)?;
    Some(rest.split('\'').next()?.to_owned())
}

/// The Debian and Ubuntu package that installs a Tesseract language:
/// `chi_sim` is `tesseract-ocr-chi-sim`.
fn package_of(language: &str) -> String {
    format!(
        "tesseract-ocr-{}",
        language.replace('_', "-").to_ascii_lowercase()
    )
}

/// Tesseract's own names for languages: `ru-RU,en-US` is `rus+eng`, and each
/// installed language is a `traineddata` file named after it.
fn tesseract_languages(wanted: &str) -> String {
    let named: Vec<String> = wanted
        .split(',')
        .map(|tag| {
            let tag = tag.trim();
            let code = tag.split('-').next().unwrap_or("").to_ascii_lowercase();
            // Chinese is two languages to Tesseract: the simplified and the
            // traditional characters.
            let traditional = tag
                .split('-')
                .skip(1)
                .any(|sub| matches!(sub.to_ascii_lowercase().as_str(), "hant" | "tw" | "hk"));
            if code == "zh" && traditional {
                return "chi_tra".to_string();
            }
            match code.as_str() {
                "ru" => "rus",
                "en" => "eng",
                "uk" => "ukr",
                "be" => "bel",
                "bg" => "bul",
                "sr" => "srp",
                "mk" => "mkd",
                "el" => "ell",
                "de" => "deu",
                "fr" => "fra",
                "es" => "spa",
                "it" => "ita",
                "pt" => "por",
                "nl" => "nld",
                "pl" => "pol",
                "cs" => "ces",
                "tr" => "tur",
                "ar" => "ara",
                "he" => "heb",
                "fa" => "fas",
                "hi" => "hin",
                "th" => "tha",
                "vi" => "vie",
                "ja" => "jpn",
                "ko" => "kor",
                "zh" => "chi_sim",
                other => other,
            }
            .to_string()
        })
        .collect();
    named.join("+")
}

// Why not the CLI or the UI: a CLI test reads through the Tesseract and the language packs that
// the machine has, and cannot take a pack away. These tests hand in Tesseract's words by hand.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_language_tag_becomes_the_name_tesseract_knows() {
        assert_eq!(tesseract_languages("ru-RU,en-US"), "rus+eng");
        assert_eq!(tesseract_languages("uk"), "ukr");
        assert_eq!(tesseract_languages("zh-Hans,en-US"), "chi_sim+eng");
        assert_eq!(tesseract_languages("zh-Hant"), "chi_tra");
        assert_eq!(tesseract_languages("ja-JP"), "jpn");
        // North Korean and South Korean are one Tesseract language: kor.
        assert_eq!(tesseract_languages("ko-KP"), "kor");
    }

    #[test]
    fn a_language_tesseract_lacks_is_named_with_its_package() {
        let said = "Error opening data file /usr/share/tesseract-ocr/5/tessdata/chi_sim.traineddata\n\
                    Failed loading language 'chi_sim'\nTesseract couldn't load any languages!";
        let missing = missing_language(said).unwrap();
        assert_eq!(missing, "chi_sim");
        assert_eq!(package_of(&missing), "tesseract-ocr-chi-sim");
    }

    #[test]
    fn the_page_row_gives_the_size_and_word_rows_give_the_letters() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   1\t1\t0\t0\t0\t0\t0\t0\t536\t807\t-1\t\n\
                   5\t1\t1\t1\t1\t1\t150\t172\t42\t50\t96\tА\n\
                   5\t1\t1\t1\t1\t2\t211\t172\t40\t50\t95\tБ\n";
        let reading = parse_tsv(tsv);
        assert_eq!((reading.width, reading.height), (536, 807));
        assert_eq!(reading.lines.len(), 2);
        assert_eq!(reading.lines[0].text, "А");
        assert_eq!(reading.lines[0].bounds, [150.0, 172.0, 42.0, 50.0]);
    }
}
