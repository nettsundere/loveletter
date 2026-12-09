//! CLI blackbox tests: loveletter measures a Han font against the text that
//! people read.
//!
//! - `font coverage` counts the font's drawn characters among the 500, 1000
//!   and 2500 most frequent, and in each level of the 通用规范汉字表. It lists
//!   the missing ones band by band.
//! - `font score` and `prompt` include the counts and the most frequent
//!   missing characters.
//! - A font of traditional forms is measured on those forms.
//! - A person's own list (`--frequency-file`) replaces the built-in order,
//!   with a plain error for a file that is not such a list.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::{BTreeSet, HashSet};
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

fn run(font: &Path, args: &[&str]) -> (bool, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(success && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(!success && v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
}

fn new_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(&["--family", "Han", "--template", template], &[])
}

/// Every character the font has a glyph for, read off `glyph list`.
fn characters(ds: &Path) -> HashSet<char> {
    ok(ds, &["glyph", "list"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["unicodes"].as_array().unwrap().clone())
        .map(|u| {
            let hex = u.as_str().unwrap().trim_start_matches("U+");
            char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap()
        })
        .collect()
}

fn band<'a>(frequency: &'a Value, name: &str) -> &'a Value {
    frequency["bands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no band {name}: {frequency}"))
}

fn count(v: &Value) -> usize {
    usize::try_from(v.as_u64().unwrap()).unwrap()
}

fn chars_of(rows: &Value) -> Vec<char> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|m| m["char"].as_str().unwrap().chars().next().unwrap())
        .collect()
}

/// A stroke that draws a glyph: what makes a character count as drawn.
const STROKES: &str = r#"[{"id":"heng1","role":"heng","skeleton":"M 100 400 L 900 400"}]"#;

fn draw(ds: &Path, ch: char) {
    let name = format!("uni{:04X}", u32::from(ch));
    let unicode = format!("U+{:04X}", u32::from(ch));
    ok(
        ds,
        &[
            "glyph",
            "new",
            &name,
            "--unicode",
            &unicode,
            "--advance",
            "1000",
        ],
    );
    ok(ds, &["glyph", "set-skeleton", &name, "--strokes", STROKES]);
}

#[test]
fn a_new_cjk_basic_font_draws_all_of_the_500_most_frequent() {
    let (_dir, ds) = new_font("cjk-basic");
    let f = &ok(&ds, &["font", "coverage"])["frequency"];
    let top = band(f, "the 500 most frequent");
    assert_eq!(count(&top["drawn"]), 500, "{top}");
    assert_eq!(count(&top["missing_count"]), 0, "{top}");
    assert!(
        top.get("missing")
            .is_none_or(|m| m.as_array().unwrap().is_empty()),
        "{top}"
    );
    // Drawn, not only named: every one of them lays out.
    let has = characters(&ds);
    for c in ['甚', '革', '志', '妈', '阶', '啊', '呀', '哪', '敌', '孩'] {
        assert!(has.contains(&c), "{c}");
    }
    let line = ok(&ds, &["layout", "甚革志妈阶啊呀哪敌孩"]);
    assert_eq!(line["missing"], serde_json::json!([]));
}

#[test]
fn the_bands_of_a_cjk_basic_font_add_up_and_agree_with_score_and_prompt() {
    let (_dir, ds) = new_font("cjk-basic");
    let has = characters(&ds);
    let reply = ok(&ds, &["font", "coverage", "--limit", "10000"]);
    assert_eq!(reply["scripts"][0]["script"], "han");
    assert_eq!(reply["scripts"][0]["present"], 1893);
    let f = &reply["frequency"];
    assert_eq!(f["list"], "built-in");
    assert_eq!(f["form"], "simplified");
    assert!(f["source"].as_str().unwrap().contains("Unicode License"));

    let names = [
        ("the 500 most frequent", 500),
        ("the 1000 most frequent", 1000),
        ("the 2500 most frequent", 2500),
        ("通用规范汉字表 level 1 (3500)", 3500),
        ("通用规范汉字表 level 2 (3000)", 3000),
        ("通用规范汉字表 level 3 (1605)", 1605),
    ];
    // Every band adds up: its drawn and missing characters together make its
    // size. Every character that it lists as missing is one for which the
    // font has no glyph.
    let mut listed = BTreeSet::new();
    for (name, size) in names {
        let b = band(f, name);
        assert_eq!(count(&b["size"]), size, "{name}");
        assert_eq!(
            count(&b["drawn"]) + count(&b["missing_count"]),
            size,
            "{name}"
        );
        // A band with nothing missing lists nothing.
        for m in b
            .get("missing")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let c = m["char"].as_str().unwrap().chars().next().unwrap();
            assert!(!has.contains(&c), "{name} names {c}, which the font has");
            assert_eq!(m["glyph"], format!("uni{:04X}", u32::from(c)));
            assert!(listed.insert(c), "{c} is listed by two bands");
        }
    }
    // A frequency band lists only what the smaller bands before it do not
    // contain. Its own missing count is their count plus what it lists itself.
    let missing = |name: &str| count(&band(f, name)["missing_count"]);
    let lists = |name: &str| {
        band(f, name)
            .get("missing")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    assert_eq!(
        lists("the 500 most frequent"),
        missing("the 500 most frequent")
    );
    assert_eq!(
        missing("the 500 most frequent") + lists("the 1000 most frequent"),
        missing("the 1000 most frequent")
    );
    assert_eq!(
        missing("the 1000 most frequent") + lists("the 2500 most frequent"),
        missing("the 2500 most frequent")
    );
    // The template has a drawing for every one of the 500. The first missing
    // characters are in the next 500, by rank, most frequent first. Each row
    // has its strokes and radical.
    let drawn500 = count(&band(f, "the 500 most frequent")["drawn"]);
    assert_eq!(drawn500, 500);
    let first = band(f, "the 1000 most frequent")["missing"]
        .as_array()
        .unwrap()
        .clone();
    let ranks: Vec<u64> = first.iter().map(|m| m["rank"].as_u64().unwrap()).collect();
    assert!(
        ranks.windows(2).all(|w| w[0] < w[1]) && ranks.iter().all(|r| (501..=1000).contains(r)),
        "{ranks:?}"
    );
    assert!(first[0]["strokes"].as_u64().unwrap() > 0, "{}", first[0]);
    assert!(first[0]["radical"].is_string(), "{}", first[0]);
    let drawn1000 = count(&band(f, "the 1000 most frequent")["drawn"]);
    assert_eq!(
        f["most_frequent_missing"].as_array().unwrap()[0],
        first[0]["char"]
    );
    assert!(reply["next"].as_str().unwrap().contains("glyph new"));

    // `font score` reports the same counts, without the lists, and the
    // briefing gives them in one line.
    let score = ok(&ds, &["font", "score"]);
    for (name, _) in names {
        assert_eq!(
            band(&score["frequency"], name)["drawn"],
            band(f, name)["drawn"]
        );
        assert!(band(&score["frequency"], name).get("missing").is_none());
    }
    let prompt = ok(&ds, &["prompt"]);
    let text = prompt["prompt"].as_str().unwrap();
    let most: Vec<char> = f["most_frequent_missing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().chars().next().unwrap())
        .collect();
    assert!(
        text.contains(&format!(
            "Han frequency (built-in order, simplified forms): draws {drawn500} of the 500 most frequent, {} of the 1000, {} of the 2500; 通用规范汉字表 levels 1, 2, 3: {}, {}, {}",
            band(f, "the 1000 most frequent")["drawn"],
            band(f, "the 2500 most frequent")["drawn"],
            format_args!("{} of 3500", band(f, "通用规范汉字表 level 1 (3500)")["drawn"]),
            format_args!("{} of 3000", band(f, "通用规范汉字表 level 2 (3000)")["drawn"]),
            format_args!("{} of 1605", band(f, "通用规范汉字表 level 3 (1605)")["drawn"]),
        )),
        "{text}"
    );
    let named: String = most
        .iter()
        .map(char::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        text.contains(&format!("most frequent missing: {named}")),
        "{text}"
    );

    // Drawing the most frequent missing character moves it out of the list
    // and into every band that contains it.
    draw(&ds, most[0]);
    let after = ok(&ds, &["font", "coverage", "--limit", "3"]);
    assert_eq!(
        count(&band(&after["frequency"], "the 1000 most frequent")["drawn"]),
        drawn1000 + 1
    );
    assert_eq!(
        after["frequency"]["most_frequent_missing"][0],
        f["most_frequent_missing"][1]
    );
    assert_eq!(
        band(&after["frequency"], "the 2500 most frequent")["missing"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn a_font_of_traditional_forms_is_judged_on_them() {
    let (_dir, ds) = new_font("latin-basic");
    // No Han in the target and no ideograph drawn: no bands, and a hint.
    let latin = ok(&ds, &["font", "coverage"]);
    assert!(latin.get("frequency").is_none(), "{latin}");
    assert!(latin["hint"].as_str().unwrap().contains("--frequency-file"));
    assert!(ok(&ds, &["font", "score"]).get("frequency").is_none());

    // 們 個 說: traditional forms. 的 has none, so it counts as itself.
    for c in ['們', '個', '說', '的'] {
        draw(&ds, c);
    }
    let f = &ok(&ds, &["font", "coverage", "--limit", "50"])["frequency"];
    assert_eq!(f["form"], "traditional");
    let missing = chars_of(&band(f, "the 500 most frequent")["missing"]);
    assert!(
        missing.contains(&'這') && !missing.contains(&'这'),
        "{missing:?}"
    );
    assert!(
        !missing.contains(&'們') && !missing.contains(&'的'),
        "{missing:?}"
    );
    assert_eq!(count(&band(f, "the 500 most frequent")["drawn"]), 4);
}

#[test]
fn your_own_frequency_list_stands_in_for_the_built_in_order() {
    let (dir, ds) = new_font("cjk-basic");
    let has = characters(&ds);
    // The list: characters that the font has, each followed by two that it
    // lacks (Kangxi radicals and rare ideographs), so every count is known.
    let absent: Vec<char> = ('\u{4E00}'..='\u{9FA5}')
        .filter(|c| !has.contains(c))
        .take(1400)
        .collect();
    let present: Vec<char> = ('\u{4E00}'..='\u{9FA5}')
        .filter(|c| has.contains(c))
        .take(700)
        .collect();
    let mut list = vec!["# my list, most frequent first".to_owned(), String::new()];
    let mut order = Vec::new();
    for (i, c) in present.iter().enumerate() {
        for x in [*c, absent[2 * i], absent[2 * i + 1]] {
            order.push(x);
            // A count after a tab is ignored; U+ works too.
            list.push(if i % 2 == 0 {
                format!("{x}\t{}", 1000 - i)
            } else {
                format!("U+{:04X}", u32::from(x))
            });
        }
    }
    list.push(present[0].to_string()); // a repeat: the first place counts
    let path = dir.path().join("freq.txt");
    std::fs::write(&path, list.join("\n")).unwrap();
    let file = path.to_str().unwrap();

    let reply = ok(
        &ds,
        &["font", "coverage", "--frequency-file", file, "--limit", "5"],
    );
    let f = &reply["frequency"];
    assert_eq!(f["list"], file);
    assert_eq!(f["form"], "as listed");
    assert_eq!(f["repeated"], 1);
    let drawn_in = |n: usize| order[..n].iter().filter(|c| has.contains(c)).count();
    for (name, size) in [
        ("the first 500", 500),
        ("the first 1000", 1000),
        ("all 2100", 2100),
    ] {
        let b = band(f, name);
        assert_eq!(count(&b["size"]), size);
        assert_eq!(count(&b["drawn"]), drawn_in(size), "{name}");
    }
    assert!(f["bands"].as_array().unwrap().len() == 3, "{f}");
    assert_eq!(
        chars_of(&band(f, "the first 500")["missing"]),
        vec![absent[0], absent[1], absent[2], absent[3], absent[4]]
    );
    assert_eq!(band(f, "the first 500")["missing"][0]["rank"], 2);

    // `font score` takes the same list.
    let score = ok(&ds, &["font", "score", "--frequency-file", file]);
    assert_eq!(score["frequency"]["list"], file);
    assert_eq!(
        band(&score["frequency"], "all 2100")["drawn"],
        band(f, "all 2100")["drawn"]
    );

    // A Latin font can be measured against a list too: the bands are not
    // only for Han.
    let (latin_dir, latin) = new_font("latin-basic");
    let abc = latin_dir.path().join("abc.txt");
    std::fs::write(&abc, "e\nt\na\nж\n").unwrap();
    let f = &ok(
        &latin,
        &[
            "font",
            "coverage",
            "--frequency-file",
            abc.to_str().unwrap(),
        ],
    )["frequency"];
    assert_eq!(band(f, "all 4")["drawn"], 3);
    assert_eq!(f["most_frequent_missing"], serde_json::json!(["ж"]));

    // Plain errors, each with its next step.
    let gone = dir.path().join("gone.txt");
    let e = fails(
        &ds,
        &[
            "font",
            "coverage",
            "--frequency-file",
            gone.to_str().unwrap(),
        ],
    );
    assert_eq!(e["code"], "not_found");
    assert!(
        e["hint"]
            .as_str()
            .unwrap()
            .contains("one character per line")
    );
    let bad = dir.path().join("bad.txt");
    std::fs::write(&bad, "的\n一了\n").unwrap();
    let e = fails(
        &ds,
        &["font", "score", "--frequency-file", bad.to_str().unwrap()],
    );
    assert_eq!(e["code"], "validation");
    assert!(
        e["message"].as_str().unwrap().contains("line 2")
            && e["message"].as_str().unwrap().contains("一了"),
        "{e}"
    );
    let empty = dir.path().join("empty.txt");
    std::fs::write(&empty, "# nothing yet\n\n").unwrap();
    let e = fails(
        &ds,
        &[
            "font",
            "coverage",
            "--frequency-file",
            empty.to_str().unwrap(),
        ],
    );
    assert_eq!(e["code"], "validation");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("lists no characters")
    );
}

fn languages_band<'a>(f: &'a Value, name: &str) -> (usize, usize, &'a Value) {
    let b = band(f, name);
    (count(&b["size"]), count(&b["drawn"]), b)
}

#[test]
fn a_kana_font_is_judged_on_kana_and_the_joyo_kanji_not_on_chinese_frequency() {
    let (_dir, ds) = new_font("kana-basic");
    let reply = ok(&ds, &["font", "coverage", "--limit", "3"]);
    let f = &reply["frequency"];
    assert_eq!(f["language"], "Japanese", "{f}");
    assert_eq!(f["form"], "as listed");
    assert!(f["source"].as_str().unwrap().contains("kJoyoKanji"), "{f}");
    let names: Vec<&str> = f["bands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["kana", "常用漢字", "人名用漢字"], "{f}");
    // The kana band holds the kana of the kana template, each one seeded
    // with its skeleton.
    let (kana, kana_drawn, b) = languages_band(f, "kana");
    assert!(kana > 170, "{b}");
    assert_eq!(kana_drawn, kana, "{b}");
    let (joyo, joyo_drawn, _) = languages_band(f, "常用漢字");
    assert_eq!((joyo, joyo_drawn), (2136, 0));
    let (jinmeiyo, _, _) = languages_band(f, "人名用漢字");
    assert!(jinmeiyo > 860, "{f}");
    // Kanji are listed fewest strokes first: 一 comes first in the 常用漢字.
    assert_eq!(band(f, "常用漢字")["missing"][0]["char"], "一");
    assert_eq!(band(f, "常用漢字")["missing"][0]["strokes"], 1);
    assert!(
        reply["next"].as_str().unwrap().contains("glyph new"),
        "{reply}"
    );

    // Without あ the kana are incomplete, and あ is the first missing
    // character. A Japanese-only kanji (気: not one of China's 8,105), 剥 (the
    // usual encoding of the list's 剝) and a name kanji each count in their
    // band.
    for c in ['気', '剥', '乘'] {
        draw(&ds, c);
    }
    // The small ぁ is built on あ, so it stays, drawn as it is.
    ok(&ds, &["glyph", "delete", "uni3042", "--detach"]);
    let f = &ok(&ds, &["font", "coverage", "--limit", "1"])["frequency"];
    assert_eq!(languages_band(f, "kana").1, kana - 1, "{f}");
    assert_eq!(band(f, "kana")["missing"][0]["char"], "あ");
    assert_eq!(f["most_frequent_missing"][0], "あ");
    assert_eq!(languages_band(f, "常用漢字").1, 2, "{f}");
    assert_eq!(languages_band(f, "人名用漢字").1, 1, "{f}");

    // `font score` and the briefing report the same.
    let score = ok(&ds, &["font", "score"]);
    assert_eq!(score["frequency"]["language"], "Japanese");
    assert_eq!(
        band(&score["frequency"], "常用漢字")["drawn"],
        band(f, "常用漢字")["drawn"]
    );
    let prompt = ok(&ds, &["prompt"]);
    let text = prompt["prompt"].as_str().unwrap();
    assert!(
        text.contains(&format!(
            "Japanese coverage: draws {} of {kana} kana, 2 of 2136 常用漢字",
            kana - 1
        )) && text.contains("first missing: あ 一"),
        "{text}"
    );
}

#[test]
fn a_hangul_font_is_judged_on_the_syllables_korean_text_uses() {
    let (_dir, ds) = new_font("hangul-basic");
    let reply = ok(&ds, &["font", "coverage", "--limit", "2"]);
    let f = &reply["frequency"];
    assert_eq!(f["language"], "Korean", "{f}");
    assert!(f["source"].as_str().unwrap().contains("KS X 1001"), "{f}");
    // No hanja band for a font that has no Han.
    assert_eq!(f["bands"].as_array().unwrap().len(), 2, "{f}");
    assert_eq!(languages_band(f, "KS X 1001 syllables").0, 2350);
    assert_eq!(languages_band(f, "Hangul syllables").0, 11172);
    assert_eq!(band(f, "KS X 1001 syllables")["missing"][0]["char"], "가");
    assert!(
        reply["next"]
            .as_str()
            .unwrap()
            .contains("font compose --hangul common"),
        "{reply}"
    );

    // 한 is one of KS X 1001's syllables and 똠 is not, so 똠 counts only
    // among all the syllables.
    draw(&ds, '한');
    draw(&ds, '똠');
    let f = &ok(&ds, &["font", "coverage", "--limit", "0"])["frequency"];
    assert_eq!(languages_band(f, "KS X 1001 syllables").1, 1, "{f}");
    assert_eq!(languages_band(f, "Hangul syllables").1, 2, "{f}");

    // Drawing a hanja adds the band of Korea's 1,800 교육용 기초 한자.
    draw(&ds, '學');
    let f = &ok(&ds, &["font", "coverage", "--limit", "1"])["frequency"];
    let (size, drawn, b) = languages_band(f, "교육용 기초 한자");
    assert_eq!((size, drawn), (1800, 1), "{b}");
    assert_eq!(b["missing"][0]["strokes"], 1, "{b}");
    let prompt = ok(&ds, &["prompt"]);
    assert!(
        prompt["prompt"]
            .as_str()
            .unwrap()
            .contains("Korean coverage: draws 1 of 2350 KS X 1001 syllables"),
        "{prompt}"
    );
}

#[test]
fn a_frequency_list_saved_with_the_font_judges_it_until_undone() {
    let (dir, ds) = new_font("cjk-basic");
    let has = characters(&ds);
    let drawn: Vec<char> = has
        .iter()
        .copied()
        .filter(|c| ('\u{4E00}'..='\u{9FA5}').contains(c))
        .take(3)
        .collect();
    // The list: three characters that the font has drawn, then one that it
    // lacks.
    let mut chars = drawn.clone();
    chars.push('龘');
    let path = dir.path().join("my-list.txt");
    std::fs::write(
        &path,
        chars
            .iter()
            .map(char::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    let file = path.to_str().unwrap();

    // There is no saved list to forget yet.
    let e = fails(&ds, &["font", "coverage", "--clear-frequency"]);
    assert_eq!(e["code"], "validation");
    assert!(
        e["hint"].as_str().unwrap().contains("--save-frequency"),
        "{e}"
    );

    // A dry run shows the coverage on the list and keeps nothing.
    let dry = ok(
        &ds,
        &["--dry-run", "font", "coverage", "--save-frequency", file],
    );
    assert_eq!(dry["saved"]["characters"], 4, "{dry}");
    assert!(ok(&ds, &["font", "info"]).get("frequency_list").is_none());

    let saved = ok(&ds, &["font", "coverage", "--save-frequency", file]);
    assert_eq!(
        saved["saved"],
        serde_json::json!({ "name": "my-list.txt", "characters": 4 })
    );
    assert_eq!(saved["frequency"]["saved"], true, "{saved}");
    assert_eq!(band(&saved["frequency"], "all 4")["drawn"], 3);

    // Every later command (each opens the font afresh) uses the saved list:
    // the score, the briefing, `font info`. The reply names the list, not
    // its characters.
    let score = ok(&ds, &["font", "score"]);
    let f = &score["frequency"];
    assert_eq!(f["list"], "my-list.txt");
    assert_eq!(f["saved"], true);
    assert_eq!(f["most_frequent_missing"], serde_json::json!(["龘"]));
    assert_eq!(band(f, "all 4")["drawn"], 3);
    assert_eq!(
        ok(&ds, &["font", "info"])["frequency_list"],
        serde_json::json!({ "name": "my-list.txt", "characters": 4 })
    );
    let text = ok(&ds, &["prompt"])["prompt"].as_str().unwrap().to_owned();
    assert!(
        text.contains("Frequency (my-list.txt, saved with the font): draws 3 of all 4"),
        "{text}"
    );
    // A list given for one command still replaces the saved one.
    let other = dir.path().join("other.txt");
    std::fs::write(&other, "龘\n").unwrap();
    let f = &ok(
        &ds,
        &[
            "font",
            "coverage",
            "--frequency-file",
            other.to_str().unwrap(),
        ],
    )["frequency"];
    assert_eq!(band(f, "all 1")["drawn"], 0);
    assert!(f.get("saved").is_none(), "{f}");

    // One undo step takes it away again.
    let newest = ok(&ds, &["history"])["entries"][0].clone();
    assert_eq!(
        newest["summary"],
        "use the frequency list my-list.txt (4 characters)"
    );
    let id = newest["id"].as_u64().unwrap().to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert!(ok(&ds, &["font", "info"]).get("frequency_list").is_none());
    let f = &ok(&ds, &["font", "score"])["frequency"];
    assert_eq!(f["list"], "built-in");
    assert_eq!(f["language"], "Chinese");

    // Saved again and cleared: the clear is its own undo step too.
    ok(&ds, &["font", "coverage", "--save-frequency", file]);
    let cleared = ok(&ds, &["font", "coverage", "--clear-frequency"]);
    assert!(cleared["saved"].is_null(), "{cleared}");
    assert_eq!(cleared["frequency"]["list"], "built-in");
    assert_eq!(
        ok(&ds, &["history"])["entries"][0]["summary"],
        "clear the frequency list"
    );
}

#[test]
fn the_most_frequent_missing_characters_compose_from_the_shipped_structures() {
    let (_dir, ds) = new_font("cjk-basic");
    let before = ok(&ds, &["font", "coverage", "--limit", "0"]);
    let drawn = |v: &Value| count(&band(&v["frequency"], "the 1000 most frequent")["drawn"]);

    // Named characters: 海 品 林 are in cjk-basic already (composed again,
    // unchanged); a Latin letter is not Han and is left out.
    let named = ok(&ds, &["font", "compose", "--han", "海品林x"]);
    assert_eq!(named["asked"], 3, "{named}");
    assert!(
        named["source"].as_str().unwrap().contains("MIT License"),
        "{named}"
    );

    // A number: that many of the characters that the font lacks, in the
    // order that coverage lists them. Each one is composed after its parts,
    // in turn. For a character that lacks a part, the reply names that part.
    let first = before["frequency"]["most_frequent_missing"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let reply = ok(&ds, &["font", "compose", "--han", "60"]);
    assert_eq!(reply["asked"], 60, "{reply}");
    let rows = reply["characters"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["char"] == first.as_str()), "{reply}");
    let composed = count(&reply["composed"]);
    assert!(composed > 10, "{reply}");
    assert_eq!(count(&reply["lines"]), rows.len());
    if count(&reply["missing_parts"]) > 0 {
        assert!(reply["hint"].as_str().unwrap().contains("parts"), "{reply}");
    }
    let after = ok(&ds, &["font", "coverage", "--limit", "0"]);
    assert!(drawn(&after) > drawn(&before), "{after}");

    // Again: nothing more to do for the characters composed.
    let again = ok(&ds, &["font", "compose", "--han", "海"]);
    assert_eq!(again["unchanged"], 1, "{again}");

    let e = fails(&ds, &["font", "compose", "--han", "abc"]);
    assert_eq!(e["code"], "validation");
    assert!(e["hint"].as_str().unwrap().contains("--han 海品林"), "{e}");
}
