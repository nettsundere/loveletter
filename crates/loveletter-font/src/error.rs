use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Stable machine-readable error codes. The CLI maps each to an exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Usage,
    Validation,
    NotFound,
    Io,
    Format,
    // A newer build wrote the font, and this build cannot read it. The fix is
    // to update, not to repair the file.
    NewerFormat,
    Locked,
    Internal,
    // The change asked for is not the one on top: another actor changed the
    // font since, or the caller named the wrong change. (This is a plain
    // comment, because a doc comment would split the enum in the schema.)
    Conflict,
    // The command stopped before it finished, because whoever started it
    // asked it to stop or went away. What it finished is kept.
    Stopped,
}

impl ErrorCode {
    /// The process exit code for this class of error.
    pub fn exit_code(self) -> i32 {
        match self {
            ErrorCode::Usage => 2,
            ErrorCode::Validation | ErrorCode::NotFound => 3,
            ErrorCode::Io | ErrorCode::Format => 4,
            ErrorCode::NewerFormat => 8,
            ErrorCode::Internal => 5,
            ErrorCode::Locked => 6,
            ErrorCode::Conflict => 7,
            ErrorCode::Stopped => 9,
        }
    }
}

/// The next step for a font that this build cannot read because a newer build
/// wrote it: the font has a lib member or a history op that this build does
/// not know ([`ErrorCode::NewerFormat`]). It is one sentence everywhere, so
/// that the apps show the same words whether the mismatch was found in the
/// lib of the font, the lib of a glyph, or the history.
pub const NEWER_FORMAT_HINT: &str =
    "The font may have been saved by a newer Loveletter: update the app, then open it again.";

/// The member that serde refused in a value that a newer build wrote: a field
/// (`unknown field \`repeat_only\`, expected …`) or a variant (`unknown
/// variant \`join\`, expected …`). Either means that the font was written by a
/// newer build that knew a member that this build does not. So the reader
/// names it as a version mismatch instead of a corrupt file. Returns `None`
/// for any other serde error, which means that the value itself is wrong.
pub fn unknown_member(serde_text: &str) -> Option<&str> {
    for kind in ["field", "variant"] {
        let needle = format!("unknown {kind} `");
        if let Some(at) = serde_text.find(&needle) {
            let start = at + needle.len();
            let end = serde_text[start..].find('`')?;
            return Some(&serde_text[start..start + end]);
        }
    }
    None
}

/// A user-facing error: what happened, and what to do next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, thiserror::Error)]
#[error("{message}")]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub details: serde_json::Map<String, serde_json::Value>,
}

impl Error {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
            details: serde_json::Map::new(),
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn with_detail(mut self, key: &str, value: impl Into<serde_json::Value>) -> Self {
        self.details.insert(key.to_owned(), value.into());
        self
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::new(ErrorCode::Io, e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
