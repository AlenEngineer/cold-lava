//! The contract. Every type a client sees, serialized as JSON exactly as derived here.
//! Changing a field's name or meaning changes the wire for every client.

use icu_normalizer::DecomposingNormalizerBorrowed;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A path as the workspace names it: relative to the root, `/` between parts,
/// no empty, `.` or `..` part, no part starting with `.` (hidden).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RelPath(String);

/// A path that isn't a `RelPath`, and the rule it breaks in a person's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadPath {
    pub path: String,
    pub why: &'static str,
}

impl fmt::Display for BadPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} isn't a path in the mine: {}", self.path, self.why)
    }
}

impl std::error::Error for BadPath {}

impl RelPath {
    pub fn new(s: impl Into<String>) -> Result<Self, BadPath> {
        let s = s.into();
        let any_name = |rule: fn(&str) -> bool| s.split('/').any(rule);
        let why = if s.is_empty() {
            "it's empty"
        } else if s.starts_with('/') {
            "it starts with \"/\""
        } else if s.ends_with('/') {
            "it ends with \"/\""
        } else if s.contains("//") {
            "it holds \"//\""
        } else if any_name(|name| name == "..") {
            "it holds \"..\""
        } else if any_name(|name| name.starts_with('.')) {
            "a name in it starts with \".\""
        } else if s.contains('\\') {
            "it holds a backslash"
        } else if s.contains('\0') {
            "it holds a NUL character"
        } else {
            return Ok(RelPath(s));
        };
        Err(BadPath { path: s, why })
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
    /// The item's words: markers, checkbox, a task's field words, read or not, and the block id
    /// taken out; tags and links stay as written. A change to a task's words keeps its field
    /// words, and its id goes by these words, so fixing a field keeps the id.
    pub text: String,
    /// `text` as a reader tells it apart, in order: words, inline code, tags and links, each as
    /// the note was read. Empty when `text` is words alone.
    #[serde(skip_serializing_if = "Parts::is_empty", default)]
    pub parts: Parts,
    /// Headings only: 1 to 6.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// Tasks only: the character between the brackets, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<char>,
    /// Tasks only: whether `state` is done or cancelled, so the task asks for nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    /// Tasks only: the status `status` stands for. A symbol that stands for none is `todo`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<Status>,
    /// Tasks only: the day the task is planned for, `scheduled` when it has one, else `due`
    /// (YYYY-MM-DD). The agenda, the Day view and `Query::dates["day"]` all go by it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    /// Times of day from `time:09:00`, `time:09:00-10:15` or `time:09:00,21:00`, in the order
    /// written. A repeating task with several times recurs at each of them.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub times: Vec<Slot>,
    /// With `times`: the one this line is at, which `next:21:00` names when it isn't the first.
    /// Completing a repeating task at one of several times writes the next one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<Slot>,
    /// Tasks only: when it happens (its days, times and repeat) as one value, `None` when it has
    /// none of them. From `fields` and `times`; `when::writes` says what saving another writes.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub when: Option<crate::when::When>,
    /// Tasks only: the fields written on the task's first line as `name:value` words, each name
    /// one of `fields::FIELDS` and each value as written, except `every`, held as `lode repeat`
    /// takes it (`every:week-on-monday` holds `every week on monday`). A day field (`due`,
    /// `done`, `until`, ...) holds a day `Day::parse` reads, so a client takes it as one. A word
    /// whose value lode can't read, or whose name a word before it has, is in `problems` instead.
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub fields: BTreeMap<String, String>,
    /// Tasks only: the field words lode can't trust, in the order written. Until there are none,
    /// lode changes neither the task's status nor its fields, except to set or remove a field
    /// named here, which fixes it.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub problems: Vec<FieldProblem>,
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

/// A stretch of an item's words (`Item::parts`), each of its words an `S`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Part<S> {
    /// Words, as `Item::text` holds them.
    Text { text: S },
    /// Inline code, without its backticks: nothing in it is read.
    Code { code: S },
    /// One of the item's `tags`, without `#`.
    Tag { tag: S },
    /// A link to a file in the mine: its target, as the note's `links` hold it, and the words it
    /// shows: its own, else its target and heading or block (`Note › Heading`).
    Link { link: S, shown: S },
    /// A link out of the mine (`https:`, `mailto:`), and the words it shows: its own, else `url`.
    Url { url: S, shown: S },
}

impl<S> Part<S> {
    /// The same part, with `f` of each of its words.
    pub fn map<'a, T>(&'a self, mut f: impl FnMut(&'a S) -> T) -> Part<T> {
        match self {
            Part::Text { text } => Part::Text { text: f(text) },
            Part::Code { code } => Part::Code { code: f(code) },
            Part::Tag { tag } => Part::Tag { tag: f(tag) },
            Part::Link { link, shown } => Part::Link {
                link: f(link),
                shown: f(shown),
            },
            Part::Url { url, shown } => Part::Url {
                url: f(url),
                shown: f(shown),
            },
        }
    }
}

/// An item's words in parts (`Item::parts`): where they are among the parts of its note's items,
/// which are kept once and shared, so a copy of the item copies none of them.
#[derive(Clone, Default)]
pub struct Parts(Option<(Arc<Kept>, Range<usize>)>);

/// The words of every part one after another, and each part with its words as where they are.
#[derive(Default)]
pub(crate) struct Kept {
    words: String,
    parts: Vec<Part<Range<usize>>>,
}

impl Parts {
    /// The parts at `at` among those kept.
    pub(crate) fn of(kept: &Arc<Kept>, at: Range<usize>) -> Parts {
        Parts((!at.is_empty()).then(|| (kept.clone(), at)))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// The parts, in order.
    pub fn iter(&self) -> impl Iterator<Item = Part<&str>> {
        let (words, parts) = match &self.0 {
            Some((kept, at)) => (kept.words.as_str(), &kept.parts[at.clone()]),
            None => ("", &[][..]),
        };
        parts
            .iter()
            .map(move |part| part.map(|at| &words[at.clone()]))
    }
}

/// Parts are the same when they read the same, wherever they are kept.
impl PartialEq for Parts {
    fn eq(&self, other: &Parts) -> bool {
        self.iter().eq(other.iter())
    }
}

impl Eq for Parts {}

impl fmt::Debug for Parts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl Serialize for Parts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for Parts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Parts, D::Error> {
        let mut parts = PartsMaker::default();
        for part in &Vec::<Part<String>>::deserialize(deserializer)? {
            parts.push(part.map(String::as_str));
        }
        let at = parts.item();
        Ok(Parts::of(&parts.made(), at))
    }
}

/// The parts of a note's items being made, one item's after another's.
#[derive(Default)]
pub(crate) struct PartsMaker {
    kept: Kept,
    /// Where the parts of the item being made start.
    start: usize,
}

impl PartsMaker {
    /// Room for `words` more bytes of words and `parts` more parts.
    pub(crate) fn reserve(&mut self, words: usize, parts: usize) {
        self.kept.words.reserve(words);
        self.kept.parts.reserve(parts);
    }

    /// Adds `part` to the item's: words next to words are one part, and no words are none.
    pub(crate) fn push(&mut self, part: Part<&str>) {
        let Kept { words, parts } = &mut self.kept;
        if let Part::Text { text } = part {
            if text.is_empty() {
                return;
            }
            if parts.len() > self.start
                && let Some(Part::Text { text: last }) = parts.last_mut()
                && last.end == words.len()
            {
                words.push_str(text);
                last.end = words.len();
                return;
            }
        }
        parts.push(part.map(|s| {
            let start = words.len();
            words.push_str(s);
            start..words.len()
        }));
    }

    /// Ends the item's parts: where they are, for `Parts::of`.
    pub(crate) fn item(&mut self) -> Range<usize> {
        let at = self.start..self.kept.parts.len();
        self.start = at.end;
        at
    }

    pub(crate) fn made(self) -> Arc<Kept> {
        Arc::new(self.kept)
    }
}

/// A field word on a task's first line that lode doesn't read as the field: its value isn't one
/// lode can read (`due:friday`), or a word before it holds the field (docs/mine.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldProblem {
    /// The field's name, one of `fields::FIELDS`.
    pub field: String,
    /// As written: `due:friday`.
    pub word: String,
    /// Why lode doesn't read it, for a person.
    pub why: String,
}

/// A time of day, or a span of one, as `HH:MM` (24 hours).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Slot {
    pub start: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
}

impl Slot {
    /// The times a `time:` field holds: `09:00`, `09:00-10:15`, or several of those between
    /// commas. `None` when one isn't a time of day (`9:00` reads as `09:00`) or one is there twice.
    pub fn list(value: &str) -> Option<Vec<Slot>> {
        let mut slots: Vec<Slot> = Vec::new();
        for part in value.split(',') {
            let (start, end) = match part.split_once(['-', '–']) {
                Some((start, end)) => (start, Some(hhmm(end)?)),
                None => (part, None),
            };
            let slot = Slot {
                start: hhmm(start)?,
                end,
            };
            if slots.contains(&slot) {
                return None;
            }
            slots.push(slot);
        }
        Some(slots)
    }
}

/// `9:00` or `09:00`, 24 hours, as `09:00`.
fn hhmm(s: &str) -> Option<String> {
    let (h, m) = s.trim().split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || h.len() > 2 || !digits(m) || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// As `time:` writes it: `09:00`, or `09:00-10:15`.
impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.start)?;
        match &self.end {
            Some(end) => write!(f, "-{end}"),
            None => Ok(()),
        }
    }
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
    /// Where it leads, by docs/mine.md's rules, written `resolved` or `ambiguous`; `None` when no
    /// file has the path or the name it gives. `parse` leaves it `None`; the workspace fills it in.
    #[serde(flatten)]
    pub resolution: Option<Resolution>,
}

impl Link {
    /// The file it leads to, when one does.
    pub fn resolved(&self) -> Option<&RelPath> {
        match &self.resolution {
            Some(Resolution::Resolved(file)) => Some(file),
            Some(Resolution::Ambiguous(_)) | None => None,
        }
    }
}

/// Where a link's target leads, when any file answers it (docs/mine.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    /// The one file it names.
    Resolved(RelPath),
    /// Two or more files have the name it gives, so it leads to none of them until the person
    /// writes a path: these, by path.
    Ambiguous(Vec<RelPath>),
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
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub links: Vec<Link>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub items: Vec<Item>,
}

/// A task's status: what the symbol in its checkbox says. These four are all there is, and
/// nothing configures them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Todo,
    Doing,
    Done,
    Cancelled,
}

impl Status {
    /// The status `symbol` stands for: todo `[ ]`, doing `[/]`, done `[x]` or `[X]`, cancelled
    /// `[-]`. Any other symbol is `None`.
    pub fn of(symbol: char) -> Option<Status> {
        match symbol {
            ' ' => Some(Status::Todo),
            '/' => Some(Status::Doing),
            'x' | 'X' => Some(Status::Done),
            '-' => Some(Status::Cancelled),
            _ => None,
        }
    }

    /// The symbol lode writes for it.
    pub fn symbol(self) -> char {
        match self {
            Status::Todo => ' ',
            Status::Doing => '/',
            Status::Done => 'x',
            Status::Cancelled => '-',
        }
    }

    /// Done and cancelled tasks ask for nothing.
    pub fn done(self) -> bool {
        matches!(self, Status::Done | Status::Cancelled)
    }
}

/// A day, written `YYYY-MM-DD`: four digits, two, two, and a day the calendar has. Every day lode
/// is given (a query's, `LODE_TODAY`, a date field it writes) is read as one, or refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Day(chrono::NaiveDate);

impl Day {
    /// `s` as a day, or why it isn't one.
    pub fn parse(s: &str) -> Result<Day, String> {
        let shaped = s.len() == 10
            && s.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            });
        let day = shaped.then(|| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
        day.flatten()
            .map(Day)
            .ok_or_else(|| format!("{s:?} isn't a day, YYYY-MM-DD"))
    }

    /// The day a value starts with, as a field holding a day and a time (`2026-12-10T09:00`)
    /// does; `None` when it doesn't start with one.
    pub fn starting(s: &str) -> Option<Day> {
        Day::parse(s.get(..10)?).ok()
    }

    /// Today where lode runs, or `LODE_TODAY` when it is set, so a script or a test sees one
    /// day. An empty `LODE_TODAY` is unset, as a script that exports it empty means; one that
    /// isn't a day is an error, not the clock.
    pub fn today() -> Result<Day, String> {
        match std::env::var("LODE_TODAY") {
            Ok(set) if !set.is_empty() => {
                Day::parse(&set).map_err(|why| format!("LODE_TODAY: {why}"))
            }
            Ok(_) | Err(std::env::VarError::NotPresent) => {
                Ok(Day(chrono::Local::now().date_naive()))
            }
            Err(std::env::VarError::NotUnicode(_)) => {
                Err("LODE_TODAY isn't a day, YYYY-MM-DD".into())
            }
        }
    }

    pub fn date(self) -> chrono::NaiveDate {
        self.0
    }

    /// The day `n` days before this one; `None` before the calendar's first day.
    pub fn back(self, n: u64) -> Option<Day> {
        self.0.checked_sub_days(chrono::Days::new(n)).map(Day)
    }
}

impl From<chrono::NaiveDate> for Day {
    fn from(date: chrono::NaiveDate) -> Day {
        Day(date)
    }
}

impl TryFrom<String> for Day {
    type Error = String;
    fn try_from(s: String) -> Result<Day, String> {
        Day::parse(&s)
    }
}

impl From<Day> for String {
    fn from(day: Day) -> String {
        day.to_string()
    }
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m-%d"))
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
    /// Date conditions by field name: `due`, `scheduled`, `start`, `created`, `done`,
    /// `cancelled`, any other field that holds a date, or `day`, which is `Item::day`.
    pub dates: BTreeMap<String, DateRange>,
    /// Tasks with this status.
    pub state: Option<Status>,
    /// Tasks that have started by this day, `query::starts` on or before it: their `start`, and
    /// that of an open task they are under, but never past their own `due` or `scheduled`.
    pub started: Option<Day>,
    /// Only tasks with a field lode can't trust (`Item::problems`).
    pub problems: bool,
    pub limit: Option<usize>,
}

/// Dates, both ends included. Each end is held as the query gives it, and lode reads it as a day
/// (YYYY-MM-DD) when it runs the query, which it refuses while an end isn't one (`RefusedDay`).
/// With `missing`, an item with no date in the field (no such field, or one that isn't a date)
/// matches too; without it, such an item never does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DateRange {
    pub after: Option<String>,
    pub before: Option<String>,
    pub missing: bool,
}

/// An end of a query's date range that isn't a day. lode runs no query that holds one: it
/// refuses it with each such end, by field, then `after` before `before`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedDay {
    /// The field the range is on, as `Query::dates` names it.
    pub field: String,
    pub end: End,
    /// The end as the query gave it.
    pub text: String,
    /// Why it isn't a day: `Day::parse`'s reason.
    pub why: String,
}

/// An end of a date range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    After,
    Before,
}

/// A workspace counted, with what a client's pickers list: its tags and folders.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub notes: usize,
    pub tasks: usize,
    /// Tasks that are todo or doing: what `done: false` finds.
    pub open_tasks: usize,
    /// Tasks with a field lode can't trust: what `problems: true` finds.
    pub problem_tasks: usize,
    /// Every tag with the number of notes that have it, most first, then by name.
    pub tags: Vec<TagCount>,
    /// Every folder with a note in it or under it, sorted.
    pub folders: Vec<String>,
    /// The folders left out of the mine because each holds its own `.lode.toml` or `.obsidian/`,
    /// sorted.
    pub left_out: Vec<RelPath>,
    /// Where a task with no place goes today. None while lode refuses new tasks in the inbox,
    /// and `refusing` says why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inbox: Option<InboxNote>,
    /// What lode refuses while it can't follow a setting in `.lode.toml`, and why: a sentence
    /// each.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub refusing: Vec<String>,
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
    /// `text` in stretches, each place it holds the words searched for found: none when the cut
    /// left them out.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub found: Vec<Stretch>,
}

/// One line of the notes list (`Workspace::note_rows`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRow {
    pub path: RelPath,
    pub title: String,
    /// `title` in stretches, each place it holds a word searched for found: none when it holds
    /// none.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub found: Vec<Stretch>,
    /// The folder it is in, none at the top.
    pub folder: Option<String>,
    pub tags: Vec<String>,
    /// Tasks not done yet.
    pub open: usize,
}

/// A stretch of words a search was asked about (`Hit::found`, `NoteRow::found`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Stretch {
    /// Words the search didn't find.
    Text { text: String },
    /// Words it found.
    Found { found: String },
}

/// One change to one item. While a task has a problem (`Item::problems`), every change to its
/// status or fields is refused, except setting or removing a field the problem names, which fixes
/// it: without that, a tick could drop an `every` rule nobody saw lode couldn't read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum Change {
    /// Tick a task: todo and doing become done, done and cancelled become todo. Refused when its
    /// box holds a symbol that stands for no status. Completing a recurring task also writes its
    /// next occurrence on a new line above it (`EditResult::created`).
    Toggle,
    /// Give a task this status, named as `Item::state` names it. Becoming done or cancelled
    /// writes the day (`done:` or `cancelled:YYYY-MM-DD`), and becoming done writes a recurring
    /// task's next occurrence, as a tick does.
    SetStatus { state: Status },
    /// A task's field, one of `fields::FIELDS`, written as `name:value` at the first word with
    /// its name, whose other words go, else at the end of its first line; `None` takes out every
    /// word with its name. `every` takes a rule as `lode repeat` does, `every week on Tuesday,
    /// Friday`, and writes `every:week-on-tuesday,friday`.
    SetField { name: String, value: Option<String> },
    /// Replace the item's words (`Item::text`). The checkbox, field words and block id stay. The
    /// item's id changes when its key does. Words that set a field or a block id, or hold a
    /// field word lode can't read or a field written twice, are refused.
    SetText { text: String },
    /// Take out the item's lines and everything nested under it.
    Delete,
    /// Take the item and everything nested under it to `to`, indented for where it lands.
    /// Into another note, the destination is written first, so a failure in between leaves a
    /// copy, never a loss.
    Move { to: Place },
}

/// Where in a note an item goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: RelPath,
    pub at: At,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "at", rename_all = "kebab-case")]
pub enum At {
    /// After the note's last line.
    End,
    /// Last in the section under this heading, before the next heading of the same or a
    /// higher level.
    InSection { heading: ItemId },
    /// Just before this item, at its depth.
    Before { item: ItemId },
    /// Just after this item and everything nested under it, at its depth.
    After { item: ItemId },
    /// Last among the items nested under this one, one level deeper.
    Under { item: ItemId },
}

/// What the place picker asks for (`places::places`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacesRequest {
    /// The note listed first: the one the task is in, or the one open.
    #[serde(default)]
    pub near: Option<RelPath>,
    /// Today's inbox note, listed before it, when the task can go there.
    #[serde(default)]
    pub inbox: Option<RelPath>,
    /// The words typed: only the places that hold each one, case and accents aside.
    #[serde(default)]
    pub words: String,
    /// At most this many places; none for all.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Where a task can go, as the place picker lists them (`places::places`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Places {
    pub places: Vec<PlaceRow>,
    /// Others hold the words too, past the limit.
    pub more: bool,
}

/// One place a task can go: a note's end, last in one of its sections, or today's inbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceRow {
    /// None for today's inbox, where a new task goes when it names no place.
    pub to: Option<Place>,
    /// How it is named once picked: the note's title, the title › the heading, or "the inbox".
    pub label: String,
    /// The note's path, or the inbox note's.
    pub path: RelPath,
    /// The heading of the section, when it is one.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub heading: Option<PlaceHeading>,
}

/// The heading of a section a task can go to, as the place picker draws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceHeading {
    /// 1 to 6.
    pub level: u8,
    pub text: String,
    /// How far in it is drawn: its level below the note's highest heading listed, at most 3.
    pub depth: u8,
}

/// Changes to one item, made in order and written as one: the note is saved once, with one
/// `Undo`, and when any change is refused nothing is written. `Delete` and `Move` come alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditRequest {
    pub path: RelPath,
    pub item: ItemId,
    /// The item's rev the client saw. The edit is refused when the item changed since.
    pub rev: Rev,
    pub changes: Vec<Change>,
}

/// A new task. Its line is `- [ ] ` and `text` as written, so `text` may hold fields
/// (`due:2026-12-24`), tags and links. A field word lode can't read, or a field written twice,
/// is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateRequest {
    /// `None`: at the end of today's inbox note (`Summary::inbox`), made when missing.
    #[serde(default)]
    pub place: Option<Place>,
    pub text: String,
    /// Made to the new task before it is written, as an `EditRequest`'s are, in the same write.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditResult {
    /// The item as read back from the file after the write; for `Delete`, as it was.
    pub item: Item,
    /// Of the note `item` is in now.
    pub note_rev: Rev,
    /// A task the change wrote besides `item`: the one `CreateRequest` asked for, or a
    /// recurring task's next occurrence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<Item>,
    /// What puts every file back as it was, in the order to apply it.
    pub undo: Undo,
}

/// Every file a change wrote, as it was before. Applying it puts each back only when the
/// file still holds exactly what the change wrote; otherwise nothing is written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Undo {
    pub files: Vec<FileBefore>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileBefore {
    pub path: RelPath,
    /// The file's whole text before the change. `None`: the change made the file, and undo
    /// removes it.
    pub before: Option<String>,
    /// Rev of what the change wrote.
    pub after: Rev,
}

/// The inbox note on a day: where a new task goes when no place is given, as `.lode.toml`'s
/// `inbox` and `date` name it (`settings.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxNote {
    pub path: RelPath,
    /// A note a day, named by the day (`inbox = "Journal/{date}.md"`), rather than one note.
    pub daily: bool,
}

/// A note as HTML for reading. Every task's `<li>` and every heading carries
/// `data-item="<ItemId>"`, a task's checkbox is `<input type="checkbox" data-item=...>`, a link
/// to a note or file in the workspace is `<a data-path="<RelPath>">` (`data-subpath` when it
/// has one; class `unresolved` and no `data-path` when it leads nowhere; class `ambiguous` and
/// `data-ambiguous`, the files it could mean as a JSON list, when two or more have the name it
/// gives), an outside link is `<a href>` with class `external`, and an embedded image is
/// `<img data-path>` for the client to load. A tag is `<a class="tag" data-tag="<name>">`, and
/// each of a task's fields, where `parse` reads it, is
/// `<span class="task-field" data-field="<name>">` holding the field as written. Raw HTML in the
/// note is cleaned to a safe subset. Frontmatter isn't rendered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
    pub path: RelPath,
    pub rev: Rev,
    pub html: String,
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

/// A note's identity through its life, kept by the history log, never written into the note. It
/// follows the note across renames and edits; a note seen for the first time gets a new one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NoteKey(pub String);

/// One thing that happened to a note: one JSON line of `.lode/history/<machine>.jsonl`, or of
/// `.lode/history/git.jsonl` for what the git history says. Each machine appends only to its own
/// file, so syncing the vault never merges two writers into one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Line")]
pub struct Moment {
    /// RFC 3339 with the offset where it happened.
    pub at: String,
    pub note: NoteKey,
    pub source: Source,
    /// What lode saw of the file when it read one, so a later scan can tell a note that moved
    /// from a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileSeen>,
    #[serde(flatten)]
    pub what: Happened,
}

/// A `Moment` as its line holds it, read in one pass: serde's `flatten` would read each line
/// twice, and a year of history is hundreds of thousands of lines.
#[derive(Deserialize)]
struct Line {
    at: String,
    note: NoteKey,
    source: Source,
    #[serde(default)]
    file: Option<FileSeen>,
    what: What,
    path: Option<RelPath>,
    from: Option<RelPath>,
    to: Option<RelPath>,
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum What {
    Created,
    Changed,
    Renamed,
    Removed,
    Opened,
    TaskDone,
    TaskAdded,
}

impl TryFrom<Line> for Moment {
    type Error = String;

    fn try_from(line: Line) -> Result<Self, String> {
        let Line {
            at,
            note,
            source,
            file,
            what,
            path,
            from,
            to,
            text,
        } = line;
        let need = |field: Option<RelPath>, name: &str| field.ok_or(format!("no `{name}`"));
        let text = || text.ok_or("no `text`");
        let what = match what {
            What::Created => Happened::Created {
                path: need(path, "path")?,
            },
            What::Changed => Happened::Changed {
                path: need(path, "path")?,
            },
            What::Removed => Happened::Removed {
                path: need(path, "path")?,
            },
            What::Opened => Happened::Opened {
                path: need(path, "path")?,
            },
            What::Renamed => Happened::Renamed {
                from: need(from, "from")?,
                to: need(to, "to")?,
            },
            What::TaskDone => Happened::TaskDone {
                path: need(path, "path")?,
                text: text()?,
            },
            What::TaskAdded => Happened::TaskAdded {
                path: need(path, "path")?,
                text: text()?,
            },
        };
        Ok(Moment {
            at,
            note,
            source,
            file,
            what,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSeen {
    /// The file's identity on the machine whose log holds the line (inode and birth time on
    /// Unix). It stays the same across a rename on one file system, and means nothing on
    /// another machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// A sketch of the file's lines: near-identical files have near-identical shapes, so a note
    /// moved by a program that makes a new file (a sync) is still told from a new note. `None`
    /// when the file has no words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
}

/// How lode learned of a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    /// lode saw it happen: its watcher, an edit, or the app opening the note.
    Live,
    /// A scan found the file newer than anything logged: it changed while lode wasn't running,
    /// at its modified time.
    Scan,
    /// A commit in the workspace's git history, at the commit's time.
    Git,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "kebab-case")]
pub enum Happened {
    Created {
        path: RelPath,
    },
    Changed {
        path: RelPath,
    },
    Renamed {
        from: RelPath,
        to: RelPath,
    },
    Removed {
        path: RelPath,
    },
    /// Opened in lode. Opening it in another editor leaves no trace.
    Opened {
        path: RelPath,
    },
    /// A task was ticked done, or written new, in this note.
    TaskDone {
        path: RelPath,
        text: String,
    },
    TaskAdded {
        path: RelPath,
        text: String,
    },
}

/// What `lode history` answers: the workspace's history read back, for an activity calendar and
/// for notes nobody has touched in a while.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    /// Every day with something in it, oldest first. Counts are of distinct notes or tasks, so the
    /// same change seen by two sources (a live edit and a commit) counts once.
    pub days: Vec<DayActivity>,
    /// Every note in the workspace now, with what the log knows of it.
    pub notes: Vec<NoteActivity>,
    /// The workspace has git history, so `lode history --backfill` can read its past.
    pub git: bool,
    /// What lode couldn't read of the logs or write to its own, so the counts may be short. A
    /// log it couldn't read at all leaves `days` and `notes` empty.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayActivity {
    /// YYYY-MM-DD, local.
    pub date: String,
    pub created: u32,
    pub changed: u32,
    pub opened: u32,
    pub tasks_done: u32,
    pub tasks_added: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteActivity {
    pub key: NoteKey,
    pub path: RelPath,
    /// RFC 3339: first seen, last changed, last opened in lode. A note with no history yet
    /// has its file's modified time as both `first` and `changed`.
    pub first: String,
    pub changed: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened: Option<String>,
    /// Distinct days it changed on.
    pub days_changed: u32,
}

/// Lowercase, without what a person leaves out typing a word: a letter's accents (the marks
/// U+0300 to U+036F it decomposes into, so `ř` is `r`), the stroke of `ø`, and ʻokina. Every
/// user-facing search folds both sides with it, one character at a time.
pub(crate) fn search_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        // ASCII only lowercases: a stretch of it is copied and lowercased at once.
        let ascii = (rest.bytes().position(|b| !b.is_ascii())).unwrap_or(rest.len());
        let start = out.len();
        out.push_str(&rest[..ascii]);
        out[start..].make_ascii_lowercase();
        let mut chars = rest[ascii..].chars();
        if let Some(c) = chars.next() {
            fold_wide(c, &mut out);
        }
        rest = chars.as_str();
    }
    out
}

/// `text` in stretches, each place it holds one of `keys` (folded, as `search_key` folds `text`)
/// found; none when it holds none.
pub(crate) fn found_in(text: &str, keys: &[&str]) -> Vec<Stretch> {
    let keys: Vec<&str> = keys.iter().copied().filter(|key| !key.is_empty()).collect();
    if keys.is_empty() {
        return Vec::new();
    }
    // `text` folded, and where in `text` the character each folded byte comes from starts.
    let (folded, from) = if text.is_ascii() {
        // Most lines: folded, ASCII is only lowercased, each byte where it was.
        (text.to_ascii_lowercase(), (0..=text.len()).collect())
    } else {
        let mut folded = String::with_capacity(text.len());
        let mut from = Vec::with_capacity(text.len() + 1);
        for (at, c) in text.char_indices() {
            fold(c, &mut folded);
            from.resize(folded.len(), at);
        }
        from.push(text.len());
        (folded, from)
    };
    // A stretch found takes in whole characters: the one its last folded byte comes from, and
    // those after it that fold to nothing, as an accent written apart.
    let end_of = |last: usize| {
        let char_at = from[last];
        let after = char_at + text[char_at..].chars().next().map_or(0, char::len_utf8);
        from[last + 1].max(after)
    };
    let mut found: Vec<Range<usize>> = (keys.iter())
        .flat_map(|key| folded.match_indices(key))
        .map(|(at, key)| from[at]..end_of(at + key.len() - 1))
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    found.sort_unstable_by_key(|at| at.start);
    let mut stretches = Vec::new();
    let mut read = 0;
    for at in found {
        if at.start > read {
            stretches.push(Stretch::Text {
                text: text[read..at.start].to_string(),
            });
        }
        let start = at.start.max(read);
        if at.end > start {
            match stretches.last_mut() {
                Some(Stretch::Found { found }) if start == read => {
                    found.push_str(&text[start..at.end]);
                }
                _ => stretches.push(Stretch::Found {
                    found: text[start..at.end].to_string(),
                }),
            }
            read = at.end;
        }
    }
    if read < text.len() {
        stretches.push(Stretch::Text {
            text: text[read..].to_string(),
        });
    }
    stretches
}

/// `c` folded as `search_key` folds it, onto `out`.
fn fold(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
    } else {
        fold_wide(c, out);
    }
}

/// `c`, not ASCII, folded onto `out`: decomposed, without its accents.
fn fold_wide(c: char, out: &mut String) {
    const NFD: DecomposingNormalizerBorrowed = DecomposingNormalizerBorrowed::new_nfd();
    for c in NFD.normalize_iter(std::iter::once(c)) {
        match c {
            '\u{0300}'..='\u{036F}' | 'ʻ' => {}
            'ø' | 'Ø' => out.push('o'),
            c => out.extend(c.to_lowercase()),
        }
    }
}

/// `text`, which may hold file names and contents, without what a terminal would act on: control
/// characters other than tab, and the line and paragraph separators (LESSONS.md, "Text from
/// outside"). Every message or line a client prints to a terminal goes through it.
pub fn shown(text: &str) -> String {
    text.chars()
        .filter(|&c| c == '\t' || !(c.is_control() || c == '\u{2028}' || c == '\u{2029}'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::RelPath;

    #[test]
    fn a_path_a_mine_cant_hold_is_refused_with_the_rule_it_breaks() {
        assert!(RelPath::new("Journal/9 December 2026.md").is_ok());
        let rows = [
            ("", "it's empty"),
            ("/Journal/x.md", "it starts with \"/\""),
            ("Journal/", "it ends with \"/\""),
            ("Journal//x.md", "it holds \"//\""),
            ("../Elsewhere.md", "it holds \"..\""),
            ("Journal/.x.md", "a name in it starts with \".\""),
            ("Journal\\x.md", "it holds a backslash"),
            ("x\0.md", "it holds a NUL character"),
        ];
        for (path, why) in rows {
            assert_eq!(
                RelPath::new(path).map_err(|bad| bad.why),
                Err(why),
                "{path:?}"
            );
        }
    }
}
