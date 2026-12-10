//! The contract. Every type a client sees, serialized as JSON exactly as derived here.
//! Changing a field's name or meaning changes the wire for every client.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// A path as the workspace names it: relative to the root, `/` between parts,
/// no empty, `.` or `..` part, no part starting with `.` (hidden).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RelPath(String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadPath(pub String);

impl fmt::Display for BadPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a workspace path: {:?}", self.0)
    }
}

impl std::error::Error for BadPath {}

impl RelPath {
    pub fn new(s: impl Into<String>) -> Result<Self, BadPath> {
        let s = s.into();
        let ok = !s.is_empty()
            && !s.contains('\\')
            && !s.contains('\0')
            && s.split('/').all(|p| !p.is_empty() && !p.starts_with('.'));
        if ok { Ok(RelPath(s)) } else { Err(BadPath(s)) }
    }

    /// The workspace path of `abs` under `root`, or `None` when it is outside, hidden, or not UTF-8.
    pub fn from_fs(root: &Path, abs: &Path) -> Option<Self> {
        let rel = abs.strip_prefix(root).ok()?;
        let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
        RelPath::new(parts?.join("/")).ok()
    }

    pub fn to_fs(&self, root: &Path) -> PathBuf {
        self.0
            .split('/')
            .fold(root.to_path_buf(), |p, part| p.join(part))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// The file name without its last extension: a note's title.
    pub fn stem(&self) -> &str {
        let name = self.file_name();
        name.rsplit_once('.').map_or(name, |(s, _)| s)
    }

    pub fn extension(&self) -> Option<&str> {
        self.file_name().rsplit_once('.').map(|(_, e)| e)
    }

    pub fn parent(&self) -> Option<&str> {
        self.0.rsplit_once('/').map(|(p, _)| p)
    }
}

impl TryFrom<String> for RelPath {
    type Error = BadPath;
    fn try_from(s: String) -> Result<Self, BadPath> {
        RelPath::new(s)
    }
}

impl From<RelPath> for String {
    fn from(p: RelPath) -> String {
        p.0
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// FNV-1a, 64 bit. Every id and rev is made with it; changing it moves every id.
pub fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn hex(h: u64) -> String {
    format!("{h:016x}")
}

/// A version of some bytes. Equal revs mean equal bytes (up to the hash).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Rev(pub String);

impl Rev {
    pub fn of(bytes: &[u8]) -> Self {
        Rev(hex(fnv(bytes)))
    }
}

/// An item's identity. Stable across edits elsewhere in the file and across edits to the
/// item that keep its key (see `ItemId::of`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub String);

impl ItemId {
    /// The id of the item with `key` of `kind` in the note at `path`. The parts are joined
    /// with NUL so no two different triples hash the same bytes.
    pub fn of(path: &RelPath, kind: ItemKind, key: &str) -> Self {
        let bytes = [path.as_str(), kind.as_str(), key].join("\0");
        ItemId(hex(fnv(bytes.as_bytes())))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Heading,
    Task,
    ListItem,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Heading => "heading",
            ItemKind::Task => "task",
            ItemKind::ListItem => "listitem",
        }
    }
}

/// One thing in a note a program can find, read and (for tasks) change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    /// Of the item's own lines (`line..end_line`), as bytes.
    pub rev: Rev,
    pub kind: ItemKind,
    pub path: RelPath,
    /// 0-based first line.
    pub line: u32,
    /// 0-based, exclusive. A list item's lines include its continuation lines but not its
    /// children; a heading is one line.
    pub end_line: u32,
    /// The item's words: markers, checkbox, field annotations and the block id taken out;
    /// tags and links stay as written.
    pub text: String,
    /// Headings only: 1 to 6.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// Tasks only: the character between the brackets, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<char>,
    /// Tasks only: whether the workspace's statuses count `status` as done (or cancelled).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    /// Fields written on the item: Dataview `[key:: value]` / `(key:: value)` and the Tasks
    /// plugin's emoji, read as `due`, `scheduled`, `start`, `created`, `done`, `cancelled`,
    /// `recurrence`, `priority` (`highest`, `high`, `medium`, `low`, `lowest`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub fields: BTreeMap<String, String>,
    /// Without `#`, in the order written.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub tags: Vec<String>,
    /// `^id` at the end of the item's line, without `^`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    /// The list item this one is nested under.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
    /// The nearest heading above, at any level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<ItemId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkForm {
    /// `[[target#sub|display]]`, `![[...]]`
    Wiki,
    /// `[display](target#sub)`, `![](...)`
    Markdown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// As written, without the subpath, percent-decoded for Markdown links.
    pub target: String,
    /// `heading` or `^block`, without the leading `#`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    pub embed: bool,
    pub form: LinkForm,
    /// 0-based.
    pub line: u32,
    /// The file it leads to. `parse` leaves it `None`; the workspace fills it in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved: Option<RelPath>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub path: RelPath,
    /// Of the whole file's bytes.
    pub rev: Rev,
    /// The file name without `.md`.
    pub title: String,
    /// The YAML frontmatter, as JSON values. Empty when there is none or it doesn't parse.
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub properties: BTreeMap<String, serde_json::Value>,
    /// Frontmatter `tags` then inline tags, without `#`, each once, in that order.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub tags: Vec<String>,
    /// Frontmatter `aliases`.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub aliases: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub links: Vec<Link>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub items: Vec<Item>,
}

/// A checkbox status the workspace knows (the Tasks plugin's settings, or the defaults).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub symbol: char,
    pub name: String,
    /// The symbol a toggle moves to.
    pub next: char,
    /// Done, cancelled or not a task, as `kind` says: the task no longer asks for anything.
    pub done: bool,
    pub kind: StatusKind,
}

/// What a status means: the Tasks plugin's status types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatusKind {
    Todo,
    InProgress,
    Done,
    Cancelled,
    NonTask,
}

impl StatusKind {
    /// Done, cancelled and non-task statuses ask for nothing, as the Tasks plugin's own `done`
    /// and `not done` filters count them.
    pub fn done(self) -> bool {
        matches!(
            self,
            StatusKind::Done | StatusKind::Cancelled | StatusKind::NonTask
        )
    }
}

/// How this workspace's notes are read. From `.obsidian/` when present.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub statuses: Vec<Status>,
    /// The Tasks plugin's global filter: a checkbox item is a task only when its text holds it.
    pub global_filter: Option<String>,
    /// Write the day a change completes a task (`✅ YYYY-MM-DD`) or cancels it
    /// (`❌ YYYY-MM-DD`). Reopening always takes either out, as the Tasks plugin does.
    pub done_date: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let s = |symbol, name: &str, next, kind: StatusKind| Status {
            symbol,
            name: name.into(),
            next,
            done: kind.done(),
            kind,
        };
        Settings {
            statuses: vec![
                s(' ', "Todo", 'x', StatusKind::Todo),
                s('x', "Done", ' ', StatusKind::Done),
                s('X', "Done", ' ', StatusKind::Done),
                s('/', "In Progress", 'x', StatusKind::InProgress),
                s('-', "Cancelled", ' ', StatusKind::Cancelled),
            ],
            global_filter: None,
            done_date: true,
        }
    }
}

impl Settings {
    pub fn status(&self, symbol: char) -> Option<&Status> {
        self.statuses.iter().find(|s| s.symbol == symbol)
    }
}

/// Which items to return. Every condition set must hold; an empty query returns every item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Query {
    pub kind: Option<ItemKind>,
    pub done: Option<bool>,
    /// The item's own tags or its note's tags. A tag `a` also matches `a/b`.
    pub tag: Option<String>,
    /// Notes whose path is this or starts with this followed by `/`.
    pub path: Option<String>,
    /// Folded (lowercase, accents off) substring of the item's text.
    pub text: Option<String>,
    /// The item has every one of these fields.
    pub has: Vec<String>,
    /// Field equals value.
    pub fields: BTreeMap<String, String>,
    /// `due` on or before this date (YYYY-MM-DD). Items without `due` don't match.
    pub due_before: Option<String>,
    /// `due` on or after this date.
    pub due_after: Option<String>,
    /// `done`, the day a task was done, on or before this date. Items without `done` don't
    /// match.
    pub done_before: Option<String>,
    /// `done` on or after this date.
    pub done_after: Option<String>,
    pub limit: Option<usize>,
}

/// A workspace counted, with what a client's pickers list: its tags, folders and statuses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub notes: usize,
    pub tasks: usize,
    /// Tasks whose status the workspace doesn't count as done: what `done: false` finds.
    pub open_tasks: usize,
    /// Every tag with the number of notes that have it, most first, then by name.
    pub tags: Vec<TagCount>,
    /// Every folder with a note in it or under it, sorted.
    pub folders: Vec<String>,
    pub statuses: Vec<Status>,
    /// As in `Settings`.
    pub done_date: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagCount {
    /// Without `#`, as written.
    pub tag: String,
    pub notes: usize,
}

/// A line of a note that holds the words searched for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub path: RelPath,
    /// 0-based.
    pub line: u32,
    /// The line without the whitespace around it, cut after 200 characters.
    pub text: String,
}

/// One change to one item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum Change {
    /// Move a task's status to its `next`.
    Toggle,
    SetStatus {
        symbol: char,
    },
    /// `None` removes the field. A Tasks emoji field is written as its emoji, any other as
    /// `[name:: value]`.
    SetField {
        name: String,
        value: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequest {
    pub path: RelPath,
    pub item: ItemId,
    /// The item's rev the client saw. The edit is refused when the item changed since.
    pub rev: Rev,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditResult {
    /// The item as read back from the file after the write.
    pub item: Item,
    pub note_rev: Rev,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum EditError {
    /// No such note, or no such item in it.
    NotFound {
        what: String,
    },
    /// The item or the file changed since it was read. Nothing was written.
    Changed {
        what: String,
    },
    /// The change can't be made to this item (not a task, a recurring task, an unknown status...).
    Refused {
        why: String,
    },
    /// Read back before writing, the new text didn't hold what was meant. Nothing was written.
    ReadBack {
        why: String,
    },
    Io {
        why: String,
    },
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditError::NotFound { what } => write!(f, "not found: {what}"),
            EditError::Changed { what } => write!(f, "changed since it was read: {what}"),
            EditError::Refused { why } => write!(f, "refused: {why}"),
            EditError::ReadBack { why } => write!(f, "read back wrong: {why}"),
            EditError::Io { why } => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for EditError {}

/// What the watcher's news did to the workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum Event {
    NoteAdded {
        path: RelPath,
    },
    NoteChanged {
        path: RelPath,
    },
    NoteRemoved {
        path: RelPath,
    },
    /// Settings or many files changed: read everything again.
    Rescanned,
}

/// Lowercase with accents and ʻokina taken out. Every user-facing search folds both sides with it.
pub fn search_key(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let base = match c {
            'à'..='å' | 'À'..='Å' | 'ā' | 'Ā' => 'a',
            'è'..='ë' | 'È'..='Ë' | 'ē' | 'Ē' => 'e',
            'ì'..='ï' | 'Ì'..='Ï' | 'ī' | 'Ī' => 'i',
            'ò'..='ö' | 'Ò'..='Ö' | 'ø' | 'Ø' | 'ō' | 'Ō' => 'o',
            'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'Ū' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            'ʻ' | '\u{0301}' | '\u{0300}' | '\u{0304}' => continue,
            c => c,
        };
        let _ = write!(out, "{}", base.to_lowercase());
    }
    out
}
