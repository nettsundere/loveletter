//! Reading with Windows.Media.Ocr, the text recogniser that Windows
//! provides.
//!
//! Windows reads in one language at a time, with the recognisers that the
//! person added along with their languages. So loveletter-ocr reads in the
//! first language of the list that Windows has a recogniser for: `ru-RU`
//! reads with the Russian recogniser, `zh-Hans` with the one for simplified
//! Chinese. When Windows has none of them, the reading fails and the reason
//! says how to add one.
//!
//! Windows gives each line as its words, each word with its box. A line's
//! box is the box around its words. Windows puts a space between any two
//! words, also between two Chinese or Japanese characters, which those
//! scripts write without spaces. So loveletter-ocr joins such characters
//! without a space, as Apple Vision reads them.

#[cfg(windows)]
use windows::Foundation::Rect;
#[cfg(windows)]
use windows::Globalization::Language;
#[cfg(windows)]
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode, SoftwareBitmap,
};
#[cfg(windows)]
use windows::Media::Ocr::OcrEngine;
#[cfg(windows)]
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
#[cfg(windows)]
use windows::core::HSTRING;

use crate::Line;
#[cfg(windows)]
use crate::Reading;

/// The languages to read in when none are named, as on the other platforms.
#[cfg(windows)]
const DEFAULT_LANGUAGES: &str = "ru-RU,en-US";

#[cfg(windows)]
pub fn read(path: &str, languages: Option<&str>) -> Result<Reading, String> {
    let bytes = std::fs::read(path).map_err(|_| "the file could not be read".to_string())?;
    read_bytes(&bytes, languages)
}

/// A word set in a plain printed hand on white paper, the picture that
/// `--warm` reads on a Mac. Windows compiles nothing, but reading it loads
/// the recogniser and proves that the whole path works.
#[cfg(windows)]
const WARM_PICTURE: &[u8] = include_bytes!("warm.png");

/// Prepare the recogniser: read [`WARM_PICTURE`] in `languages`, as a
/// reading would, and discard the result.
#[cfg(windows)]
pub fn warm(languages: Option<&str>) -> Result<(), String> {
    read_bytes(WARM_PICTURE, languages).map(|_| ())
}

/// The languages of `asked` that a recogniser on this machine reads. `None`
/// when Windows cannot say: the caller then gives no answer, so that no
/// guess is kept as one.
#[cfg(windows)]
pub fn can_read(asked: Vec<String>) -> Option<Vec<String>> {
    let available = available_languages().ok()?;
    Some(
        asked
            .into_iter()
            .filter(|tag| recogniser_for(tag, &available).is_some())
            .collect(),
    )
}

/// The language tags of the recognisers on this machine: `en-US`, `ru`,
/// `zh-Hans-CN`.
#[cfg(windows)]
fn available_languages() -> windows::core::Result<Vec<String>> {
    Ok(OcrEngine::AvailableRecognizerLanguages()?
        .into_iter()
        .filter_map(|language| language.LanguageTag().ok())
        .map(|tag| tag.to_string_lossy())
        .collect())
}

/// The recogniser for the first language of `languages` that this machine
/// reads.
#[cfg(windows)]
fn engine(languages: Option<&str>) -> Result<OcrEngine, String> {
    let wanted = languages.unwrap_or(DEFAULT_LANGUAGES);
    let available = available_languages().map_err(|e| {
        format!(
            "Windows did not say which languages its text recogniser reads: {}",
            e.message()
        )
    })?;
    let tag = wanted
        .split(',')
        .map(str::trim)
        .find_map(|tag| recogniser_for(tag, &available))
        .ok_or_else(|| no_recogniser_for(wanted, &available))?;
    Language::CreateLanguage(&HSTRING::from(tag))
        .and_then(|language| OcrEngine::TryCreateFromLanguage(&language))
        .map_err(|_| no_recogniser_for(wanted, &available))
}

#[cfg(windows)]
fn read_bytes(bytes: &[u8], languages: Option<&str>) -> Result<Reading, String> {
    let engine = engine(languages)?;
    let decoder =
        decoder(bytes).map_err(|_| "this is not an image the system can read".to_string())?;
    let not_read =
        |e: windows::core::Error| format!("Windows could not read the picture: {}", e.message());
    let width = decoder.PixelWidth().map_err(not_read)?;
    let height = decoder.PixelHeight().map_err(not_read)?;
    // The recogniser refuses a picture larger than its limit on either
    // side, so a larger picture is read at a smaller scale, and the boxes
    // are scaled back to the picture's own pixels.
    let largest = OcrEngine::MaxImageDimension().map_err(not_read)?;
    let scale = (f64::from(largest) / f64::from(width.max(height).max(1))).min(1.0);
    let bitmap = bitmap(&decoder, width, height, scale).map_err(not_read)?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .and_then(|reading| reading.join())
        .map_err(not_read)?;
    let mut lines = Vec::new();
    for line in result.Lines().map_err(not_read)? {
        let mut words = Vec::new();
        for word in line.Words().map_err(not_read)? {
            let text = word.Text().map_err(not_read)?.to_string_lossy();
            let rect: Rect = word.BoundingRect().map_err(not_read)?;
            let bounds = [rect.X, rect.Y, rect.Width, rect.Height].map(|v| f64::from(v) / scale);
            words.push((text, bounds));
        }
        lines.extend(line_of(&words));
    }
    // Reading order: top to bottom, then left to right.
    lines.sort_by(|a, b| {
        a.bounds[1]
            .total_cmp(&b.bounds[1])
            .then(a.bounds[0].total_cmp(&b.bounds[0]))
    });
    Ok(Reading {
        width: width as usize,
        height: height as usize,
        lines,
    })
}

/// A decoder for the picture in `bytes`: PNG, JPEG, BMP, GIF or TIFF.
#[cfg(windows)]
fn decoder(bytes: &[u8]) -> windows::core::Result<BitmapDecoder> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    // The stream stays open when the writer goes.
    writer.DetachStream()?;
    stream.Seek(0)?;
    BitmapDecoder::CreateAsync(&stream)?.join()
}

/// The picture's pixels at `scale`, in the order in which the file stores
/// them. Apple Vision and the code that cuts the letters out read the
/// pixels as stored too, without turning the picture as its EXIF tag asks.
#[cfg(windows)]
fn bitmap(
    decoder: &BitmapDecoder,
    width: u32,
    height: u32,
    scale: f64,
) -> windows::core::Result<SoftwareBitmap> {
    let transform = BitmapTransform::new()?;
    if scale < 1.0 {
        let scaled = |side: u32| ((f64::from(side) * scale).floor() as u32).max(1);
        transform.SetScaledWidth(scaled(width))?;
        transform.SetScaledHeight(scaled(height))?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    }
    decoder
        .GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()
}

/// Why nothing was read: Windows has no recogniser for any of `wanted`.
/// The reason says how to add one, and which ones this machine has.
fn no_recogniser_for(wanted: &str, available: &[String]) -> String {
    let wanted: Vec<&str> = wanted
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .collect();
    let has = if available.is_empty() {
        "none".to_owned()
    } else {
        available.join(", ")
    };
    format!(
        "Windows has no text recogniser for {}. Add one in Settings, Time & language, \
         Language & region: add the language, or add optical character recognition in its \
         options. In PowerShell as administrator, `Get-WindowsCapability -Online -Name \
         Language.OCR*` lists the recognisers, and `Add-WindowsCapability -Online -Name <name>` \
         adds one. The recognisers on this machine: {has}.",
        wanted.join(" or ")
    )
}

/// The recogniser language among `available` (the tags that Windows names)
/// that reads text in `asked` (a BCP 47 tag): the same tag, else the same
/// language in the same script. Any Korean tag reads as Korean (`ko-KP` with
/// `ko-KR`), as Vision reads it. Chinese is two scripts to a recogniser, so
/// `zh-Hant` and `zh-TW` read only with a recogniser for traditional
/// characters.
pub(crate) fn recogniser_for<'a>(asked: &str, available: &'a [String]) -> Option<&'a str> {
    let asked = asked.trim();
    if asked.is_empty() {
        return None;
    }
    let (language, script) = language_and_script(asked);
    available
        .iter()
        .find(|tag| tag.eq_ignore_ascii_case(asked))
        .or_else(|| {
            available.iter().find(|tag| {
                let (other, other_script) = language_and_script(tag);
                other == language
                    && (script.is_none() || other_script.is_none() || script == other_script)
            })
        })
        .map(String::as_str)
}

/// The language subtag of `tag` in lower case, and its script: the script
/// subtag when the tag names one, and for Chinese the script that its region
/// writes (traditional in Taiwan, Hong Kong and Macao, simplified elsewhere).
fn language_and_script(tag: &str) -> (String, Option<String>) {
    let mut parts = tag.split(['-', '_']).map(str::to_ascii_lowercase);
    let language = parts.next().unwrap_or_default();
    let rest: Vec<String> = parts.collect();
    let named = rest
        .iter()
        .find(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_alphabetic()))
        .cloned();
    let script = named.or_else(|| {
        (language == "zh").then(|| {
            let traditional = rest
                .iter()
                .any(|part| matches!(part.as_str(), "tw" | "hk" | "mo"));
            if traditional { "hant" } else { "hans" }.to_owned()
        })
    });
    (language, script)
}

/// One line of `words`, each with its box: the words joined by a space, but
/// two neighbours both written without spaces (Chinese, Japanese, Thai)
/// joined without one, and the box around them all. `None` for a line
/// without words.
pub(crate) fn line_of(words: &[(String, [f64; 4])]) -> Option<Line> {
    let (first, rest) = words.split_first()?;
    let mut text = first.0.clone();
    let [mut left, mut top, w, h] = first.1;
    let (mut right, mut bottom) = (left + w, top + h);
    for (word, [x, y, w, h]) in rest {
        let before = text.chars().next_back();
        let after = word.chars().next();
        let joined =
            before.is_some_and(written_without_spaces) && after.is_some_and(written_without_spaces);
        if !joined {
            text.push(' ');
        }
        text.push_str(word);
        left = left.min(*x);
        top = top.min(*y);
        right = right.max(x + w);
        bottom = bottom.max(y + h);
    }
    Some(Line {
        text,
        bounds: [left, top, right - left, bottom - top],
    })
}

/// Whether `c` belongs to a script that is written without spaces between
/// its words: Han, kana and their punctuation, Thai, Lao, Khmer and
/// Myanmar.
fn written_without_spaces(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0E00..=0x0EFF // Thai and Lao
            | 0x1000..=0x109F // Myanmar
            | 0x1780..=0x17FF // Khmer
            | 0x2E80..=0x2FDF // radicals
            | 0x3000..=0x30FF // CJK punctuation, hiragana and katakana
            | 0x3100..=0x312F // bopomofo
            | 0x31A0..=0x31FF // bopomofo, strokes and katakana extensions
            | 0x3400..=0x4DBF // Han, extension A
            | 0x4E00..=0x9FFF // Han
            | 0xF900..=0xFAFF // Han compatibility forms
            | 0xFE30..=0xFE4F // CJK compatibility punctuation
            | 0xFF00..=0xFFEF // full-width and half-width forms
            | 0x20000..=0x3FFFF // Han, extensions B and on
    )
}

// Why not the CLI or the UI: Windows.Media.Ocr runs only on Windows, and one
// machine has only some recognisers. These tests hand in the tags that
// Windows names and the words that it reads, so they run on every platform.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|tag| (*tag).to_owned()).collect()
    }

    #[test]
    fn a_language_tag_finds_the_recogniser_that_reads_it() {
        let available = tags(&["en-US", "en-GB", "ru", "zh-Hans-CN", "ja", "ko"]);
        assert_eq!(recogniser_for("en-GB", &available), Some("en-GB"));
        assert_eq!(recogniser_for("en-AU", &available), Some("en-US"));
        assert_eq!(recogniser_for("ru-RU", &available), Some("ru"));
        assert_eq!(recogniser_for("zh-Hans", &available), Some("zh-Hans-CN"));
        assert_eq!(recogniser_for("zh-CN", &available), Some("zh-Hans-CN"));
        assert_eq!(recogniser_for("ja-JP", &available), Some("ja"));
        // North Korean text uses the same jamo as South Korean.
        assert_eq!(recogniser_for("ko-KP", &available), Some("ko"));
        // Traditional characters need a recogniser of their own.
        assert_eq!(recogniser_for("zh-Hant", &available), None);
        assert_eq!(recogniser_for("zh-TW", &available), None);
        assert_eq!(recogniser_for("el-GR", &available), None);
        assert_eq!(recogniser_for("", &available), None);
        // A script that the tag names must match the recogniser's.
        let serbian = tags(&["sr-Latn-RS"]);
        assert_eq!(recogniser_for("sr-Cyrl", &serbian), None);
        assert_eq!(recogniser_for("sr", &serbian), Some("sr-Latn-RS"));
    }

    #[test]
    fn a_missing_recogniser_is_named_with_the_way_to_add_one() {
        let said = no_recogniser_for("el-GR, ru-RU", &tags(&["en-US"]));
        assert!(said.contains("el-GR or ru-RU"), "{said}");
        assert!(said.contains("Add-WindowsCapability"), "{said}");
        assert!(said.ends_with("on this machine: en-US."), "{said}");
        let none = no_recogniser_for("ja", &[]);
        assert!(none.ends_with("on this machine: none."), "{none}");
    }

    #[test]
    fn a_line_joins_its_words_and_its_boxes() {
        let line = line_of(&[
            ("Hello".to_owned(), [10.0, 20.0, 50.0, 12.0]),
            ("world".to_owned(), [70.0, 18.0, 40.0, 16.0]),
        ])
        .unwrap();
        assert_eq!(line.text, "Hello world");
        assert_eq!(line.bounds, [10.0, 18.0, 100.0, 16.0]);
        // Windows reads each Chinese or Japanese character as a word.
        let han = line_of(&[
            ("谢".to_owned(), [0.0, 0.0, 10.0, 10.0]),
            ("谢".to_owned(), [12.0, 0.0, 10.0, 10.0]),
            ("。".to_owned(), [24.0, 0.0, 10.0, 10.0]),
            ("OK".to_owned(), [40.0, 0.0, 20.0, 10.0]),
        ])
        .unwrap();
        assert_eq!(han.text, "谢谢。 OK");
        assert_eq!(line_of(&[]).map(|l| l.text), None);
    }
}
