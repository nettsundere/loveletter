//! The command sheet (Font › More Commands…): a form for a command of the
//! CLI, and a view of its reply. The form is drawn from the arguments that
//! `loveletter schema` lists for the command, and the view from the reply
//! itself. Both apps build their sheet from these descriptions. Each maps a
//! [`FieldKind`] to a control of its own platform, so a field described here
//! once appears on every platform.
//!
//! The commands that the sheet serves are the rows of
//! [`crate::command_controls::COMMAND_CONTROLS`] whose control is
//! [`crate::MENU_MORE_COMMANDS`], and the commands of [`ALSO_SERVED`].

use loveletter_ui_text::{tr, trf};
use serde_json::Value;

use crate::command_controls::COMMAND_CONTROLS;

/// What a field holds, and so which control it is: the platform's own
/// control for each kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// A glyph's name: a field that completes the names of the font's
    /// glyphs and starts with the glyph that the window shows.
    Glyph,
    /// A file that the command reads: a field with Choose…, which opens the
    /// open panel.
    OpenPath,
    /// A file that the command writes: a field with Choose…, which opens the
    /// save panel.
    SavePath,
    /// A folder: a field with Choose…, which opens the open panel for
    /// folders.
    Folder,
    /// One of a few values: a menu.
    Choice,
    /// A switch: a check box (a switch row on Linux).
    Flag,
    /// A number: a field that takes only numbers.
    Number,
    /// JSON text, or `@file`: a field in a fixed-width font.
    Json,
    /// Any other text: a field.
    Text,
}

impl FieldKind {
    /// The kind that `schema` names, such as `open_path`. A kind that this
    /// build does not know is text.
    pub fn from_schema(kind: &str) -> FieldKind {
        match kind {
            "glyph" => FieldKind::Glyph,
            "open_path" => FieldKind::OpenPath,
            "save_path" => FieldKind::SavePath,
            "folder" => FieldKind::Folder,
            "choice" => FieldKind::Choice,
            "flag" => FieldKind::Flag,
            "number" => FieldKind::Number,
            "json" => FieldKind::Json,
            _ => FieldKind::Text,
        }
    }

    /// Whether the field is a path that Choose… fills.
    pub fn is_path(self) -> bool {
        matches!(
            self,
            FieldKind::OpenPath | FieldKind::SavePath | FieldKind::Folder
        )
    }
}

/// One field of a command's form: one argument of the command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The parser's name for the argument, such as `components`.
    pub id: String,
    /// The flag that passes it (`--components`), or `None` for an argument
    /// given by its place.
    pub flag: Option<String>,
    pub kind: FieldKind,
    /// The caption beside the control, such as `Components:`.
    pub caption: String,
    /// The name that a screen reader reads for the control: the first
    /// sentence of the argument's help, or the caption without its colon.
    pub name: String,
    /// The argument's whole help, for the tooltip. Empty when it has none.
    pub help: String,
    pub required: bool,
    /// What the command takes when the field is left empty.
    pub default: Option<String>,
    /// The values of a [`FieldKind::Choice`].
    pub choices: Vec<String>,
    /// Whether the field takes several values: separated by spaces, or by
    /// semicolons for paths, unless `delimiter` says otherwise.
    pub many: bool,
    /// The character that separates several values in one, such as `,`.
    pub delimiter: Option<char>,
    /// The fields that the command refuses together with this one, by
    /// their ids: the arguments that this one rules out or that rule it
    /// out, and the others of a group that takes one at most.
    pub conflicts_with: Vec<String>,
    /// What the command needs as well when this field is filled in: each
    /// entry is a set of field ids, and one field of each set must be
    /// filled in.
    pub requires: Vec<Vec<String>>,
}

impl Field {
    /// The identifier of the field's control.
    pub fn identifier(&self) -> String {
        command_sheet_field(&self.id)
    }

    /// The identifier of the field's Choose… button (paths only).
    pub fn choose_identifier(&self) -> String {
        command_sheet_choose(&self.id)
    }

    /// The items of a choice's menu, as they are shown. A choice that the
    /// command can do without starts with [`default_item`], which leaves
    /// the argument out, unless the command names its default.
    pub fn menu_items(&self) -> Vec<String> {
        let mut items = Vec::new();
        if self.leaves_out_first() {
            items.push(default_item().to_owned());
        }
        items.extend(self.choices.iter().cloned());
        items
    }

    /// The place in [`Field::menu_items`] that the menu starts on.
    pub fn menu_start(&self) -> usize {
        let offset = usize::from(self.leaves_out_first());
        self.default
            .as_ref()
            .and_then(|d| self.choices.iter().position(|c| c == d))
            .map_or(0, |i| i + offset)
    }

    /// The value of the item at `index` of [`Field::menu_items`]: empty for
    /// the item that leaves the argument out.
    pub fn menu_value(&self, index: usize) -> String {
        let offset = usize::from(self.leaves_out_first());
        if index < offset {
            return String::new();
        }
        self.choices
            .get(index - offset)
            .cloned()
            .unwrap_or_default()
    }

    fn leaves_out_first(&self) -> bool {
        !self.required && self.default.is_none()
    }

    /// Whether the field holds a value that goes to the command: a switch
    /// that is on, or text other than the command's own default. A field
    /// left at its default is left out of the command line, so it rules out
    /// nothing.
    pub fn is_filled(&self, value: &FieldValue) -> bool {
        match value {
            FieldValue::On(on) => *on,
            FieldValue::Text(text) => {
                let text = text.trim();
                !text.is_empty() && self.default.as_deref() != Some(text)
            }
        }
    }

    /// The field's tooltip: its help, and how to fill it in.
    pub fn tooltip(&self) -> String {
        let placeholder = self.placeholder();
        match (self.help.is_empty(), placeholder.is_empty()) {
            (true, _) => placeholder,
            (false, true) => self.help.clone(),
            (false, false) => format!("{}\n{placeholder}", self.help),
        }
    }

    /// The grey text in an empty field: what the command takes when the
    /// field is left empty, or how to write several values.
    pub fn placeholder(&self) -> String {
        if let Some(default) = &self.default {
            return trf!("Default: {}", default);
        }
        if self.many {
            return match (self.delimiter, self.kind.is_path()) {
                (Some(','), _) => tr!("Separate the values with commas").to_owned(),
                (_, true) => tr!("Separate the paths with semicolons").to_owned(),
                _ => tr!("Separate the values with spaces").to_owned(),
            };
        }
        if self.kind == FieldKind::Json {
            return tr!("JSON, or @ and a file that holds it").to_owned();
        }
        if self.required {
            return tr!("Required").to_owned();
        }
        String::new()
    }
}

/// The first item of a choice's menu that leaves the argument out, so the
/// command takes its own default.
pub fn default_item() -> &'static str {
    tr!("Default")
}

/// What a person put in a field: text (for a choice, the value of the item
/// chosen; see [`Field::menu_value`]) or a switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    Text(String),
    On(bool),
}

/// Why the form cannot run yet, in words for people, and the field to fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldProblem {
    /// The identifier of the field's control, so the app can put the
    /// keyboard there.
    pub field: String,
    pub message: String,
}

/// The form of one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandForm {
    /// The command as the CLI names it, such as `glyph set-components`.
    pub command: String,
    /// The first sentence of the command's description: the name that the
    /// sheet lists it by.
    pub title: String,
    /// The command's whole description.
    pub description: String,
    /// Whether the command changes the font. Such a command is one undo
    /// step, and the sheet offers Preview, which runs it with `--dry-run`.
    pub changes_font: bool,
    pub fields: Vec<Field>,
    /// The sets of fields of which the command needs one filled in, by
    /// their ids: a group that the command needs, or an argument with the
    /// ones that can stand in for it.
    pub needs_one_of: Vec<Vec<String>>,
}

impl CommandForm {
    /// The form of the command that this row of `schema`'s `commands`
    /// describes, or `None` when the row is not one.
    pub fn from_row(row: &Value) -> Option<CommandForm> {
        let name = row.get("name")?.as_str()?;
        let description = row.get("description")?.as_str()?.to_owned();
        let command = command_name(name);
        let glyph_command = command.starts_with("glyph ");
        let arguments: &[Value] = row
            .get("arguments")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice);
        let mut fields: Vec<Field> = arguments
            .iter()
            .filter_map(|a| field_from(a, glyph_command))
            .collect();
        let needs_one_of = tie_fields(&mut fields, arguments, row.get("groups"));
        Some(CommandForm {
            command,
            title: first_sentence(&description),
            description,
            changes_font: row.get("mutating").and_then(Value::as_bool) == Some(true),
            fields,
            needs_one_of,
        })
    }

    /// For each field, why it is greyed out now, or `None` when it can be
    /// filled in: a filled field rules it out. A filled field is never
    /// greyed out, so a person can always clear it.
    pub fn ruled_out(&self, values: &[FieldValue]) -> Vec<Option<String>> {
        let filled = self.filled(values);
        self.fields
            .iter()
            .enumerate()
            .map(|(at, field)| {
                if filled[at] {
                    return None;
                }
                self.fields
                    .iter()
                    .enumerate()
                    .find(|(other, f)| filled[*other] && field.conflicts_with.contains(&f.id))
                    .map(|(_, by)| {
                        trf!(
                            "Not with {}: the command takes one or the other.",
                            caption_word(by)
                        )
                    })
            })
            .collect()
    }

    fn filled(&self, values: &[FieldValue]) -> Vec<bool> {
        self.fields
            .iter()
            .enumerate()
            .map(|(at, field)| values.get(at).is_some_and(|v| field.is_filled(v)))
            .collect()
    }

    fn field(&self, id: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.id == id)
    }

    /// The captions of the fields of a set, as a sentence lists them.
    fn captions(&self, ids: &[String]) -> String {
        ids.iter()
            .filter_map(|id| self.field(id))
            .map(caption_word)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The first combination of filled fields that the command would
    /// refuse: two that rule each other out, a set of which none is filled
    /// in, or a field without the field that it needs.
    fn combination_problem(&self, values: &[FieldValue]) -> Option<FieldProblem> {
        let filled = self.filled(values);
        let is_filled = |id: &str| {
            self.fields
                .iter()
                .position(|f| f.id == id)
                .is_some_and(|at| filled[at])
        };
        for (at, field) in self.fields.iter().enumerate() {
            if !filled[at] {
                continue;
            }
            if let Some(other) = self.fields[..at]
                .iter()
                .enumerate()
                .find(|(before, f)| filled[*before] && field.conflicts_with.contains(&f.id))
                .map(|(_, f)| f)
            {
                return Some(FieldProblem {
                    field: field.identifier(),
                    message: trf!(
                        "{} and {} rule each other out. Clear one of them.",
                        caption_word(other),
                        caption_word(field)
                    ),
                });
            }
        }
        for set in &self.needs_one_of {
            if !set.iter().any(|id| is_filled(id)) {
                return Some(FieldProblem {
                    field: command_sheet_field(&set[0]),
                    message: trf!("The command needs one of these: {}.", self.captions(set)),
                });
            }
        }
        for (at, field) in self.fields.iter().enumerate() {
            if !filled[at] {
                continue;
            }
            for set in &field.requires {
                if !set.iter().any(|id| is_filled(id)) {
                    let message = if set.len() == 1 {
                        trf!(
                            "{} needs {} as well.",
                            caption_word(field),
                            self.captions(set)
                        )
                    } else {
                        trf!(
                            "{} needs one of these as well: {}.",
                            caption_word(field),
                            self.captions(set)
                        )
                    };
                    return Some(FieldProblem {
                        field: command_sheet_field(&set[0]),
                        message,
                    });
                }
            }
        }
        None
    }

    /// The values that the form starts with: each field's default (the
    /// command's own, or nothing), and in a field for one glyph the glyph
    /// that the window shows.
    pub fn start_values(&self, glyph: Option<&str>) -> Vec<FieldValue> {
        self.fields
            .iter()
            .map(|field| match field.kind {
                FieldKind::Flag => FieldValue::On(false),
                FieldKind::Choice => FieldValue::Text(field.menu_value(field.menu_start())),
                FieldKind::Glyph if !field.many => {
                    FieldValue::Text(glyph.unwrap_or_default().to_owned())
                }
                _ => FieldValue::Text(String::new()),
            })
            .collect()
    }

    /// The words to run the command with, after `loveletter` and the flags
    /// that every command takes: the command's own words, the arguments
    /// given by their place, then the flags. Or the first field to fix.
    /// `values` are in the order of [`CommandForm::fields`].
    pub fn command_line(&self, values: &[FieldValue]) -> Result<Vec<String>, FieldProblem> {
        let mut places = Vec::new();
        let mut flags = Vec::new();
        for (index, field) in self.fields.iter().enumerate() {
            let value = values
                .get(index)
                .cloned()
                .unwrap_or(FieldValue::Text(String::new()));
            let problem = |message: String| FieldProblem {
                field: field.identifier(),
                message,
            };
            let text = match value {
                FieldValue::On(on) => {
                    if on && let Some(flag) = &field.flag {
                        flags.push(flag.clone());
                    }
                    continue;
                }
                FieldValue::Text(text) => text.trim().to_owned(),
            };
            // The command takes its default when the argument is left out,
            // and a default left out rules nothing out.
            if text.is_empty() || field.default.as_deref() == Some(text.as_str()) {
                if field.required && text.is_empty() {
                    return Err(problem(trf!(
                        "Fill in {}: the command needs it.",
                        caption_word(field)
                    )));
                }
                continue;
            }
            let values = field_values(field, &text);
            for value in &values {
                check_value(field, value).map_err(problem)?;
            }
            match &field.flag {
                Some(flag) => {
                    for value in values {
                        flags.push(flag.clone());
                        flags.push(value);
                    }
                }
                None => places.extend(values),
            }
        }
        if let Some(problem) = self.combination_problem(values) {
            return Err(problem);
        }
        let mut line: Vec<String> = self.command.split(' ').map(str::to_owned).collect();
        // A value that starts with a hyphen would read as a flag: `--` says
        // that only arguments given by their place follow.
        if places.iter().any(|p| p.starts_with('-')) {
            line.extend(flags);
            line.push("--".to_owned());
            line.extend(places);
        } else {
            line.extend(places);
            line.extend(flags);
        }
        Ok(line)
    }
}

/// The values of a field as the command line takes them: one value, or one
/// per item of a list.
fn field_values(field: &Field, text: &str) -> Vec<String> {
    if !field.many || field.delimiter.is_some() {
        return vec![text.to_owned()];
    }
    if field.kind.is_path() {
        text.split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        text.split_whitespace().map(str::to_owned).collect()
    }
}

/// Refuse a value that the command would refuse, in words that say what to
/// write instead.
fn check_value(field: &Field, value: &str) -> Result<(), String> {
    match field.kind {
        FieldKind::Number => {
            let parts: Vec<&str> = match field.delimiter {
                Some(d) => value.split(d).map(str::trim).collect(),
                None => vec![value],
            };
            if parts
                .iter()
                .all(|p| p.parse::<f64>().is_ok_and(f64::is_finite))
            {
                Ok(())
            } else {
                Err(trf!(
                    "Write {} as a number, like 12 or 0.5.",
                    caption_word(field)
                ))
            }
        }
        // Only what looks like JSON is read as JSON: `@file`, `@-` and words
        // such as `none` go to the command as they are.
        FieldKind::Json if value.starts_with(['[', '{']) => serde_json::from_str::<Value>(value)
            .map(|_| ())
            .map_err(|e| trf!("{} is not JSON: {}.", caption_word(field), e)),
        FieldKind::Choice if !field.choices.iter().any(|c| c == value) => {
            Err(trf!("Choose {} from the menu.", caption_word(field)))
        }
        _ => Ok(()),
    }
}

/// The caption without its colon, as a sentence names the field.
fn caption_word(field: &Field) -> String {
    field.caption.trim_end_matches([':', '：']).to_owned()
}

/// The field for one argument that `schema` lists, or `None` for a row
/// that is not an argument.
fn field_from(argument: &Value, glyph_command: bool) -> Option<Field> {
    let id = argument.get("id")?.as_str()?.to_owned();
    let kind = FieldKind::from_schema(argument.get("kind")?.as_str()?);
    let text = |key: &str| argument.get(key).and_then(Value::as_str).map(str::to_owned);
    let help = text("help").unwrap_or_default();
    let caption = caption_for(&id, kind, glyph_command, text("label").as_deref());
    let name = if help.is_empty() {
        caption.trim_end_matches(':').to_owned()
    } else {
        first_sentence(&help).trim_end_matches('.').to_owned()
    };
    Some(Field {
        flag: text("flag"),
        kind,
        name,
        caption,
        help,
        required: argument.get("required").and_then(Value::as_bool) == Some(true),
        default: text("default").filter(|d| !d.is_empty()),
        choices: argument
            .get("choices")
            .and_then(Value::as_array)
            .map(|c| {
                c.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        many: argument.get("many").and_then(Value::as_bool) == Some(true),
        delimiter: text("delimiter").and_then(|d| d.chars().next()),
        conflicts_with: ids(argument.get("conflicts_with")),
        requires: ids(argument.get("requires"))
            .into_iter()
            .map(|id| vec![id])
            .collect(),
        id,
    })
}

/// The ids that a list of `schema` holds.
fn ids(list: Option<&Value>) -> Vec<String> {
    list.and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Ties the fields together as the row's arguments and groups say, and
/// gives the sets of fields of which the command needs one. A group that
/// takes one at most rules out its other fields once one is filled in; a
/// field that needs a group needs any one of its fields. Ids that name no
/// field of the form (a flag that every command takes) are left out.
fn tie_fields(
    fields: &mut [Field],
    arguments: &[Value],
    groups: Option<&Value>,
) -> Vec<Vec<String>> {
    let known: Vec<String> = fields.iter().map(|f| f.id.clone()).collect();
    let groups: Vec<(String, Vec<String>, bool, bool)> = groups
        .and_then(Value::as_array)
        .map(|groups| {
            groups
                .iter()
                .filter_map(|g| {
                    Some((
                        g.get("id")?.as_str()?.to_owned(),
                        ids(g.get("arguments"))
                            .into_iter()
                            .filter(|id| known.contains(id))
                            .collect::<Vec<_>>(),
                        g.get("required").and_then(Value::as_bool) == Some(true),
                        g.get("multiple").and_then(Value::as_bool) == Some(true),
                    ))
                })
                .filter(|(_, members, _, _)| !members.is_empty())
                .collect()
        })
        .unwrap_or_default();
    for field in fields.iter_mut() {
        for (_, members, _, multiple) in &groups {
            if !multiple && members.contains(&field.id) {
                for other in members.iter().filter(|m| **m != field.id) {
                    if !field.conflicts_with.contains(other) {
                        field.conflicts_with.push(other.clone());
                    }
                }
            }
        }
        field.conflicts_with.retain(|id| known.contains(id));
        field.requires = std::mem::take(&mut field.requires)
            .into_iter()
            .filter_map(|set| {
                let id = set.first()?;
                match groups.iter().find(|(g, ..)| g == id) {
                    Some((_, members, ..)) => Some(members.clone()),
                    None => known.contains(id).then(|| set.clone()),
                }
            })
            .collect();
    }
    let mut needs: Vec<Vec<String>> = groups
        .iter()
        .filter(|(_, _, required, _)| *required)
        .map(|(_, members, ..)| members.clone())
        .collect();
    for argument in arguments {
        let Some(id) = argument.get("id").and_then(Value::as_str) else {
            continue;
        };
        let unless = ids(argument.get("required_unless"));
        if unless.is_empty() || !known.iter().any(|k| k == id) {
            continue;
        }
        let mut set = vec![id.to_owned()];
        set.extend(unless.into_iter().filter(|u| known.contains(u)));
        if !needs.iter().any(|n| same_set(n, &set)) {
            needs.push(set);
        }
    }
    needs
}

fn same_set(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|x| b.contains(x))
}

/// The caption of an argument: the label that `schema` gives it when it has
/// one, else its name in words, with a capital and a colon. The glyph that a
/// `glyph` command acts on is captioned Glyph.
fn caption_for(id: &str, kind: FieldKind, glyph_command: bool, label: Option<&str>) -> String {
    if let Some(label) = label {
        return format!("{label}:");
    }
    let words = match (id, kind) {
        ("name", FieldKind::Glyph) if glyph_command => "glyph".to_owned(),
        ("names", FieldKind::Glyph) if glyph_command => "glyphs".to_owned(),
        _ => id.replace('_', " "),
    };
    let mut chars = words.chars();
    let mut caption: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    caption.push(':');
    caption
}

/// The words of a row of the command table that name its command: those
/// before its arguments. A word of choices (`font join on|off`) counts by
/// its first choice, as [`crate::command_controls`] names commands.
pub fn command_name(row: &str) -> String {
    let mut words = Vec::new();
    for word in row.split_whitespace() {
        if word.starts_with(['<', '-', '[', '|']) {
            break;
        }
        if let Some((first, _)) = word.split_once('|') {
            words.push(first);
            break;
        }
        words.push(word);
    }
    words.join(" ")
}

/// The first sentence of a description, without its full stop. A sentence
/// ends at a full stop (or `!`, `?`) that a space or the end follows. A stop
/// inside a word (`.ufo`, `0.5`) does not end it, and neither does one after
/// an abbreviation (`e.g.`) or a single letter.
pub fn first_sentence(text: &str) -> String {
    let text = text.trim();
    let mut word_start = 0;
    for (at, c) in text.char_indices() {
        if c.is_whitespace() {
            word_start = at + c.len_utf8();
            continue;
        }
        if !matches!(c, '.' | '!' | '?') {
            continue;
        }
        let rest = &text[at + c.len_utf8()..];
        if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            continue;
        }
        let word = &text[word_start..at];
        if word.contains('.') || word.chars().count() == 1 {
            continue;
        }
        return text[..at].to_owned();
    }
    text.trim_end_matches('.').to_owned()
}

/// The commands that have a menu item of their own and that the sheet
/// serves as well. The menu item runs the command without arguments. The
/// sheet's form offers the arguments that the menu item cannot: for `font
/// redraw`, Preview and the file of the sheet that shows each changed glyph
/// before and after.
pub const ALSO_SERVED: &[&str] = &["font redraw"];

/// The commands that the sheet serves, in the order of the command table.
pub fn served_commands() -> impl Iterator<Item = &'static str> {
    COMMAND_CONTROLS
        .iter()
        .filter(|row| {
            row.control == crate::MENU_MORE_COMMANDS || ALSO_SERVED.contains(&row.command)
        })
        .map(|row| row.command)
}

/// The forms of the commands that the sheet serves, from the reply of
/// `loveletter schema`, in the order of the command table. A served command
/// that this build of the CLI lacks is left out. A command that the table
/// lists in several rows (`shape` for a line and `shape --vertical` for a
/// column) is one form: titled by its first row, described by all of them.
pub fn served_forms(schema: &Value) -> Vec<CommandForm> {
    let rows: Vec<CommandForm> = schema
        .get("commands")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(CommandForm::from_row).collect())
        .unwrap_or_default();
    served_commands()
        .filter_map(|served| {
            let mut same = rows.iter().filter(|f| f.command == served);
            let mut form = same.next()?.clone();
            for other in same {
                if !form.description.contains(&other.description) {
                    form.description.push_str("\n\n");
                    form.description.push_str(&other.description);
                }
                form.changes_font |= other.changes_font;
            }
            Some(form)
        })
        .collect()
}

/// One part of the view of a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyPart {
    /// A value with its label. `depth` is how deep inside the reply it
    /// sits, for the indent.
    Row {
        identifier: String,
        label: String,
        value: String,
        depth: usize,
    },
    /// The label of the rows below it: an object inside the reply.
    Heading { label: String, depth: usize },
    /// A list of records, one row each.
    Table {
        identifier: String,
        label: String,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    /// A picture that the command wrote, with words that say what it shows.
    Picture {
        identifier: String,
        label: String,
        path: String,
        alt: String,
    },
}

/// What a reply shows: its parts, then the next step that the command
/// suggests, if any.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplyView {
    pub parts: Vec<ReplyPart>,
    pub next_step: Option<String>,
    /// How many values of the reply the view leaves out, past
    /// [`REPLY_PARTS`]: a sheet stays quick to draw and to read, and the
    /// CLI gives the whole reply.
    pub left_out: usize,
}

/// The most parts that a reply view holds. A table counts as one part,
/// however many rows it has, since the platform's table draws only the rows
/// in view.
pub const REPLY_PARTS: usize = 400;

/// The view of a command's reply (the `result` of its envelope).
pub fn reply_view(result: &Value) -> ReplyView {
    let mut view = ReplyView::default();
    match result {
        Value::Object(_) => add_object(&mut view, result, "", 0),
        other => add_value(&mut view, "reply", tr!("Reply"), other, "", 0),
    }
    if view.parts.len() > REPLY_PARTS {
        view.left_out = view.parts.len() - REPLY_PARTS;
        view.parts.truncate(REPLY_PARTS);
    }
    view
}

/// The line under a reply that the view cut short.
pub fn left_out_line(left_out: usize) -> String {
    trf!(
        "{} more values are left out here. The command in a terminal shows them all.",
        left_out
    )
}

fn add_object(view: &mut ReplyView, object: &Value, path: &str, depth: usize) {
    let Some(map) = object.as_object() else {
        return;
    };
    for (key, value) in map {
        if key == "next_step" && depth == 0 {
            if let Some(step) = value.as_str() {
                view.next_step = Some(loveletter_ui_text::message(step));
            }
            continue;
        }
        let label = label_of(key);
        add_value(view, key, &label, value, path, depth);
    }
}

fn add_value(
    view: &mut ReplyView,
    key: &str,
    label: &str,
    value: &Value,
    path: &str,
    depth: usize,
) {
    let path = if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    };
    match value {
        Value::Object(map) if !map.is_empty() => {
            view.parts.push(ReplyPart::Heading {
                label: label.to_owned(),
                depth,
            });
            add_object(view, value, &path, depth + 1);
        }
        Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => {
            let mut columns: Vec<String> = Vec::new();
            for item in items {
                if let Some(map) = item.as_object() {
                    for key in map.keys() {
                        if !columns.contains(key) {
                            columns.push(key.clone());
                        }
                    }
                }
            }
            let rows = items
                .iter()
                .map(|item| {
                    columns
                        .iter()
                        .map(|c| item.get(c).map(cell_text).unwrap_or_default())
                        .collect()
                })
                .collect();
            view.parts.push(ReplyPart::Table {
                identifier: command_sheet_reply_table(&path),
                label: label.to_owned(),
                columns: columns.iter().map(|c| label_of(c)).collect(),
                rows,
            });
        }
        Value::String(text) if is_picture(text) => {
            let file = std::path::Path::new(text)
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_else(|| text.clone());
            view.parts.push(ReplyPart::Picture {
                identifier: command_sheet_reply_picture(&path),
                label: label.to_owned(),
                path: text.clone(),
                alt: trf!("The picture that the command wrote: {}", file),
            });
            view.parts.push(ReplyPart::Row {
                identifier: command_sheet_reply_row(&path),
                label: label.to_owned(),
                value: text.clone(),
                depth,
            });
        }
        _ => view.parts.push(ReplyPart::Row {
            identifier: command_sheet_reply_row(&path),
            label: label.to_owned(),
            value: reply_text(value),
            depth,
        }),
    }
}

/// Whether a string of a reply is a picture that the command wrote.
fn is_picture(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    std::path::Path::new(text).is_absolute()
        && [".png", ".jpg", ".jpeg"].iter().any(|e| lower.ends_with(e))
}

/// A key of a reply in words: `x_height` is `X height`.
fn label_of(key: &str) -> String {
    let words = key.replace('_', " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A value of a reply as a row shows it. A number is written the way the
/// sheets write one (`-85`, `12.5`), a string as it is, a list as its items
/// with commas, and nothing as a dash.
pub fn reply_text(value: &Value) -> String {
    match value {
        Value::Null => "\u{2014}".to_owned(),
        Value::Bool(true) => tr!("Yes").to_owned(),
        Value::Bool(false) => tr!("No").to_owned(),
        Value::Number(n) => match n.as_f64() {
            Some(v) if v.fract() == 0.0 && v.abs() < 1e15 => format!("{}", v as i64),
            Some(v) => format!("{v}"),
            None => n.to_string(),
        },
        Value::String(s) => s.clone(),
        Value::Array(items) if items.is_empty() => tr!("None").to_owned(),
        Value::Array(items) => items.iter().map(cell_text).collect::<Vec<_>>().join(", "),
        Value::Object(map) if map.is_empty() => tr!("None").to_owned(),
        Value::Object(_) => value.to_string(),
    }
}

/// A value in a cell of a table: a scalar as a row shows it, anything
/// larger as its JSON.
fn cell_text(value: &Value) -> String {
    match value {
        Value::Object(_) | Value::Array(_) if !is_empty(value) => value.to_string(),
        _ => reply_text(value),
    }
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.is_empty(),
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

/// What the sheet says when a command refused: its message, and the next
/// step that it suggests, both in the app's language.
pub fn error_view(error: &Value) -> (String, Option<String>) {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .map(loveletter_ui_text::message)
        .unwrap_or_else(|| tr!("The command failed.").to_owned());
    let next_step = error
        .get("hint")
        .and_then(Value::as_str)
        .map(loveletter_ui_text::message);
    (message, next_step)
}

/// The line under the reply once a command ran: what ran, and for a
/// preview that nothing was saved.
pub fn ran_line(line: &[String], preview: bool) -> String {
    let shown = shell_words(line);
    if preview {
        trf!("Previewed loveletter {}. Nothing was saved.", shown)
    } else {
        trf!("Ran loveletter {}.", shown)
    }
}

/// The line while a command runs.
pub fn running_line(command: &str) -> String {
    trf!("Running loveletter {}\u{2026}", command)
}

/// The line once Cancel stopped a command.
pub fn stopped_line(command: &str) -> String {
    trf!("Stopped loveletter {}. The font is as it was.", command)
}

/// The words of a command line as a person would type them in a shell: a
/// word with a space or a quote in it goes in single quotes.
pub fn shell_words(line: &[String]) -> String {
    line.iter()
        .map(|word| {
            let plain = !word.is_empty()
                && word
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_./@:,+=%".contains(c));
            if plain {
                word.clone()
            } else {
                format!("'{}'", word.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The identifier of a command's row in the list of commands, where the
/// platform lists them as rows (Linux): `command-sheet-command-font-info`.
pub fn command_sheet_command_row(command: &str) -> String {
    format!("command-sheet-command-{}", command.replace(' ', "-"))
}

/// The identifier of the control of a field, by the argument's id.
pub fn command_sheet_field(id: &str) -> String {
    format!("command-sheet-field-{id}")
}

/// The identifier of the Choose… button of a path field.
pub fn command_sheet_choose(id: &str) -> String {
    format!("command-sheet-choose-{id}")
}

/// The identifier of the label that shows a value of the reply, by its
/// place in the reply: `metrics.upm`.
pub fn command_sheet_reply_row(path: &str) -> String {
    format!("command-sheet-reply-{path}")
}

/// The identifier of the table that shows a list of records of the reply.
pub fn command_sheet_reply_table(path: &str) -> String {
    format!("command-sheet-table-{path}")
}

/// The identifier of a picture of the reply.
pub fn command_sheet_reply_picture(path: &str) -> String {
    format!("command-sheet-picture-{path}")
}

// Why not the CLI or the UI: the CLI knows nothing of forms, and a blackbox
// run sees one platform's controls only. These rules turn one schema row
// into the fields and the command line that both apps (and the Windows app
// to come) share, so they are checked once here.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row() -> Value {
        json!({
            "name": "glyph set-components <name> --components <json>",
            "description": "Build the glyph from other glyphs, each placed by a transform (JSON array of {base, transform}, @file, @-). None clears it.",
            "mutating": true,
            "arguments": [
                {"id": "name", "flag": null, "position": 1, "kind": "glyph", "help": "",
                 "value_name": "NAME", "required": true, "default": null, "choices": [],
                 "many": false, "delimiter": null},
                {"id": "components", "flag": "--components", "position": null, "kind": "json",
                 "help": "The parts, as a JSON array of {base, transform}. Or @file.",
                 "value_name": "COMPONENTS", "required": true, "default": null, "choices": [],
                 "many": false, "delimiter": null},
                {"id": "scale", "flag": "--scale", "position": null, "kind": "number",
                 "help": "", "value_name": "SCALE", "required": false, "default": "1",
                 "choices": [], "many": false, "delimiter": null},
                {"id": "kind", "flag": "--kind", "position": null, "kind": "choice",
                 "help": "", "value_name": "KIND", "required": false, "default": null,
                 "choices": ["liga", "calt"], "many": false, "delimiter": null},
                {"id": "redraw", "flag": "--redraw", "position": null, "kind": "flag",
                 "help": "Draw it again.", "value_name": null, "required": false,
                 "default": null, "choices": [], "many": false, "delimiter": null}
            ]
        })
    }

    #[test]
    fn a_row_of_the_schema_becomes_a_form() {
        let form = CommandForm::from_row(&row()).unwrap();
        assert_eq!(form.command, "glyph set-components");
        assert_eq!(
            form.title,
            "Build the glyph from other glyphs, each placed by a transform (JSON array of {base, transform}, @file, @-)"
        );
        assert!(form.changes_font);
        let captions: Vec<&str> = form.fields.iter().map(|f| f.caption.as_str()).collect();
        assert_eq!(
            captions,
            ["Glyph:", "Components:", "Scale:", "Kind:", "Redraw:"]
        );
        // The accessible name: the first sentence of the help, else the caption.
        assert_eq!(form.fields[0].name, "Glyph");
        assert_eq!(
            form.fields[1].name,
            "The parts, as a JSON array of {base, transform}"
        );
        assert_eq!(
            form.fields[1].identifier(),
            "command-sheet-field-components"
        );
        assert_eq!(form.fields[2].placeholder(), "Default: 1");
    }

    #[test]
    fn the_form_starts_with_the_glyph_in_view_and_the_defaults() {
        let form = CommandForm::from_row(&row()).unwrap();
        let values = form.start_values(Some("a"));
        assert_eq!(values[0], FieldValue::Text("a".into()));
        assert_eq!(values[1], FieldValue::Text(String::new()));
        assert_eq!(values[3], FieldValue::Text(String::new()));
        assert_eq!(values[4], FieldValue::On(false));
        // A choice that the command can do without starts on Default.
        assert_eq!(form.fields[3].menu_items(), ["Default", "liga", "calt"]);
        assert_eq!(form.fields[3].menu_value(0), "");
        assert_eq!(form.fields[3].menu_value(2), "calt");
    }

    #[test]
    fn the_values_become_the_command_line() {
        let form = CommandForm::from_row(&row()).unwrap();
        let line = form
            .command_line(&[
                FieldValue::Text("a".into()),
                FieldValue::Text("[]".into()),
                FieldValue::Text(String::new()),
                FieldValue::Text("calt".into()),
                FieldValue::On(true),
            ])
            .unwrap();
        assert_eq!(
            line,
            [
                "glyph",
                "set-components",
                "a",
                "--components",
                "[]",
                "--kind",
                "calt",
                "--redraw"
            ]
        );
        // A glyph named with a hyphen first is still a glyph, not a flag.
        let line = form
            .command_line(&[
                FieldValue::Text("-x".into()),
                FieldValue::Text("@parts.json".into()),
            ])
            .unwrap();
        assert_eq!(
            line,
            [
                "glyph",
                "set-components",
                "--components",
                "@parts.json",
                "--",
                "-x"
            ]
        );
    }

    #[test]
    fn the_form_refuses_what_the_command_would_refuse() {
        let form = CommandForm::from_row(&row()).unwrap();
        let missing = form
            .command_line(&[FieldValue::Text("a".into())])
            .unwrap_err();
        assert_eq!(missing.field, "command-sheet-field-components");
        assert_eq!(missing.message, "Fill in Components: the command needs it.");
        let not_json = form
            .command_line(&[FieldValue::Text("a".into()), FieldValue::Text("[{".into())])
            .unwrap_err();
        assert!(
            not_json.message.starts_with("Components is not JSON"),
            "{not_json:?}"
        );
        let not_a_number = form
            .command_line(&[
                FieldValue::Text("a".into()),
                FieldValue::Text("[]".into()),
                FieldValue::Text("big".into()),
            ])
            .unwrap_err();
        assert_eq!(not_a_number.field, "command-sheet-field-scale");
        assert_eq!(
            not_a_number.message,
            "Write Scale as a number, like 12 or 0.5."
        );
    }

    /// `font join style`'s shape: a switch that rules out the numbers,
    /// a pair that needs each other, a field that `--all` stands in for,
    /// and a group of which the command needs one, one at most.
    fn tied_row() -> Value {
        let argument = |id: &str, kind: &str, extra: Value| {
            let mut a = json!({"id": id, "flag": format!("--{id}"), "kind": kind, "help": "",
                "required": false, "default": null, "choices": [], "many": false,
                "delimiter": null, "conflicts_with": [], "requires": [], "required_unless": []});
            for (k, v) in extra.as_object().unwrap() {
                a[k] = v.clone();
            }
            a
        };
        json!({
            "name": "x", "description": "X.", "mutating": false,
            "arguments": [
                argument("low", "number", json!({"conflicts_with": ["reset"], "default": "0"})),
                argument("reset", "flag", json!({"conflicts_with": ["low"]})),
                argument("of", "glyph", json!({"requires": ["position"]})),
                argument("position", "text", json!({"requires": ["of"]})),
                argument("names", "text", json!({"required_unless": ["all"], "conflicts_with": ["all"]})),
                argument("all", "flag", json!({"conflicts_with": ["names"]})),
                argument("ops", "json", json!({})),
                argument("commands", "json", json!({}))
            ],
            "groups": [{"id": "changes", "arguments": ["ops", "commands"],
                        "required": true, "multiple": false}]
        })
    }

    fn values(pairs: &[(&str, FieldValue)], form: &CommandForm) -> Vec<FieldValue> {
        form.fields
            .iter()
            .map(|f| {
                pairs
                    .iter()
                    .find(|(id, _)| *id == f.id)
                    .map(|(_, v)| v.clone())
                    .unwrap_or(match f.kind {
                        FieldKind::Flag => FieldValue::On(false),
                        _ => FieldValue::Text(String::new()),
                    })
            })
            .collect()
    }

    #[test]
    fn a_filled_field_greys_out_the_fields_that_it_rules_out() {
        let form = CommandForm::from_row(&tied_row()).unwrap();
        let at = |id: &str| form.fields.iter().position(|f| f.id == id).unwrap();
        // Nothing filled in rules nothing out.
        let none = form.ruled_out(&values(&[], &form));
        assert!(none.iter().all(Option::is_none), "{none:?}");
        // Reset greys out the number, and says why.
        let reset = form.ruled_out(&values(&[("reset", FieldValue::On(true))], &form));
        assert_eq!(
            reset[at("low")].as_deref(),
            Some("Not with Reset: the command takes one or the other.")
        );
        assert_eq!(reset[at("reset")], None);
        // A number at its default goes nowhere, so it rules out nothing.
        let default = form.ruled_out(&values(&[("low", FieldValue::Text("0".into()))], &form));
        assert_eq!(default[at("reset")], None);
        let low = form.ruled_out(&values(&[("low", FieldValue::Text("120".into()))], &form));
        assert!(low[at("reset")].is_some());
        // A group that takes one at most rules out the others of it.
        let ops = form.ruled_out(&values(&[("ops", FieldValue::Text("[]".into()))], &form));
        assert!(ops[at("commands")].is_some());
        assert_eq!(ops[at("ops")], None);
    }

    #[test]
    fn the_form_refuses_a_combination_that_the_command_would_refuse() {
        let form = CommandForm::from_row(&tied_row()).unwrap();
        let ops = ("ops", FieldValue::Text("[]".into()));
        let all = ("all", FieldValue::On(true));
        // A set of which the command needs one: the group, and a field that
        // --all stands in for.
        let problem = form
            .command_line(&values(std::slice::from_ref(&all), &form))
            .unwrap_err();
        assert_eq!(problem.field, "command-sheet-field-ops");
        assert_eq!(
            problem.message,
            "The command needs one of these: Ops, Commands."
        );
        let problem = form
            .command_line(&values(std::slice::from_ref(&ops), &form))
            .unwrap_err();
        assert_eq!(problem.field, "command-sheet-field-names");
        assert_eq!(
            problem.message,
            "The command needs one of these: Names, All."
        );
        assert!(
            form.command_line(&values(&[ops.clone(), all.clone()], &form))
                .is_ok()
        );
        // A field without the field that it needs.
        let of = ("of", FieldValue::Text("a".into()));
        let problem = form
            .command_line(&values(&[ops.clone(), all.clone(), of.clone()], &form))
            .unwrap_err();
        assert_eq!(problem.field, "command-sheet-field-position");
        assert_eq!(problem.message, "Of needs Position as well.");
        let position = ("position", FieldValue::Text("left".into()));
        assert!(
            form.command_line(&values(&[ops.clone(), all.clone(), of, position], &form))
                .is_ok()
        );
        // Two filled fields that rule each other out: the start values can
        // hold both.
        let problem = form
            .command_line(&values(
                &[
                    ops,
                    all,
                    ("low", FieldValue::Text("1".into())),
                    ("reset", FieldValue::On(true)),
                ],
                &form,
            ))
            .unwrap_err();
        assert_eq!(problem.field, "command-sheet-field-reset");
        assert_eq!(
            problem.message,
            "Low and Reset rule each other out. Clear one of them."
        );
    }

    #[test]
    fn a_value_left_at_its_default_is_left_out_of_the_command_line() {
        let form = CommandForm::from_row(&tied_row()).unwrap();
        let line = form
            .command_line(&values(
                &[
                    ("low", FieldValue::Text("0".into())),
                    ("ops", FieldValue::Text("[]".into())),
                    ("all", FieldValue::On(true)),
                ],
                &form,
            ))
            .unwrap();
        assert_eq!(line, ["x", "--all", "--ops", "[]"]);
    }

    #[test]
    fn several_values_go_to_the_command_one_by_one() {
        let field = |kind: &str, flag: Option<&str>, delimiter: Option<&str>| {
            json!({"name": "x", "description": "X.", "mutating": false, "arguments": [
                {"id": "v", "flag": flag, "kind": kind, "help": "", "required": false,
                 "default": null, "choices": [], "many": true, "delimiter": delimiter}
            ]})
        };
        let line = |row: Value, text: &str| {
            CommandForm::from_row(&row)
                .unwrap()
                .command_line(&[FieldValue::Text(text.into())])
                .unwrap()
        };
        assert_eq!(line(field("text", None, None), "a b"), ["x", "a", "b"]);
        assert_eq!(
            line(field("open_path", Some("--with"), None), "/a b.ufo; /c.ufo"),
            ["x", "--with", "/a b.ufo", "--with", "/c.ufo"]
        );
        assert_eq!(
            line(field("text", Some("--unicode"), Some(",")), "U+61,U+62"),
            ["x", "--unicode", "U+61,U+62"]
        );
    }

    #[test]
    fn a_reply_becomes_rows_tables_and_a_next_step() {
        let view = reply_view(&json!({
            "family": "Demo",
            "metrics": {"upm": 1000, "x_height": 500.0, "italic_angle": -12.5},
            "printers": [{"name": "Office", "default": true}, {"name": "Home"}],
            "tags": [],
            "joined": false,
            "class": null,
            "next_step": "Run `font review`."
        }));
        assert_eq!(view.next_step.as_deref(), Some("Run `font review`."));
        let rows: Vec<(String, String)> = view
            .parts
            .iter()
            .filter_map(|p| match p {
                ReplyPart::Row {
                    identifier, value, ..
                } => Some((identifier.clone(), value.clone())),
                _ => None,
            })
            .collect();
        assert!(rows.contains(&("command-sheet-reply-family".into(), "Demo".into())));
        assert!(rows.contains(&("command-sheet-reply-metrics.upm".into(), "1000".into())));
        assert!(rows.contains(&("command-sheet-reply-metrics.x_height".into(), "500".into())));
        assert!(rows.contains(&(
            "command-sheet-reply-metrics.italic_angle".into(),
            "-12.5".into()
        )));
        assert!(rows.contains(&("command-sheet-reply-tags".into(), "None".into())));
        assert!(rows.contains(&("command-sheet-reply-joined".into(), "No".into())));
        assert!(rows.contains(&("command-sheet-reply-class".into(), "\u{2014}".into())));
        assert!(view.parts.contains(&ReplyPart::Heading {
            label: "Metrics".into(),
            depth: 0
        }));
        assert!(view.parts.contains(&ReplyPart::Table {
            identifier: "command-sheet-table-printers".into(),
            label: "Printers".into(),
            columns: vec!["Default".into(), "Name".into()],
            rows: vec![
                vec!["Yes".into(), "Office".into()],
                vec![String::new(), "Home".into()]
            ],
        }));
    }

    #[test]
    fn a_field_is_captioned_by_the_label_that_the_cli_gives_it() {
        let mut schema = json!({"commands": [row()]});
        schema["commands"][0]["arguments"][1]["label"] = json!("Parts");
        let forms = served_forms(&schema);
        let fields = &forms[0].fields;
        assert_eq!(fields[1].caption, "Parts:");
        // A name that reads as a word keeps its caption.
        assert_eq!(fields[2].caption, "Scale:");
    }

    #[test]
    fn a_command_of_several_rows_is_one_form() {
        let schema = json!({"commands": [
            {"name": "shape <text> --features <tags>", "description": "Shape a line.",
             "mutating": false, "arguments": []},
            {"name": "shape <text> --vertical", "description": "Shape a column.",
             "mutating": false, "arguments": []}
        ]});
        let forms = served_forms(&schema);
        assert_eq!(forms.len(), 1);
        assert_eq!(forms[0].title, "Shape a line");
        assert_eq!(forms[0].description, "Shape a line.\n\nShape a column.");
    }

    #[test]
    fn a_description_is_listed_by_its_first_sentence() {
        assert_eq!(
            first_sentence("Report the font. Then more."),
            "Report the font"
        );
        assert_eq!(
            first_sentence("Read a .ufo or a .designspace, e.g. Demo.ufo, at 0.5 em. More."),
            "Read a .ufo or a .designspace, e.g. Demo.ufo, at 0.5 em"
        );
        assert_eq!(first_sentence("No full stop"), "No full stop");
        assert_eq!(command_name("font join on|off --x"), "font join on");
        assert_eq!(
            command_name("glyph set-components <name>"),
            "glyph set-components"
        );
    }

    #[test]
    fn a_command_line_is_shown_as_a_shell_would_take_it() {
        let line: Vec<String> = [
            "glyph",
            "set-components",
            "a",
            "--components",
            "[{\"base\": \"o\"}]",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            shell_words(&line),
            "glyph set-components a --components '[{\"base\": \"o\"}]'"
        );
    }
}
