//! CLI blackbox tests: the seven Indic templates beyond Devanagari. For each
//! template, the tests check three things:
//! - the template seeds a font whose glyphs cover the script's basic block;
//! - for a few words per script, HarfBuzz (`shape`) and the layout put the
//!   same glyphs in the same places, using the built font's reordering
//!   features;
//! - `font review` finds nothing high or medium on the fresh font.
//!
//! These tests sit below the UI layer, because the way a text engine reads
//! the built font is not visible through the accessibility tree.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A font seeded from `template`, with every placeholder accepted.
fn seeded(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn build(ds: &Path) -> (PathBuf, Vec<u8>) {
    let ttf = ds.with_file_name("Demo.ttf");
    ok(ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    (ttf, bytes)
}

/// A glyph at the place where a text engine put it: its name, x and y, in
/// font units.
type Line = Vec<(String, f64, f64)>;

fn shaped(font: &Path, text: &str) -> Line {
    let r = ok(font, &["shape", text]);
    let mut pen = 0.0;
    let mut out = Vec::new();
    for g in r["glyphs"].as_array().unwrap() {
        out.push((
            g["glyph"].as_str().unwrap().to_owned(),
            pen + g["x_offset"].as_f64().unwrap(),
            g["y_offset"].as_f64().unwrap(),
        ));
        pen += g["x_advance"].as_f64().unwrap();
    }
    out
}

fn laid_out(font: &Path, text: &str) -> Line {
    ok(font, &["layout", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["x"].as_f64().unwrap(),
                g["y"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn names(line: &Line) -> Vec<&str> {
    line.iter().map(|(n, _, _)| n.as_str()).collect()
}

/// Whether two lines hold the same glyphs, placed within a hundredth of a
/// unit of each other.
fn same_line(a: &Line, b: &Line) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| p.0 == q.0 && (p.1 - q.1).abs() < 0.01 && (p.2 - q.2).abs() < 0.01)
}

fn spelled_as(word: &str, line: &Line, want: &[&str]) {
    let got = names(line);
    assert_eq!(got.len(), want.len(), "{word}: {got:?}");
    for (g, w) in got.iter().zip(want) {
        assert_eq!(g, w, "{word}: {got:?}");
    }
}

/// The alphabet that each template draws: every encoded glyph, in template
/// order.
fn alphabet(cps: &[u32]) -> String {
    cps.iter().filter_map(|&c| char::from_u32(c)).collect()
}

/// The high and medium findings of a fresh font.
fn review_high_medium(font: &Path) -> Vec<(String, String)> {
    ok(font, &["font", "review"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| {
            g["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| matches!(f["severity"].as_str(), Some("high" | "medium")))
                .map(move |f| {
                    (
                        g["glyph"].as_str().unwrap().to_owned(),
                        f["code"].as_str().unwrap().to_owned(),
                    )
                })
        })
        .collect()
}

const BENGALI_ALPHABET: &[u32] = &[
    0x0981, 0x0982, 0x0983, 0x09BC, 0x09CD, 0x09C1, 0x09C2, 0x09C3, 0x0995, 0x0996, 0x0997, 0x0998,
    0x0999, 0x099A, 0x099B, 0x099C, 0x099D, 0x099E, 0x099F, 0x09A0, 0x09A1, 0x09A2, 0x09A3, 0x09A4,
    0x09A5, 0x09A6, 0x09A7, 0x09A8, 0x09AA, 0x09AB, 0x09AC, 0x09AD, 0x09AE, 0x09AF, 0x09B0, 0x09B2,
    0x09B6, 0x09B7, 0x09B8, 0x09B9, 0x09CE, 0x09DC, 0x09DD, 0x09DF, 0x0985, 0x0986, 0x0987, 0x0988,
    0x0989, 0x098A, 0x098B, 0x098F, 0x0990, 0x0993, 0x0994, 0x09BE, 0x09BF, 0x09C0, 0x09C7, 0x09C8,
    0x09CB, 0x09CC, 0x09E6, 0x09E7, 0x09E8, 0x09E9, 0x09EA, 0x09EB, 0x09EC, 0x09ED, 0x09EE, 0x09EF,
];
const GURMUKHI_ALPHABET: &[u32] = &[
    0x0A01, 0x0A02, 0x0A03, 0x0A3C, 0x0A4D, 0x0A70, 0x0A71, 0x0A41, 0x0A42, 0x0A47, 0x0A48, 0x0A15,
    0x0A16, 0x0A17, 0x0A18, 0x0A19, 0x0A1A, 0x0A1B, 0x0A1C, 0x0A1D, 0x0A1E, 0x0A1F, 0x0A20, 0x0A21,
    0x0A22, 0x0A23, 0x0A24, 0x0A25, 0x0A26, 0x0A27, 0x0A28, 0x0A2A, 0x0A2B, 0x0A2C, 0x0A2D, 0x0A2E,
    0x0A2F, 0x0A30, 0x0A32, 0x0A33, 0x0A35, 0x0A36, 0x0A38, 0x0A39, 0x0A59, 0x0A5A, 0x0A5B, 0x0A5C,
    0x0A5E, 0x0A05, 0x0A06, 0x0A07, 0x0A08, 0x0A09, 0x0A0A, 0x0A0F, 0x0A10, 0x0A13, 0x0A14, 0x0A3E,
    0x0A3F, 0x0A40, 0x0A4B, 0x0A4C, 0x0A66, 0x0A67, 0x0A68, 0x0A69, 0x0A6A, 0x0A6B, 0x0A6C, 0x0A6D,
    0x0A6E, 0x0A6F,
];
const GUJARATI_ALPHABET: &[u32] = &[
    0x0A81, 0x0A82, 0x0A83, 0x0ABC, 0x0ACD, 0x0AC1, 0x0AC2, 0x0AC3, 0x0AC7, 0x0AC8, 0x0A95, 0x0A96,
    0x0A97, 0x0A98, 0x0A99, 0x0A9A, 0x0A9B, 0x0A9C, 0x0A9D, 0x0A9E, 0x0A9F, 0x0AA0, 0x0AA1, 0x0AA2,
    0x0AA3, 0x0AA4, 0x0AA5, 0x0AA6, 0x0AA7, 0x0AA8, 0x0AAA, 0x0AAB, 0x0AAC, 0x0AAD, 0x0AAE, 0x0AAF,
    0x0AB0, 0x0AB2, 0x0AB3, 0x0AB5, 0x0AB6, 0x0AB7, 0x0AB8, 0x0AB9, 0x0A85, 0x0A86, 0x0A87, 0x0A88,
    0x0A89, 0x0A8A, 0x0A8B, 0x0A8F, 0x0A90, 0x0A93, 0x0A94, 0x0ABE, 0x0ABF, 0x0AC0, 0x0ACB, 0x0ACC,
    0x0AE6, 0x0AE7, 0x0AE8, 0x0AE9, 0x0AEA, 0x0AEB, 0x0AEC, 0x0AED, 0x0AEE, 0x0AEF,
];
const TAMIL_ALPHABET: &[u32] = &[
    0x0B82, 0x0B83, 0x0BCD, 0x0BBF, 0x0BC0, 0x0BC1, 0x0BC2, 0x0B95, 0x0B99, 0x0B9A, 0x0B9C, 0x0B9E,
    0x0B9F, 0x0BA3, 0x0BA4, 0x0BA8, 0x0BA9, 0x0BAA, 0x0BAE, 0x0BAF, 0x0BB0, 0x0BB1, 0x0BB2, 0x0BB3,
    0x0BB4, 0x0BB5, 0x0BB6, 0x0BB7, 0x0BB8, 0x0BB9, 0x0B85, 0x0B86, 0x0B87, 0x0B88, 0x0B89, 0x0B8A,
    0x0B8E, 0x0B8F, 0x0B90, 0x0B92, 0x0B93, 0x0B94, 0x0BBE, 0x0BC6, 0x0BC7, 0x0BC8, 0x0BCA, 0x0BCB,
    0x0BCC, 0x0BE6, 0x0BE7, 0x0BE8, 0x0BE9, 0x0BEA, 0x0BEB, 0x0BEC, 0x0BED, 0x0BEE, 0x0BEF,
];
const TELUGU_ALPHABET: &[u32] = &[
    0x0C01, 0x0C02, 0x0C03, 0x0C3C, 0x0C4D, 0x0C3F, 0x0C40, 0x0C41, 0x0C42, 0x0C43, 0x0C46, 0x0C47,
    0x0C48, 0x0C56, 0x0C15, 0x0C16, 0x0C17, 0x0C18, 0x0C19, 0x0C1A, 0x0C1B, 0x0C1C, 0x0C1D, 0x0C1E,
    0x0C1F, 0x0C20, 0x0C21, 0x0C22, 0x0C23, 0x0C24, 0x0C25, 0x0C26, 0x0C27, 0x0C28, 0x0C2A, 0x0C2B,
    0x0C2C, 0x0C2D, 0x0C2E, 0x0C2F, 0x0C30, 0x0C31, 0x0C32, 0x0C33, 0x0C34, 0x0C35, 0x0C36, 0x0C37,
    0x0C38, 0x0C39, 0x0C05, 0x0C06, 0x0C07, 0x0C08, 0x0C09, 0x0C0A, 0x0C0B, 0x0C0E, 0x0C0F, 0x0C10,
    0x0C12, 0x0C13, 0x0C14, 0x0C3E, 0x0C4A, 0x0C4B, 0x0C4C, 0x0C66, 0x0C67, 0x0C68, 0x0C69, 0x0C6A,
    0x0C6B, 0x0C6C, 0x0C6D, 0x0C6E, 0x0C6F,
];
const KANNADA_ALPHABET: &[u32] = &[
    0x0C81, 0x0C82, 0x0C83, 0x0CBC, 0x0CCD, 0x0CBF, 0x0CC0, 0x0CC1, 0x0CC2, 0x0CC3, 0x0CC6, 0x0CC7,
    0x0CC8, 0x0CD5, 0x0CD6, 0x0C95, 0x0C96, 0x0C97, 0x0C98, 0x0C99, 0x0C9A, 0x0C9B, 0x0C9C, 0x0C9D,
    0x0C9E, 0x0C9F, 0x0CA0, 0x0CA1, 0x0CA2, 0x0CA3, 0x0CA4, 0x0CA5, 0x0CA6, 0x0CA7, 0x0CA8, 0x0CAA,
    0x0CAB, 0x0CAC, 0x0CAD, 0x0CAE, 0x0CAF, 0x0CB0, 0x0CB1, 0x0CB2, 0x0CB3, 0x0CB5, 0x0CB6, 0x0CB7,
    0x0CB8, 0x0CB9, 0x0C85, 0x0C86, 0x0C87, 0x0C88, 0x0C89, 0x0C8A, 0x0C8B, 0x0C8E, 0x0C8F, 0x0C90,
    0x0C92, 0x0C93, 0x0C94, 0x0CBE, 0x0CCA, 0x0CCB, 0x0CCC, 0x0CE6, 0x0CE7, 0x0CE8, 0x0CE9, 0x0CEA,
    0x0CEB, 0x0CEC, 0x0CED, 0x0CEE, 0x0CEF,
];
const MALAYALAM_ALPHABET: &[u32] = &[
    0x0D01, 0x0D02, 0x0D03, 0x0D3C, 0x0D4D, 0x0D3F, 0x0D40, 0x0D41, 0x0D42, 0x0D43, 0x0D15, 0x0D16,
    0x0D17, 0x0D18, 0x0D19, 0x0D1A, 0x0D1B, 0x0D1C, 0x0D1D, 0x0D1E, 0x0D1F, 0x0D20, 0x0D21, 0x0D22,
    0x0D23, 0x0D24, 0x0D25, 0x0D26, 0x0D27, 0x0D28, 0x0D29, 0x0D2A, 0x0D2B, 0x0D2C, 0x0D2D, 0x0D2E,
    0x0D2F, 0x0D30, 0x0D31, 0x0D32, 0x0D33, 0x0D34, 0x0D35, 0x0D36, 0x0D37, 0x0D38, 0x0D39, 0x0D7A,
    0x0D7B, 0x0D7C, 0x0D7D, 0x0D7E, 0x0D7F, 0x0D05, 0x0D06, 0x0D07, 0x0D08, 0x0D09, 0x0D0A, 0x0D0B,
    0x0D0E, 0x0D0F, 0x0D10, 0x0D12, 0x0D13, 0x0D14, 0x0D3E, 0x0D46, 0x0D47, 0x0D48, 0x0D4A, 0x0D4B,
    0x0D4C, 0x0D57, 0x0D66, 0x0D67, 0x0D68, 0x0D69, 0x0D6A, 0x0D6B, 0x0D6C, 0x0D6D, 0x0D6E, 0x0D6F,
];

/// The test data for one script: its template, its alphabet, and the words
/// that it must shape, each with the glyphs that a text engine draws for it.
struct Script {
    template: &'static str,
    alphabet: &'static [u32],
    /// (word, glyphs in drawing order)
    words: &'static [(&'static str, &'static [&'static str])],
    /// The two-part vowel signs of the alphabet that the font sets in parts
    /// (it draws every part), and how many glyphs each is set as. A text
    /// engine takes such a sign apart and never composes it again, and the
    /// layout follows it, so these signs stand as more than one glyph.
    in_parts: &'static [(char, usize)],
}

const SCRIPTS: &[Script] = &[
    Script {
        template: "bengali-basic",
        alphabet: BENGALI_ALPHABET,
        words: &[
            ("ক্ষমা", &["beng_ka_ssa", "beng_ma", "beng_aa_matra"]),
            ("কর্ম", &["beng_ka", "beng_ma", "beng_ra.reph"]),
            // য after a consonant is the ya-phala, a form after the base.
            (
                "মূল্য",
                &["beng_ma", "beng_uu_matra", "beng_la", "beng_ya.post"],
            ),
            (
                "প্রেম",
                &["beng_e_matra", "beng_pa", "beng_ra.below", "beng_ma"],
            ),
            (
                "বাংলা",
                &[
                    "beng_ba",
                    "beng_aa_matra",
                    "beng_anusvara",
                    "beng_la",
                    "beng_aa_matra",
                ],
            ),
            ("কি", &["beng_i_matra", "beng_ka"]),
            // The two-part signs ো and ৌ are set as ে before the consonant and
            // া or ৗ after it.
            ("কো", &["beng_e_matra", "beng_ka", "beng_aa_matra"]),
            ("কৌ", &["beng_e_matra", "beng_ka", "beng_au_length"]),
        ],
        in_parts: &[('\u{09CB}', 2), ('\u{09CC}', 2)],
    },
    Script {
        template: "gurmukhi-basic",
        alphabet: GURMUKHI_ALPHABET,
        words: &[
            ("ਪ੍ਰੇਮ", &["gur_pa", "gur_ra.below", "gur_e_matra", "gur_ma"]),
            (
                "ਗੁਰਮੁਖੀ",
                &[
                    "gur_ga",
                    "gur_u_matra",
                    "gur_ra",
                    "gur_ma",
                    "gur_u_matra",
                    "gur_kha",
                    "gur_ii_matra",
                ],
            ),
            ("ਸ੍ਵ", &["gur_sa", "gur_va.below"]),
            ("ਕਿ", &["gur_i_matra", "gur_ka"]),
            ("ਕੇ", &["gur_ka", "gur_e_matra"]),
        ],
        in_parts: &[],
    },
    Script {
        template: "gujarati-basic",
        alphabet: GUJARATI_ALPHABET,
        words: &[
            ("કે", &["gjr_ka", "gjr_e_matra"]),
            ("પ્રેમ", &["gjr_pa", "gjr_ra.below", "gjr_e_matra", "gjr_ma"]),
            ("કર્મ", &["gjr_ka", "gjr_ma", "gjr_ra.reph"]),
            ("ક્ષ", &["gjr_ka_ssa"]),
            // જ્ઞ, શ્ર and ત્ર are ligatures too, as the script writes them.
            ("જ્ઞ", &["gjr_ja_nya"]),
            ("શ્રી", &["gjr_sha_ra", "gjr_ii_matra"]),
            ("ત્ર", &["gjr_ta_ra"]),
            ("કિ", &["gjr_i_matra", "gjr_ka"]),
        ],
        in_parts: &[],
    },
    Script {
        template: "tamil-basic",
        alphabet: TAMIL_ALPHABET,
        words: &[
            ("கி", &["tml_ka", "tml_i_matra"]),
            ("கே", &["tml_ee_matra", "tml_ka"]),
            (
                "தமிழ்",
                &["tml_ta", "tml_ma", "tml_i_matra", "tml_llla", "tml_pulli"],
            ),
            ("கா", &["tml_ka", "tml_aa_matra"]),
            ("கொ", &["tml_e_matra", "tml_ka", "tml_aa_matra"]),
            ("கோ", &["tml_ee_matra", "tml_ka", "tml_aa_matra"]),
            ("கௌ", &["tml_e_matra", "tml_ka", "tml_au_length"]),
        ],
        in_parts: &[('\u{0BCA}', 2), ('\u{0BCB}', 2), ('\u{0BCC}', 2)],
    },
    Script {
        template: "telugu-basic",
        alphabet: TELUGU_ALPHABET,
        words: &[
            ("క్ష", &["tel_ka", "tel_ssa.below"]),
            ("కి", &["tel_ka", "tel_i_matra"]),
            (
                "తెలుగు",
                &[
                    "tel_ta",
                    "tel_e_matra",
                    "tel_la",
                    "tel_u_matra",
                    "tel_ga",
                    "tel_u_matra",
                ],
            ),
            ("అమ్మ", &["tel_a", "tel_ma", "tel_ma.below"]),
            ("కై", &["tel_ka", "tel_e_matra", "tel_ai_length_mark"]),
        ],
        in_parts: &[('\u{0C48}', 2)],
    },
    Script {
        template: "kannada-basic",
        alphabet: KANNADA_ALPHABET,
        words: &[
            ("ಕ್ಷ", &["knd_ka", "knd_ssa.below"]),
            ("ಕಿ", &["knd_ka", "knd_i_matra"]),
            ("ಕನ್ನಡ", &["knd_ka", "knd_na", "knd_na.below", "knd_dda"]),
            ("ಅಮ್ಮ", &["knd_a", "knd_ma", "knd_ma.below"]),
            // ೊ is ೆ and ೂ, both after the consonant; ೋ adds the length mark
            // ೕ, as ೀ and ೇ do.
            ("ಕೊ", &["knd_ka", "knd_e_matra", "knd_uu_matra"]),
            (
                "ಕೋ",
                &["knd_ka", "knd_e_matra", "knd_uu_matra", "knd_length_mark"],
            ),
            ("ಕೀ", &["knd_ka", "knd_i_matra", "knd_length_mark"]),
            ("ಕೈ", &["knd_ka", "knd_e_matra", "knd_ai_length_mark"]),
            // ರ before a consonant is written after it, and after its vowel sign.
            ("ರ್ಕ", &["knd_ka", "knd_ra.reph"]),
            (
                "ಕರ್ನಾಟಕ",
                &[
                    "knd_ka",
                    "knd_na",
                    "knd_aa_matra",
                    "knd_ra.reph",
                    "knd_tta",
                    "knd_ka",
                ],
            ),
        ],
        in_parts: &[
            ('\u{0CC0}', 2),
            ('\u{0CC7}', 2),
            ('\u{0CC8}', 2),
            ('\u{0CCA}', 2),
            ('\u{0CCB}', 3),
        ],
    },
    Script {
        template: "malayalam-basic",
        alphabet: MALAYALAM_ALPHABET,
        words: &[
            ("ക്ഷ", &["mlm_ka.half", "mlm_ssa"]),
            ("കി", &["mlm_ka", "mlm_i_matra"]),
            (
                "മലയാളം",
                &[
                    "mlm_ma",
                    "mlm_la",
                    "mlm_ya",
                    "mlm_aa_matra",
                    "mlm_lla",
                    "mlm_anusvara",
                ],
            ),
            (
                "കേരളം",
                &[
                    "mlm_ee_matra",
                    "mlm_ka",
                    "mlm_ra",
                    "mlm_lla",
                    "mlm_anusvara",
                ],
            ),
            ("കൊ", &["mlm_e_matra", "mlm_ka", "mlm_aa_matra"]),
            ("കോ", &["mlm_ee_matra", "mlm_ka", "mlm_aa_matra"]),
            ("കൌ", &["mlm_e_matra", "mlm_ka", "mlm_au_length_mark"]),
            ("അമ്മ", &["mlm_a", "mlm_ma_ma"]),
        ],
        in_parts: &[('\u{0D4A}', 2), ('\u{0D4B}', 2), ('\u{0D4C}', 2)],
    },
];

#[test]
fn every_indic_template_covers_its_basic_block_and_reviews_clean() {
    for script in SCRIPTS {
        let (_dir, ds) = seeded(script.template);
        // The layout places every encoded glyph: the consonants, the vowel
        // signs, the virama, the digits and the signs, with nothing missing.
        let text = alphabet(script.alphabet);
        let laid = ok(&ds, &["layout", &text]);
        assert_eq!(
            laid["missing"],
            serde_json::json!([]),
            "{}: {laid}",
            script.template
        );
        // A two-part vowel sign that the font draws in parts is set as its
        // parts; every other character is one glyph.
        let in_parts: usize = script
            .in_parts
            .iter()
            .map(|(sign, glyphs)| text.matches(*sign).count() * (glyphs - 1))
            .sum();
        assert_eq!(
            laid["glyphs"].as_array().unwrap().len(),
            text.chars().count() + in_parts,
            "{}: every letter is drawn",
            script.template
        );
        // The ten digits of the script are all there.
        let digits: String = script
            .alphabet
            .iter()
            .filter(|&&c| (c & 0x7F) >= 0x66 && (c & 0x7F) <= 0x6F)
            .filter_map(|&c| char::from_u32(c))
            .collect();
        assert_eq!(digits.chars().count(), 10, "{}", script.template);
        let laid = ok(&ds, &["layout", &digits]);
        assert_eq!(laid["missing"], serde_json::json!([]), "{laid}");
        // On a fresh font, the review reports nothing high or medium.
        assert_eq!(
            review_high_medium(&ds),
            Vec::<(String, String)>::new(),
            "{}",
            script.template
        );
        // A fresh font has nothing for `check` to name: every glyph stands
        // within its advance (a vowel sign that reaches back over its
        // consonant is by design, and `check` knows it) and within the
        // template's own lines.
        let check = ok(&ds, &["check"]);
        let problems = check["problems"].as_array().unwrap();
        assert!(problems.is_empty(), "{}: {problems:?}", script.template);
    }
}

/// Core Text applies a script's rules only under the tags that OpenType
/// registers. The newer Gujarati tag is `gjr2`. Under any other tag Safari
/// leaves the conjuncts of a word apart.
#[test]
fn a_gujarati_font_carries_its_rules_under_the_registered_tags() {
    use read_fonts::TableProvider;
    let (_dir, ds) = seeded("gujarati-basic");
    let (_path, ttf) = build(&ds);
    let font = read_fonts::FontRef::new(&ttf).unwrap();
    let gsub = font.gsub().unwrap();
    let tags: Vec<String> = gsub
        .script_list()
        .unwrap()
        .script_records()
        .iter()
        .map(|r| r.script_tag().to_string())
        .collect();
    for tag in ["gujr", "gjr2"] {
        assert!(tags.iter().any(|t| t == tag), "{tag}: {tags:?}");
    }
}

/// A cluster that the font has no drawing for keeps the sign that joins it.
/// Before, the first letter was only drawn narrower, so ন্ম read as নম.
#[test]
fn a_cluster_without_a_drawing_keeps_its_joining_sign() {
    for (template, half, sign) in [
        ("bengali-basic", "beng_na.half", "beng_halant"),
        ("malayalam-basic", "mlm_sa.half", "mlm_halant"),
        ("gujarati-basic", "gjr_da.half", "gjr_halant"),
    ] {
        let (_dir, ds) = seeded(template);
        let glyph = ok(&ds, &["glyph", "show", half]);
        let parts: Vec<&str> = glyph["glyph"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["base"].as_str().unwrap())
            .collect();
        assert_eq!(parts.last(), Some(&sign), "{half}: {parts:?}");
    }
}

#[test]
fn every_indic_scripts_words_shape_alike_in_harfbuzz_and_the_layout() {
    for script in SCRIPTS {
        let (_dir, ds) = seeded(script.template);
        let (_ttf_path, _ttf) = build(&ds);
        for (word, want) in script.words {
            let line = shaped(&ds, word);
            spelled_as(word, &line, want);
            let laid = laid_out(&ds, word);
            assert!(
                same_line(&line, &laid),
                "{}: HarfBuzz {line:?}, the layout {laid:?}",
                script.template
            );
        }
    }
}
