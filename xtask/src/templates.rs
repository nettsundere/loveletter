//! Keep the built-in templates in `crates/loveletter-font/src/template/`
//! in their canonical form.
//!
//! A template is data, and its JSON file is its only source. A person or an
//! agent adds an accented letter, a mark or a whole script there, and the
//! font crate reads the file as it is. `cargo xtask templates` reads back
//! every `*.json` in that directory. It checks that each file is a template:
//! named after its file, with a script, a frame and uniquely named glyphs.
//! Then it writes the file out again the way the files have always been
//! written: one-space indent, with the keys in the order they were read. A
//! file already in that form is left untouched. The command never drops a
//! glyph. Before it touches a file, it proves that what it writes equals
//! what it read. A file that is not a template stops the run before anything
//! is written.
//!
//! The first templates were drawn in Rust (lines, circles and knots,
//! serialised once). That code did its job and remains in git history up to
//! commit fc557a6. A new template starts as JSON, as the Han and kana
//! templates did, and this command keeps it tidy from then on.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Number;

/// Where the built-in templates live, under the workspace root.
const TEMPLATE_DIR: &str = "crates/loveletter-font/src/template";

/// A JSON tree that keeps its keys in file order. `serde_json::Value`
/// sorts them, and a template's keys are in the order that its readers and
/// writers have always used (`name`, `unicodes`, `advance`, `strokes`…). A
/// rewrite must keep that order for the file to come back byte for byte.
#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// The value under `key` of an object; `None` elsewhere.
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Json, D::Error> {
        struct JsonVisitor;

        impl<'de> Visitor<'de> for JsonVisitor {
            type Value = Json;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a JSON value")
            }

            fn visit_unit<E>(self) -> Result<Json, E> {
                Ok(Json::Null)
            }

            fn visit_bool<E>(self, v: bool) -> Result<Json, E> {
                Ok(Json::Bool(v))
            }

            fn visit_i64<E>(self, v: i64) -> Result<Json, E> {
                Ok(Json::Number(v.into()))
            }

            fn visit_u64<E>(self, v: u64) -> Result<Json, E> {
                Ok(Json::Number(v.into()))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Json, E> {
                Number::from_f64(v)
                    .map(Json::Number)
                    .ok_or_else(|| E::custom("a number JSON cannot hold"))
            }

            fn visit_str<E>(self, v: &str) -> Result<Json, E> {
                Ok(Json::String(v.to_owned()))
            }

            fn visit_string<E>(self, v: String) -> Result<Json, E> {
                Ok(Json::String(v))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
                let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Json::Array(items))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
                let mut entries = Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Json::Object(entries))
            }
        }

        deserializer.deserialize_any(JsonVisitor)
    }
}

impl Serialize for Json {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Json::Null => serializer.serialize_unit(),
            Json::Bool(b) => serializer.serialize_bool(*b),
            Json::Number(n) => n.serialize(serializer),
            Json::String(s) => serializer.serialize_str(s),
            Json::Array(items) => items.serialize(serializer),
            Json::Object(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, value) in entries {
                    map.serialize_entry(key, value)?;
                }
                map.end()
            }
        }
    }
}

/// The template files in `dir`, by name (the file stem), in name order.
fn template_files(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let entries = std::fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))?;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .with_context(|| format!("{} has no name", path.display()))?;
            files.push((stem.to_owned(), path.clone()));
        }
    }
    files.sort();
    Ok(files)
}

/// Check that a file has what a template needs, before it is rewritten.
/// Returns the number of its glyphs on success, or else a plain-language
/// reason with a next step.
fn check(name: &str, tree: &Json) -> Result<usize> {
    ensure!(
        matches!(tree, Json::Object(_)),
        "{name}.json does not hold a JSON object; a template is one, with name, script, frame and glyphs"
    );
    let own_name = tree.get("name").and_then(Json::as_str).with_context(|| {
        format!("{name}.json has no \"name\"; set it to \"{name}\", the file's name")
    })?;
    ensure!(
        own_name == name,
        "{name}.json names itself `{own_name}`; a template is named after its file, so set \"name\" to \"{name}\" or rename the file"
    );
    ensure!(
        tree.get("script").and_then(Json::as_str).is_some(),
        "{name}.json has no \"script\"; name the writing system its glyphs belong to (`latin`, `han`)"
    );
    ensure!(
        matches!(tree.get("frame"), Some(Json::Object(_))),
        "{name}.json has no \"frame\"; give the lines its skeletons were drawn to (upm, x_height, cap_height, ascender, descender, pen_width)"
    );
    let glyphs = tree
        .get("glyphs")
        .and_then(Json::as_array)
        .with_context(|| {
            format!("{name}.json has no \"glyphs\" list; a template holds its glyphs there")
        })?;
    let mut seen = BTreeSet::new();
    for (i, glyph) in glyphs.iter().enumerate() {
        let glyph_name = glyph.get("name").and_then(Json::as_str).with_context(|| {
            format!("{name}.json: glyph {i} has no \"name\"; every glyph is named (`a`, `uni4E00`)")
        })?;
        ensure!(
            seen.insert(glyph_name),
            "{name}.json holds two glyphs named `{glyph_name}`; keep one, or rename the other"
        );
    }
    Ok(glyphs.len())
}

/// The text of a template file in canonical form: pretty-printed with a
/// one-space indent, keys in the order they were read, a newline at the end.
fn canonical(tree: &Json) -> Result<String> {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
    tree.serialize(&mut ser)?;
    out.push(b'\n');
    Ok(String::from_utf8(out)?)
}

/// A template file read, checked and ready to be written in canonical form.
struct Checked {
    name: String,
    path: PathBuf,
    read: String,
    canonical: String,
    glyphs: usize,
}

/// Read, check and canonicalise every template file (or those that `names`
/// lists) without writing anything, so a bad file stops the run before a
/// good one is touched.
fn read_all(dir: &Path, names: &[String]) -> Result<Vec<Checked>> {
    let files = template_files(dir)?;
    let known: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    for name in names {
        ensure!(
            known.contains(&name.as_str()),
            "no template file named `{name}` in {}; the templates are: {}",
            dir.display(),
            known.join(", ")
        );
    }
    let mut checked = Vec::new();
    for (name, path) in files {
        if !names.is_empty() && !names.contains(&name) {
            continue;
        }
        let read =
            std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        let tree: Json = serde_json::from_str(&read).with_context(|| {
            format!(
                "{name}.json is not valid JSON; fix the syntax at the line named, then run again"
            )
        })?;
        let glyphs = check(&name, &tree)?;
        let canonical = canonical(&tree)?;
        let back: Json = serde_json::from_str(&canonical)
            .with_context(|| format!("the canonical form of {name}.json does not read back"))?;
        ensure!(
            back == tree,
            "rewriting {name}.json would change what it holds, so nothing was written; this is a bug in `cargo xtask templates`, report it"
        );
        checked.push(Checked {
            name,
            path,
            read,
            canonical,
            glyphs,
        });
    }
    Ok(checked)
}

/// Check the templates and write each in its canonical form: every one,
/// or only those that `names` lists. A file already canonical is not touched;
/// a file that is not a template fails the run before anything is written.
pub fn run(workspace: &Path, names: &[String]) -> Result<()> {
    let dir = workspace.join(TEMPLATE_DIR);
    for template in read_all(&dir, names)? {
        if template.read == template.canonical {
            eprintln!(
                "{}: {} glyphs, already canonical",
                template.name, template.glyphs
            );
            continue;
        }
        // The new file is written beside the template, then moved over it,
        // so a crash during the write leaves the template as it was.
        let fresh = template.path.with_extension("json.new");
        std::fs::write(&fresh, &template.canonical)
            .with_context(|| format!("write {}", fresh.display()))?;
        std::fs::rename(&fresh, &template.path)
            .with_context(|| format!("replace {}", template.path.display()))?;
        eprintln!(
            "{}: {} glyphs, formatting mended",
            template.name, template.glyphs
        );
    }
    Ok(())
}

// These tests check the command's one guarantee: a run keeps every template
// as it is.
// Why not the CLI or the UI: no command or window runs `cargo xtask templates`.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The templates that the font crate ships, in this checkout.
    fn committed_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(|root| root.join(TEMPLATE_DIR))
            .unwrap_or_default()
    }

    /// A workspace holding `files` as its templates.
    fn workspace_with(files: &[(&str, &str)]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(TEMPLATE_DIR);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap();
        }
        tmp
    }

    #[test]
    fn the_committed_templates_survive_a_run_byte_for_byte() {
        let committed = template_files(&committed_dir()).unwrap();
        assert!(committed.len() >= 10, "found {}", committed.len());
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(TEMPLATE_DIR);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, path) in &committed {
            std::fs::copy(path, dir.join(format!("{name}.json"))).unwrap();
        }
        run(tmp.path(), &[]).unwrap();
        let after = template_files(&dir).unwrap();
        assert_eq!(
            after.len(),
            committed.len(),
            "a run wrote or removed a file"
        );
        for ((name, original), (_, rewritten)) in committed.iter().zip(&after) {
            let before = std::fs::read(original).unwrap();
            let now = std::fs::read(rewritten).unwrap();
            assert!(before == now, "{name}.json changed");
        }
    }

    #[test]
    fn a_hand_formatted_template_is_rewritten_without_loss() {
        let text = r#"{"name":"runic-basic","script":"runic","frame":{"upm":1000,"x_height":500,"cap_height":700,"ascender":800,"descender":-250,"pen_width":80},
  "glyphs":[{"name":"fehu","unicodes":["ᚠ"],"advance":600,"strokes":[{"id":"stem","role":"stem","skeleton":"M 100 0 L 100 700.5"}],"anchors":[{"name":"top","x":100.5,"y":720.0}]}]}
"#;
        let tmp = workspace_with(&[("runic-basic.json", text)]);
        let path = tmp.path().join(TEMPLATE_DIR).join("runic-basic.json");
        run(tmp.path(), &[]).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        let before: Json = serde_json::from_str(text).unwrap();
        let after: Json = serde_json::from_str(&written).unwrap();
        assert_eq!(before, after, "the rewrite changed what the file holds");
        assert!(written.starts_with("{\n \"name\": \"runic-basic\",\n \"script\": \"runic\",\n \"frame\": {\n  \"upm\": 1000,"));
        assert!(written.contains("\"x\": 100.5,\n     \"y\": 720.0\n"));
        assert!(written.ends_with("]\n}\n"));
        run(tmp.path(), &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
    }

    #[test]
    fn a_file_that_is_not_a_template_stops_the_run_before_anything_is_written() {
        let good = "{\"name\":\"a-basic\",\"script\":\"a\",\"frame\":{},\"glyphs\":[]}";
        let twice =
            r#"{"name":"b-basic","script":"b","frame":{},"glyphs":[{"name":"x"},{"name":"x"}]}"#;
        let tmp = workspace_with(&[("a-basic.json", good), ("b-basic.json", twice)]);
        let dir = tmp.path().join(TEMPLATE_DIR);
        let err = run(tmp.path(), &[]).unwrap_err().to_string();
        assert!(err.contains("two glyphs named `x`"), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir.join("a-basic.json")).unwrap(),
            good
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("b-basic.json")).unwrap(),
            twice
        );
        for (text, reason) in [
            (
                "{\"name\":\"a-basics\",\"script\":\"a\",\"frame\":{},\"glyphs\":[]}",
                "names itself `a-basics`",
            ),
            (
                "{\"name\":\"a-basic\",\"frame\":{},\"glyphs\":[]}",
                "no \"script\"",
            ),
            (
                "{\"name\":\"a-basic\",\"script\":\"a\",\"glyphs\":[]}",
                "no \"frame\"",
            ),
            (
                "{\"name\":\"a-basic\",\"script\":\"a\",\"frame\":{}}",
                "no \"glyphs\"",
            ),
            (
                "{\"name\":\"a-basic\",\"script\":\"a\",\"frame\":{},\"glyphs\":[{\"advance\":1}]}",
                "glyph 0 has no \"name\"",
            ),
            ("[]", "does not hold a JSON object"),
            ("{\"name\":", "not valid JSON"),
        ] {
            let tmp = workspace_with(&[("a-basic.json", text)]);
            let err = run(tmp.path(), &[]).unwrap_err().to_string();
            assert!(err.contains(reason), "{err}");
        }
    }

    #[test]
    fn only_the_templates_named_are_touched_and_an_unknown_name_is_refused() {
        let loose = "{\"name\":\"a-basic\",\"script\":\"a\",\"frame\":{},\"glyphs\":[]}";
        let tmp = workspace_with(&[
            ("a-basic.json", loose),
            ("b-basic.json", loose.replace("a-basic", "b-basic").as_str()),
        ]);
        let dir = tmp.path().join(TEMPLATE_DIR);
        let err = run(tmp.path(), &["c-basic".to_owned()])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("no template file named `c-basic`") && err.contains("a-basic, b-basic"),
            "{err}"
        );
        run(tmp.path(), &["b-basic".to_owned()]).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("a-basic.json")).unwrap(),
            loose
        );
        assert!(
            std::fs::read_to_string(dir.join("b-basic.json"))
                .unwrap()
                .starts_with("{\n \"name\": \"b-basic\"")
        );
    }
}
