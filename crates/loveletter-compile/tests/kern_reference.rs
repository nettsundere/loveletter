//! Regenerates the kerning reference that the CLI's kerning-accuracy tests
//! read. It records how fifteen open fonts kern every pair of the Latin
//! and Cyrillic templates' letters and text punctuation. It also records
//! each font's stem and the scripts that the font kerns at all. So a test
//! can scale their values to the font that it kerns, and let only the fonts
//! that kern a script vote on that script's pairs.
//!
//! A pair's kern is read by shaping the pair, as a text engine sees it: GPOS pair
//! and class kerning, a legacy `kern` table, lookup order and all. A font
//! that leaves a pair alone reads 0, which is what the false-kern check
//! needs.
//!
//! Every font here is under the SIL Open Font License, which allows what is
//! derived from a font to be published. The test downloads the fonts from the
//! Google Fonts repository at one fixed commit, and checks each file against
//! its SHA-256. Only numbers are written, never the fonts, so the tests run
//! anywhere and need no network. Refresh with:
//!
//! ```sh
//! cargo test -p loveletter-compile --test kern_reference -- --ignored
//! ```

// Why not the CLI or the UI: this test writes the fixture that the CLI's kerning tests read,
// and no command reports a font file's kern values for chosen pairs.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;

use read_fonts::{FontRef, TableProvider, types::NameId};
use serde_json::{Value, json};

/// The pairs that the first accuracy test checked, always kept.
const LEGACY: &[&str] = &[
    "AV", "VA", "AT", "AY", "To", "Ty", "LT", "Yo", "Va", "Wa", "P.", "F,", "r.", "y.", "T,", "То",
    "Го", "Ту", "Гу", "уд", "од", "ду", "Ад", "Ла", "ЛА",
];

/// The commit of https://github.com/google/fonts that the fonts are read at.
const GOOGLE_FONTS_COMMIT: &str = "1179807583d55291a13604e30b6affd988d08bb4";

/// Open fonts that kern Latin and Cyrillic, sans and serif: the file's path
/// in the Google Fonts repository (every one under `ofl/`, the SIL Open Font
/// License), its style, and the SHA-256 of the file at that commit.
const REFERENCES: &[(&str, &str, &str)] = &[
    (
        "ofl/ptsans/PT_Sans-Web-Regular.ttf",
        "sans",
        "9cc831490532009bae2b3ce0d39c62adfc889060beb421593bfd9d2396d0f10a",
    ),
    (
        "ofl/notosans/NotoSans[wdth,wght].ttf",
        "sans",
        "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d",
    ),
    (
        "ofl/alegreyasans/AlegreyaSans-Regular.ttf",
        "sans",
        "8fab634196007afca839f1e5a6fb300976daff55d8528b590ef032f01b14ea10",
    ),
    (
        "ofl/roboto/Roboto[wdth,wght].ttf",
        "sans",
        "d7598e12c5dbef095ff8272cfc55da0250bd07fbdecbac8a530b9b277872a134",
    ),
    (
        "ofl/istokweb/IstokWeb-Regular.ttf",
        "sans",
        "a13c4e6cba8f6d24abf96542d9028cea47411ac65c01e6f85349d7405dee53c6",
    ),
    (
        "ofl/ibmplexsans/IBMPlexSans[wdth,wght].ttf",
        "sans",
        "3b031aa4216174205bd8471f88a49b91f093169e9e87bd5262242bc5967fe2e3",
    ),
    (
        "ofl/firasans/FiraSans-Regular.ttf",
        "sans",
        "c29556a2719bf613ef3d5e070e40d903a8965d9c081beca1375dc1e6e0f93c23",
    ),
    (
        "ofl/ptserif/PT_Serif-Web-Regular.ttf",
        "serif",
        "a4951fade06ff8f09b7673aa81ffb65a8cd409e24d3289a6dc670bc4dda2557a",
    ),
    (
        "ofl/notoserif/NotoSerif[wdth,wght].ttf",
        "serif",
        "4d8e6761424656867019081a1a01336f3cb086982682698714054fc33f782713",
    ),
    (
        "ofl/sourceserif4/SourceSerif4[opsz,wght].ttf",
        "serif",
        "97b2d4da6e3cb494b5a1e66ae176914d852ccabef49e0c02c0df25f3e39aca0b",
    ),
    (
        "ofl/ibmplexserif/IBMPlexSerif-Regular.ttf",
        "serif",
        "e882efa9c41949a528ac2369079ec5ef050c1c996bbd0bacce3c3326d44cf80d",
    ),
    (
        "ofl/literata/Literata[opsz,wght].ttf",
        "serif",
        "b41138c9373112f32abb589cc22e8674b06ed4048b0c513be922bdd26f274440",
    ),
    (
        "ofl/merriweather/Merriweather[opsz,wdth,wght].ttf",
        "serif",
        "d0ed0e359e396af7ad05e73dffd11a3a4c326ea0d0283c56bd9361cb2cc86a96",
    ),
    (
        "ofl/lora/Lora[wght].ttf",
        "serif",
        "822a6621ccbe8d97d20ac88c1c41f5615c9c2c202eaa75f272cd452aac6475a7",
    ),
    (
        "ofl/stixtwotext/STIXTwoText[wght].ttf",
        "serif",
        "7962b8b7811e6a896c9a91a0bccbb5241047770eb24d4997c5cb5fe21d5c0df2",
    ),
];

/// The font file at `path` of the Google Fonts repository. A file that was
/// downloaded before is read again from the test's folder in `target/`. The
/// test stops when a file does not have the SHA-256 that is written here.
fn open_font(path: &str, sha256: &str) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let name = Path::new(path).file_name().unwrap();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("open-fonts");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(name);
    let matches = |bytes: &[u8]| {
        let hex: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        hex == sha256
    };
    if let Ok(bytes) = std::fs::read(&file)
        && matches(&bytes)
    {
        return bytes;
    }
    // The names of variable fonts hold `[`, `]` and `,`, which a URL escapes.
    let escaped = path
        .replace('[', "%5B")
        .replace(']', "%5D")
        .replace(',', "%2C");
    let url =
        format!("https://raw.githubusercontent.com/google/fonts/{GOOGLE_FONTS_COMMIT}/{escaped}");
    let status = std::process::Command::new("curl")
        .args(["-fsSL", "--retry", "3", "-o"])
        .arg(&file)
        .arg(&url)
        .status()
        .expect("run curl");
    assert!(status.success(), "could not download {url}");
    let bytes = std::fs::read(&file).unwrap();
    assert!(
        matches(&bytes),
        "{url} is not the file that this test expects (SHA-256 {sha256})"
    );
    bytes
}

/// The letters of the English and the Russian alphabet, the Russian letters
/// from before the reform of 1918, and the text punctuation that a kern
/// table pairs with them. Accented letters and the letters of other
/// languages are left out: a font kerns them as it kerns their base letters,
/// and with them the file would be ten times as large.
fn judged(c: char) -> bool {
    c.is_ascii_alphabetic()
        || ('А'..='я').contains(&c)
        || "ЁёЅѕІіѢѣѲѳѴѵ".contains(c)
        || ".,:;'\"«»()-!?‘’“”…–—".contains(c)
}

pub fn script(c: char) -> Option<&'static str> {
    if ('\u{400}'..='\u{4ff}').contains(&c) {
        Some("cyrillic")
    } else if c.is_alphabetic() {
        Some("latin")
    } else {
        None
    }
}

/// Whether the fonts that vote on a pair leave it alone: at least four in
/// five of them do not kern it. Open fonts kern by classes of letters, so
/// one font or two kern almost every pair, and a rule that asked every font
/// to leave a pair alone found too few pairs to judge false kerns on.
pub fn left_alone(voted: &[f64]) -> bool {
    let zeros = voted.iter().filter(|v| **v == 0.0).count();
    !voted.is_empty() && zeros * 5 >= voted.len() * 4
}

/// FNV-1a: a fixed sample, the same on every machine.
pub fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn name(font: &FontRef<'_>, id: NameId) -> String {
    let Ok(table) = font.name() else {
        return String::new();
    };
    table
        .name_record()
        .iter()
        .filter(|r| r.name_id() == id)
        .find_map(|r| r.string(table.string_data()).ok().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// Every ordered pair of `chars` in one font, kerned by shaping: in ems,
/// `None` where a character is missing or the pair forms a ligature.
fn shaped_kerns(bytes: &[u8], chars: &[char]) -> BTreeMap<String, Option<f64>> {
    let font = FontRef::from_index(bytes, 0).unwrap();
    let upm = f64::from(font.head().unwrap().units_per_em());
    let hb = harfrust::Font::new(bytes.to_vec(), 0).unwrap();
    let shaper = harfrust::ShaperFont::new(&hb);
    let shape = |text: &str| {
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::new()).unwrap();
        buffer
            .glyph_infos()
            .iter()
            .zip(buffer.glyph_positions())
            .map(|(info, pos)| (info.glyph_id, pos.x_advance, pos.x_offset))
            .collect::<Vec<_>>()
    };
    let cmap = font.cmap().unwrap();
    let alone: Vec<Option<(u32, i32)>> = chars
        .iter()
        .map(|c| {
            cmap.map_codepoint(*c)?;
            let s = shape(&c.to_string());
            (s.len() == 1).then(|| (s[0].0, s[0].1))
        })
        .collect();
    let mut out = BTreeMap::new();
    for (a, ca) in chars.iter().enumerate() {
        for (b, cb) in chars.iter().enumerate() {
            let pair = format!("{ca}{cb}");
            let value = match (alone[a], alone[b]) {
                (Some((ga, advance)), Some((gb, _))) => {
                    let s = shape(&pair);
                    (s.len() == 2 && s[0].0 == ga && s[1].0 == gb)
                        .then(|| f64::from(s[0].1 - advance + s[1].2) / upm)
                }
                _ => None,
            };
            out.insert(pair, value);
        }
    }
    out
}

#[test]
#[ignore = "downloads the open fonts and rewrites the fixture; run with --ignored to refresh"]
fn write_the_kerning_reference() {
    let mut chars: Vec<char> = ["latin-basic", "cyrillic-basic"]
        .iter()
        .flat_map(|t| loveletter_font::template::builtin(t).unwrap().glyphs)
        .flat_map(|g| g.unicodes)
        .filter(|c| judged(*c))
        .collect();
    chars.sort_unstable();
    chars.dedup();

    let mut faces = Vec::new();
    let mut tables = Vec::new();
    for (path, style, sha256) in REFERENCES {
        let bytes = open_font(path, sha256);
        let font = FontRef::from_index(&bytes, 0).unwrap();
        let upm = f64::from(font.head().unwrap().units_per_em());
        let stem = loveletter_compile::reference_measure(&bytes)
            .unwrap()
            .vertical_stem
            .mean
            .expect("a vertical stem");
        let kerns = shaped_kerns(&bytes, &chars);
        // The scripts that this font kerns at all. Many fonts kern only
        // Latin, and their zeros carry no information about Cyrillic pairs.
        let mut per_script = BTreeMap::<&str, usize>::new();
        for (pair, value) in &kerns {
            if value.is_some_and(|v| v != 0.0) {
                for s in pair.chars().filter_map(script) {
                    *per_script.entry(s).or_default() += 1;
                }
            }
        }
        let scripts: Vec<&str> = per_script
            .iter()
            .filter(|(_, n)| **n >= 50)
            .map(|(s, _)| *s)
            .collect();
        faces.push(json!({
            "font": name(&font, NameId::FULL_NAME),
            "version": name(&font, NameId::VERSION_STRING),
            "file": Path::new(path).file_name().unwrap().to_string_lossy(),
            "style": style,
            "stem_em": round(stem / upm),
            "kerns": scripts,
        }));
        tables.push((scripts, kerns));
    }

    // Keep the pairs that meet in text (one script, or a letter with
    // punctuation) and that at least five fonts vote on: every pair that
    // they kern, and a fixed sample of the ones that they leave alone. The
    // sample is taken from the bits of the hash above the lowest one. The
    // tests split the pairs in two halves by the lowest bit, so each half
    // gets its part of the sample.
    let mut pairs = serde_json::Map::new();
    for pair in tables[0].1.keys() {
        let scripts: Vec<&str> = pair.chars().filter_map(script).collect();
        if scripts.len() == 2 && scripts[0] != scripts[1] {
            continue;
        }
        let values: Vec<Option<f64>> = tables
            .iter()
            .map(|(kerns_scripts, kerns)| {
                if scripts.iter().all(|s| kerns_scripts.contains(s)) {
                    kerns[pair]
                } else {
                    None
                }
            })
            .collect();
        let mut voted: Vec<f64> = values.iter().flatten().copied().collect();
        if voted.len() < 5 && !LEGACY.contains(&pair.as_str()) {
            continue;
        }
        voted.sort_by(f64::total_cmp);
        let median = voted.get(voted.len() / 2).copied().unwrap_or(0.0);
        let kept = LEGACY.contains(&pair.as_str())
            || median.abs() >= 0.01
            || (left_alone(&voted) && (fnv(pair) >> 1).is_multiple_of(8));
        if kept {
            let raw: Vec<Option<f64>> = tables.iter().map(|(_, kerns)| kerns[pair]).collect();
            pairs.insert(
                pair.clone(),
                json!(raw.iter().map(|v| v.map(round)).collect::<Vec<_>>()),
            );
        }
    }
    let fixture = json!({
        "about": "Kerning of open fonts (each under the SIL Open Font License, from github.com/google/fonts), by shaping each pair, in ems (null: a character missing or a ligature), with each font's mean vertical stem in ems and the scripts it kerns at all. Numbers only. Pairs kept: every pair the fonts kern (median ≥ 0.01 em among the fonts that kern its scripts, at least five voting), a fixed sample of pairs that at least four in five of them leave alone, and the pairs the first accuracy test judged. Regenerate with: cargo test -p loveletter-compile --test kern_reference -- --ignored",
        "faces": faces,
        "pairs": Value::Object(pairs),
    });
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../loveletter-cli/tests/data/kern_reference.json");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(&out, serde_json::to_string_pretty(&fixture).unwrap() + "\n").unwrap();
}

fn round(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}
