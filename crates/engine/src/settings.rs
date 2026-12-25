//! The mine's settings, from its `.lode.toml` (docs/mine.md): where a new task with no place goes,
//! and how a daily inbox note's name writes the day.

use crate::model::{Day, InboxNote, RelPath};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// How many days back `Settings::inbox_notes` names a daily inbox's notes: ten years. A task
/// left in an older one is past what a reminder can help with.
const DAILY_BACK: u64 = 3660;

/// The settings a mine's `.lode.toml` holds; its `format`, which decides whether the folder is a
/// mine, is `mine.rs`'s. Each is held as any TOML value and checked where it's read, so a wrong
/// one refuses what it sets and nothing else (docs/mine.md).
#[derive(Deserialize)]
pub(crate) struct Lode {
    inbox: Option<toml::Value>,
    date: Option<toml::Value>,
}

/// A new mine's `.lode.toml` as `new_mine` writes it: `format = 1`, then the settings it sets.
#[derive(Serialize)]
struct Written<'a> {
    format: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    inbox: Option<&'a toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<&'a toml::Value>,
}

/// The inbox when `.lode.toml` sets none.
pub(crate) const INBOX: &str = "Inbox.md";
/// How `{date}` is written when `.lode.toml` sets no `date`.
pub(crate) const DATE: &str = "YYYY-MM-DD";

/// What `.lode.toml` sets (besides `format = 1`), for a client to display and edit. `None` means
/// the key is omitted and lode's default applies (`Inbox.md`, `YYYY-MM-DD`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MineSettings {
    pub inbox: Option<String>,
    pub date: Option<String>,
}

/// A mine's `inbox` and `date` as a client shows them to be changed (`lode settings`, the app's
/// Settings): as `.lode.toml` sets them, lode's own for a key it leaves out, and the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MineSettingsView {
    /// `None` for a key `.lode.toml` leaves out, or holds as something other than a string.
    #[serde(flatten)]
    pub set: MineSettings,
    /// What lode uses for a key `.lode.toml` leaves out: `Inbox.md` and `YYYY-MM-DD`.
    pub defaults: Defaults,
    /// Each setting in `.lode.toml` that lode can't follow, with its key and why. Empty when
    /// `.lode.toml` is valid.
    pub refusing: Vec<RefusedSetting>,
    /// The mine's `.lode.toml`.
    pub file_path: PathBuf,
}

/// What lode uses for `inbox` and `date` when `.lode.toml` leaves them out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Defaults {
    pub inbox: &'static str,
    pub date: &'static str,
}

/// A setting lode can't follow: its `key` in `.lode.toml` (`inbox` or `date`), and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RefusedSetting {
    pub key: &'static str,
    pub why: String,
}

/// What a client's `inbox` and `date` would make of a day, shown before they're saved: the inbox
/// note, or each setting lode can't follow and why. Whether the inbox is a note a day is said
/// either way, so a client can offer `date` while it is one lode can't follow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Preview {
    Note(InboxNote),
    Refused {
        daily: bool,
        refused: Vec<RefusedSetting>,
    },
}

struct RefusedInbox {
    settings: Vec<RefusedSetting>,
    message: String,
}

/// What the mine's `.lode.toml` sets, read when the mine opens. A setting it leaves out is its
/// default.
pub struct Settings {
    /// The strings `.lode.toml` holds for `inbox` and `date`, when each is a string.
    raw: MineSettings,
    /// Where a new task with no place goes; else, while lode can't follow `inbox` or `date`, what
    /// it refuses and why.
    inbox: Result<Inbox, RefusedInbox>,
}

/// Where `.lode.toml`'s `inbox` puts a new task with no place.
enum Inbox {
    /// One note, every day.
    Note(RelPath),
    /// A note a day: `pattern`, like `Journal/{date}.md`, with `{date}` standing for the day as
    /// `date` writes it.
    Daily { pattern: String, date: DateFormat },
}

impl Settings {
    /// The inbox note on `day`; else what lode refuses and why, while it can't follow `inbox` or
    /// `date`.
    pub fn inbox_on(&self, day: Day) -> Result<InboxNote, String> {
        match &self.inbox {
            // Can't fail on a day once `load` named the path with `shape()` (see `shape`).
            Ok(inbox) => inbox.on(day).map_err(|bad| refusal(&bad.why)),
            Err(refusing) => Err(refusing.message.clone()),
        }
    }

    /// The inbox's notes, each with the one day it is the note of: the one note, with none, or
    /// each day's from `today` back `DAILY_BACK` days. A note several days name, as a `date` of
    /// a month, a week or no year makes, is no one day's. None while lode can't follow `inbox`
    /// or `date`.
    pub fn inbox_notes(&self, today: Day) -> HashMap<RelPath, Option<Day>> {
        let Ok(inbox) = &self.inbox else {
            return HashMap::new();
        };
        let back = match inbox {
            Inbox::Note(_) => 0,
            Inbox::Daily { .. } => DAILY_BACK,
        };
        let mut notes = HashMap::new();
        for day in (0..=back).map_while(|n| today.back(n)) {
            // `on` can't fail once `load` named the path (see `inbox_on`).
            if let Ok(note) = inbox.on(day) {
                let named = note.daily.then_some(day);
                notes
                    .entry(note.path)
                    .and_modify(|d| *d = None)
                    .or_insert(named);
            }
        }
        notes
    }

    /// What `inbox_on` refuses with on every day while lode can't follow `inbox` or `date`, for a
    /// client to say when it opens the mine.
    pub fn refusing(&self) -> Option<&str> {
        self.inbox.as_ref().err().map(|r| r.message.as_str())
    }

    /// These settings as a client shows them to be changed, `file` being the mine's `.lode.toml`.
    pub(crate) fn view(&self, file: PathBuf) -> MineSettingsView {
        MineSettingsView {
            set: self.raw.clone(),
            defaults: Defaults {
                inbox: INBOX,
                date: DATE,
            },
            refusing: self
                .inbox
                .as_ref()
                .err()
                .map(|r| r.settings.clone())
                .unwrap_or_default(),
            file_path: file,
        }
    }
}

impl Inbox {
    /// The inbox note on `day`; else why `date` can't name it.
    fn on(&self, day: Day) -> Result<InboxNote, RefusedSetting> {
        Ok(match self {
            Inbox::Note(path) => InboxNote {
                path: path.clone(),
                daily: false,
            },
            Inbox::Daily { pattern, date } => InboxNote {
                path: named(pattern, date, &date.write(day))?,
                daily: true,
            },
        })
    }
}

/// What lode refuses while it can't follow `inbox` or `date`, and `why`.
fn refusal(why: &str) -> String {
    format!("new tasks in the inbox are refused until lode can follow .lode.toml: {why}")
}

fn joined(bad: &[RefusedSetting]) -> String {
    bad.iter()
        .map(|r| r.why.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

/// Never fails: a setting lode can't follow refuses what it sets, and `Settings::refusing` says
/// why.
pub(crate) fn load(lode: &Lode) -> Settings {
    Settings {
        raw: raw(lode),
        inbox: inbox(lode).map_err(|settings| RefusedInbox {
            message: refusal(&joined(&settings)),
            settings,
        }),
    }
}

/// The strings a `.lode.toml` holds for `inbox` and `date`, read through `get`: a key whose
/// value isn't a string is unset. `raw` and `held` both read through it.
fn strings<'a>(get: impl Fn(&str) -> Option<&'a str>) -> MineSettings {
    let text = |key| get(key).map(str::to_owned);
    MineSettings {
        inbox: text("inbox"),
        date: text("date"),
    }
}

/// The strings `lode` holds for `inbox` and `date`.
fn raw(lode: &Lode) -> MineSettings {
    strings(|key| {
        let value = match key {
            "inbox" => &lode.inbox,
            "date" => &lode.date,
            // `strings` asks for no other key.
            _ => return None,
        };
        value.as_ref().and_then(|v| v.as_str())
    })
}

/// `text`, a `.lode.toml`, as `edited` changes it; else why it isn't TOML lode reads.
pub(crate) fn document(text: &str) -> Result<toml_edit::DocumentMut, String> {
    (text.parse::<toml_edit::DocumentMut>()).map_err(|e| not_toml(e.message()))
}

/// What a `.lode.toml` that isn't TOML is told, after its name: lode's own words first, then the
/// TOML reader's `detail`. The mine that won't open and the settings that won't save both say it.
pub(crate) fn not_toml(detail: &str) -> String {
    format!("isn't valid TOML: check its quotes, brackets and = signs ({detail})")
}

/// The strings `doc` holds for `inbox` and `date`.
pub(crate) fn held(doc: &toml_edit::DocumentMut) -> MineSettings {
    strings(|key| doc.get(key).and_then(|v| v.as_str()))
}

/// What `settings` would make of `day` if saved: the inbox note, or why lode can't follow them.
pub fn preview(settings: &MineSettings, day: Day) -> Preview {
    let lode = from_mine_settings(settings);
    match inbox(&lode).and_then(|inbox| inbox.on(day).map_err(|bad| vec![bad])) {
        Ok(note) => Preview::Note(note),
        Err(refused) => Preview::Refused {
            // A client's `inbox` is a string, so `pattern` reads it even when `inbox` refuses it.
            daily: pattern(&lode).is_ok_and(|pattern| daily(&pattern)),
            refused,
        },
    }
}

/// Turns edited `MineSettings` into a `Lode`, trimming whitespace and omitting keys that match
/// the defaults (`Inbox.md`, `YYYY-MM-DD`) so `.lode.toml` stays minimal.
pub(crate) fn from_mine_settings(settings: &MineSettings) -> Lode {
    let clean = |s: &Option<String>, default: &str| {
        let s = typed(s).filter(|s| *s != default);
        s.map(|s| toml::Value::String(s.to_owned()))
    };
    Lode {
        inbox: clean(&settings.inbox, INBOX),
        date: clean(&settings.date, DATE),
    }
}

/// A setting as typed, trimmed; `None` when that leaves nothing, which unsets it.
fn typed(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// `doc`, a mine's `.lode.toml`, with its `inbox` and `date` set to `next`'s: each key changed
/// where it is, added, or taken out at its default, and every other byte (comments, other keys)
/// kept; and the settings that text holds. Else why lode can't follow `next`.
pub(crate) fn edited(
    mut doc: toml_edit::DocumentMut,
    next: &MineSettings,
) -> Result<(Settings, String), String> {
    let lode = from_mine_settings(next);
    let inbox = self::inbox(&lode).map_err(|bad| joined(&bad))?;
    for (key, wanted, value) in [
        ("inbox", typed(&next.inbox), &lode.inbox),
        ("date", typed(&next.date), &lode.date),
    ] {
        let value = value.as_ref().and_then(|v| v.as_str());
        let was = doc.get(key).and_then(|item| item.as_value());
        match (value, was) {
            // The same value stays as written, with its comment and spacing, even a default
            // (`lode import` writes `inbox = "Inbox.md"` so the person sees where).
            (_, Some(was)) if was.as_str().is_some() && was.as_str() == wanted => {}
            // A changed value keeps the spacing and comment around the old one.
            (Some(value), Some(was)) => {
                let decor = was.decor().clone();
                let mut new = toml_edit::Value::from(value);
                *new.decor_mut() = decor;
                doc[key] = toml_edit::Item::Value(new);
            }
            (Some(value), None) => doc[key] = toml_edit::value(value),
            (None, _) => {
                doc.remove(key);
            }
        }
    }
    // The strings as the written document holds them, a default kept as written included. The
    // inbox is `next`'s: a key the document keeps at its default is the same inbox as one it
    // leaves out.
    let settings = Settings {
        raw: held(&doc),
        inbox: Ok(inbox),
    };
    Ok((settings, doc.to_string()))
}

/// The text of a new mine's `.lode.toml`, which `lode init` and `lode import` write: `format = 1`,
/// and `inbox` and `date` when set. Else why lode couldn't follow them.
pub(crate) fn new_mine(
    inbox: Option<toml::Value>,
    date: Option<toml::Value>,
) -> Result<String, String> {
    let lode = Lode { inbox, date };
    self::inbox(&lode).map_err(|bad| joined(&bad))?;
    let written = Written {
        format: crate::mine::FORMAT,
        inbox: lode.inbox.as_ref(),
        date: lode.date.as_ref(),
    };
    toml::to_string(&written).map_err(|e| format!("can't write the settings: {e}"))
}

/// The inbox `.lode.toml` sets: `inbox = "Inbox.md"` is one note, `inbox = "Journal/{date}.md"`
/// one a day, its `{date}` written as `date` says. Else every setting lode can't follow (`inbox`,
/// `date`, or both) and why: a wrong type, a token `date` doesn't have, or a path a mine can't
/// hold. The path is checked once both can be read, with the date as its tokens' names
/// (`DateFormat::shape`), so a daily path is refused when the mine opens rather than on whichever
/// day first writes it.
fn inbox(lode: &Lode) -> Result<Inbox, Vec<RefusedSetting>> {
    let pat = pattern(lode).and_then(|pat| match RelPath::new(&pat) {
        Ok(_) => Ok(pat),
        Err(own) => Err(RefusedSetting {
            key: "inbox",
            why: format!("inbox {own}"),
        }),
    });
    let fmt = date(lode);
    match (pat, fmt) {
        (Ok(pattern), Ok(date)) => {
            let path = named(&pattern, &date, &date.shape()).map_err(|bad| vec![bad])?;
            Ok(if daily(&pattern) {
                Inbox::Daily { pattern, date }
            } else {
                Inbox::Note(path)
            })
        }
        (pat, fmt) => {
            let mut bad = Vec::new();
            if let Err(err) = pat {
                bad.push(err);
            }
            if let Err(err) = fmt {
                bad.push(err);
            }
            Err(bad)
        }
    }
}

/// Whether `pattern`, an inbox as `pattern` reads it, names a note a day.
fn daily(pattern: &str) -> bool {
    pattern.contains("{date}")
}

/// `.lode.toml`'s `inbox` as written, `.md` added when missing: `Inbox.md` when it sets none.
fn pattern(lode: &Lode) -> Result<String, RefusedSetting> {
    match &lode.inbox {
        None => Ok(INBOX.into()),
        Some(toml::Value::String(path)) if path.ends_with(".md") => Ok(path.clone()),
        Some(toml::Value::String(path)) => Ok(format!("{path}.md")),
        Some(_) => Err(RefusedSetting {
            key: "inbox",
            why: "inbox is a path in quotes, like inbox = \"Inbox.md\"".into(),
        }),
    }
}

/// `.lode.toml`'s `date`, how `{date}` in `inbox` is written: `YYYY-MM-DD` when it sets none.
fn date(lode: &Lode) -> Result<DateFormat, RefusedSetting> {
    let bad = |why| RefusedSetting { key: "date", why };
    let written = match &lode.date {
        None => DATE,
        Some(toml::Value::String(written)) => written,
        Some(_) => {
            return Err(bad(
                "date is a format in quotes, like date = \"DD.MM.YYYY\"".into(),
            ));
        }
    };
    DateFormat::parse(written).map_err(|why| bad(format!("date {written:?}: {why}")))
}

/// The note `pattern` names with `day`, a day as `date` writes it, in place of `{date}`; else
/// why it names none, blaming `date` when `pattern` is a path with `{date}` as it is. The same
/// when the mine opens, with the date's shape, and on each day.
fn named(pattern: &str, date: &DateFormat, day: &str) -> Result<RelPath, RefusedSetting> {
    RelPath::new(pattern.replace("{date}", day)).map_err(|bad| match RelPath::new(pattern) {
        Err(own) => RefusedSetting {
            key: "inbox",
            why: format!("inbox {own}"),
        },
        Ok(_) => RefusedSetting {
            key: "date",
            why: format!("date {:?} can't name the inbox: {bad}", date.written),
        },
    })
}

/// How a day is written in a daily inbox note's name: `.lode.toml`'s `date`, read once into
/// tokens and text (docs/mine.md). Month and weekday names are English, as chrono writes them.
struct DateFormat {
    written: String,
    pieces: Vec<Piece>,
}

enum Piece {
    Text(String),
    /// A token as written, and the strftime chrono writes it with.
    Token(&'static str, &'static str),
}

/// The tokens `date` reads, each before the shorter ones that start like it, and what writes
/// each; chrono writes every one of them for any date, at least one character and never a `.`,
/// `/` or `\`, which `DateFormat::shape` counts on. `dd` is Obsidian's `Sa`, which lode can't
/// write: it is the one token refused by name, since without it `dd` would read as `d` twice.
/// Any other word lode doesn't know, like `Do`, is refused whole by the word rule in `parse`.
const TOKENS: [(&str, Option<&str>); 18] = [
    ("YYYY", Some("%Y")),
    ("YY", Some("%y")),
    ("MMMM", Some("%B")),
    ("MMM", Some("%b")),
    ("MM", Some("%m")),
    ("M", Some("%-m")),
    ("DDDD", Some("%j")),
    ("DDD", Some("%-j")),
    ("DD", Some("%d")),
    ("D", Some("%-d")),
    ("dddd", Some("%A")),
    ("ddd", Some("%a")),
    ("dd", None),
    ("d", Some("%w")),
    ("E", Some("%u")),
    ("WW", Some("%V")),
    ("W", Some("%-V")),
    ("GGGG", Some("%G")),
];

impl DateFormat {
    /// `written` as a date format, or why it isn't one: a word of ASCII letters outside
    /// `[brackets]` that isn't tokens lode writes. Anything else is text written as it is.
    fn parse(written: &str) -> Result<DateFormat, String> {
        let mut pieces = Vec::new();
        let mut rest = written;
        while let Some(c) = rest.chars().next() {
            let bracketed = rest.strip_prefix('[').and_then(|r| r.split_once(']'));
            let token = TOKENS.iter().find(|(token, _)| rest.starts_with(token));
            let (piece, len) = match (bracketed, token) {
                (Some((text, _)), _) => (Piece::Text(text.into()), text.len() + 2),
                (None, Some(&(token, Some(strftime)))) => {
                    (Piece::Token(token, strftime), token.len())
                }
                (None, _) if c.is_ascii_alphabetic() => {
                    return Err(unknown(word(written, written.len() - rest.len())));
                }
                (None, _) => (Piece::Text(c.into()), c.len_utf8()),
            };
            pieces.push(piece);
            rest = &rest[len..];
        }
        Ok(DateFormat {
            written: written.into(),
            pieces,
        })
    }

    /// `day` as this format writes it.
    fn write(&self, day: Day) -> String {
        let pieces = self.pieces.iter().map(|piece| match piece {
            Piece::Text(text) => text.clone(),
            Piece::Token(_, strftime) => day.date().format(strftime).to_string(),
        });
        pieces.collect()
    }

    /// The format with each token as its name. Neither a token's name nor what it writes (see
    /// `TOKENS`) is empty or holds a `.`, `/` or `\`, so a path holding this is one a mine can
    /// hold exactly when it is one holding any day.
    fn shape(&self) -> String {
        let pieces = self.pieces.iter().map(|piece| match piece {
            Piece::Text(text) => text.as_str(),
            Piece::Token(token, _) => token,
        });
        pieces.collect()
    }
}

/// The word of ASCII letters in `written` around byte `at`, tokens and all: what the person wrote
/// as one, like `Mo` or `Daily`.
fn word(written: &str, at: usize) -> &str {
    let letter = |c: char| c.is_ascii_alphabetic();
    let start = written[..at].trim_end_matches(letter).len();
    let end = written.len() - written[at..].trim_start_matches(letter).len();
    &written[start..end]
}

/// Why `date` can't be read: `word` isn't tokens lode writes.
fn unknown(word: &str) -> String {
    let tokens = TOKENS.iter().filter(|(_, strftime)| strftime.is_some());
    let tokens: Vec<&str> = tokens.map(|(token, _)| *token).collect();
    format!(
        "its tokens are {} and text in [brackets]: {word:?} isn't one",
        tokens.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use crate::model::{CreateRequest, Day, EditError, InboxNote, RelPath};
    use crate::workspace::Workspace;

    #[test]
    fn an_inbox_lode_cant_read_refuses_new_tasks_there_and_nothing_else() {
        let root = crate::write::tests::mine("settings-broken");
        std::fs::write(root.join("n.md"), "- [ ] Pack\n").unwrap();
        std::fs::create_dir(root.join(".obsidian")).unwrap();
        let day = Day::parse("2026-12-10").unwrap();
        // What `.lode.toml` sets besides `format`, which keys lode refuses, and words of why.
        let rows = [
            (
                "inbox = 3",
                &["inbox"][..],
                &["inbox is a path in quotes"][..],
            ),
            (
                "inbox = 3\ndate = 2026",
                &["inbox", "date"],
                &["inbox is a path in quotes", "date is a format in quotes"],
            ),
            (
                "inbox = \"/Journal/{date}\"",
                &["inbox"],
                &["inbox \"/Journal/{date}.md\" isn't a path in the mine: it starts with \"/\""],
            ),
            (
                "inbox = \"/Journal/{date}\"\ndate = \"Do MMMM\"",
                &["inbox", "date"],
                &["it starts with \"/\"", "\"Do\" isn't one"],
            ),
            (
                "inbox = \"Journal/{date}\"\ndate = \"YYYY/MM/\"",
                &["date"],
                &["date \"YYYY/MM/\" can't name the inbox: \"Journal/YYYY/MM/.md\" isn't"],
            ),
            ("date = 2026", &["date"], &["date is a format in quotes"]),
            (
                "inbox = \"Journal/{date}\"\ndate = \"Do MMMM YYYY\"",
                &["date"],
                &["date \"Do MMMM YYYY\"", "\"Do\" isn't one"],
            ),
            ("date = \"dd\"", &["date"], &["\"dd\" isn't one"]),
            ("date = \"YYYY-MM-DD hh\"", &["date"], &["\"hh\" isn't one"]),
            (
                "date = \"YYYY-MM-DD Daily\"",
                &["date"],
                &["\"Daily\" isn't one"],
            ),
        ];
        for (set, keys, said) in rows {
            let lode = format!("format = 1\n{set}\n");
            std::fs::write(root.join(".lode.toml"), &lode).unwrap();
            let mut ws = Workspace::open(&root).unwrap();
            let summary = ws.summary(day);
            let [refusing] = &summary.refusing[..] else {
                panic!("{lode}: {:?}", summary.refusing)
            };
            assert!(
                said.iter().all(|s| refusing.contains(s)),
                "{lode}: {refusing}"
            );
            assert_eq!(summary.inbox, None, "{lode}");
            assert_eq!(ws.settings().refusing(), Some(refusing.as_str()), "{lode}");
            let view = ws.settings_view();
            let view_keys: Vec<_> = view.refusing.iter().map(|r| r.key).collect();
            assert_eq!(view_keys, keys, "{lode}: {:?}", view.refusing);
            if !set.contains("= 3") && !set.contains("= 2026") {
                let preview = super::preview(&view.set, day);
                let super::Preview::Refused { refused, .. } = preview else {
                    panic!("{lode}: {preview:?}");
                };
                let preview_keys: Vec<_> = refused.iter().map(|r| r.key).collect();
                assert_eq!(preview_keys, keys, "{lode}: {refused:?}");
            }
            let add = CreateRequest {
                place: None,
                text: "Call".into(),
                changes: Vec::new(),
            };
            let added = crate::edit::create(&mut ws, &add, day);
            let refused =
                |e: &EditError| matches!(e, EditError::Refused { why } if why == refusing);
            assert!(added.as_ref().is_err_and(refused), "{lode}: {added:?}");
        }
        assert!(!root.join("Inbox.md").exists(), "not added to as Inbox.md");
        assert!(!root.join("Journal").exists(), "nor to a daily note");
        let mut ws = Workspace::open(&root).unwrap();
        let task = ws.notes().next().unwrap().items[0].clone();
        let tick = crate::model::EditRequest {
            path: task.path.clone(),
            item: task.id.clone(),
            rev: task.rev.clone(),
            changes: vec![crate::model::Change::Toggle],
        };
        assert!(
            crate::edit::apply(&mut ws, &tick, day).is_ok(),
            "a setting lode can't follow doesn't stop a tick"
        );
    }

    #[test]
    fn the_inbox_is_lodes_setting_with_the_day_as_date_writes_it_else_inbox_md() {
        let root = crate::write::tests::mine("settings-inbox");
        let inbox = |day: &str| {
            let day = Day::parse(day).unwrap();
            let summary = Workspace::open(&root).unwrap().summary(day);
            assert!(summary.refusing.is_empty(), "{:?}", summary.refusing);
            summary.inbox
        };
        let note = |path: &str, daily| {
            let path = RelPath::new(path).unwrap();
            Some(InboxNote { path, daily })
        };
        assert_eq!(inbox("2026-12-09"), note("Inbox.md", false));
        let write = |text: &str| std::fs::write(root.join(".lode.toml"), text).unwrap();
        write("# mine\nformat = 1\ninbox = 'Tasks.md'\n");
        assert_eq!(inbox("2026-12-09"), note("Tasks.md", false));
        // `date`, a day, and the day as it writes it. 2027-01-03 is a Sunday in the 53rd week of
        // 2026, as ISO counts weeks; 2026-01-05 is in the 2nd; 2027-02-03 is the year's 34th day.
        let rows = [
            (None, "2027-01-03", "2027-01-03"),
            (Some("YYYY"), "2027-01-03", "2027"),
            (Some("YY"), "2027-01-03", "27"),
            (Some("MMMM"), "2027-01-03", "January"),
            (Some("MMM"), "2027-01-03", "Jan"),
            (Some("MM"), "2027-01-03", "01"),
            (Some("M"), "2027-01-03", "1"),
            (Some("DDDD"), "2027-02-03", "034"),
            (Some("DDD"), "2027-02-03", "34"),
            (Some("DD"), "2027-01-03", "03"),
            (Some("D"), "2027-01-03", "3"),
            (Some("dddd"), "2027-01-03", "Sunday"),
            (Some("ddd"), "2027-01-03", "Sun"),
            (Some("d"), "2027-01-03", "0"),
            (Some("E"), "2027-01-03", "7"),
            (Some("WW"), "2026-01-05", "02"),
            (Some("W"), "2026-01-05", "2"),
            (Some("GGGG"), "2027-01-03", "2026"),
            (Some("YYYY/MM/DD"), "2027-01-03", "2027/01/03"),
            (Some("[Week] W, dddd"), "2027-01-03", "Week 53, Sunday"),
        ];
        for (date, day, written) in rows {
            let date = date.map(|date| format!("date = {date:?}\n"));
            let date = date.unwrap_or_default();
            write(&format!("format = 1\ninbox = \"Todo/{{date}}\"\n{date}"));
            let want = format!("Todo/{written}.md");
            assert_eq!(inbox(day), note(&want, true), "{date}");
        }
    }

    #[test]
    fn save_settings_updates_lode_toml_and_in_memory_inbox_or_refuses_without_writing() {
        let root = crate::write::tests::mine("settings-save");
        let day = Day::parse("2026-12-16").unwrap();
        let mut ws = Workspace::open(&root).unwrap();

        let bad = super::MineSettings {
            inbox: Some("Journal/{date}.md".into()),
            date: Some("Do MMMM".into()),
        };
        assert!(
            ws.save_settings(&super::MineSettings::default(), bad)
                .is_err()
        );
        assert_eq!(
            std::fs::read_to_string(root.join(".lode.toml")).unwrap(),
            "format = 1\n"
        );

        let daily = super::MineSettings {
            inbox: Some("Journal/{date}.md".into()),
            date: Some("DD.MM.YYYY".into()),
        };
        ws.save_settings(&super::MineSettings::default(), daily.clone())
            .unwrap();
        assert_eq!(ws.settings_view().set, daily);
        assert_eq!(
            ws.settings().inbox_on(day).unwrap().path.as_str(),
            "Journal/16.12.2026.md"
        );

        // Another program's change since the settings were shown is refused and kept.
        let theirs = "# Kept by hand\nformat = 1\ninbox = \"Theirs.md\" # mine\ndate = \"DD.MM.YYYY\" # keep\n";
        std::fs::write(root.join(".lode.toml"), theirs).unwrap();
        assert!(
            ws.save_settings(&daily, super::MineSettings::default())
                .unwrap_err()
                .contains("another program changed")
        );
        assert_eq!(
            std::fs::read_to_string(root.join(".lode.toml")).unwrap(),
            theirs
        );

        // A file that isn't TOML any more is said as such, and kept.
        std::fs::write(root.join(".lode.toml"), "inbox = ").unwrap();
        let broken = ws.save_settings(&daily, super::MineSettings::default());
        assert!(broken.unwrap_err().contains("isn't valid TOML"));
        let kept = std::fs::read_to_string(root.join(".lode.toml")).unwrap();
        assert_eq!(kept, "inbox = ");
        std::fs::write(root.join(".lode.toml"), theirs).unwrap();

        // A changed value keeps its comment, and one left as it was stays as written.
        let shown = super::MineSettings {
            inbox: Some("Theirs.md".into()),
            date: Some("DD.MM.YYYY".into()),
        };
        let ours = super::MineSettings {
            inbox: Some("Ours.md".into()),
            ..shown.clone()
        };
        ws.save_settings(&shown, ours.clone()).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(".lode.toml")).unwrap(),
            theirs.replace("Theirs", "Ours")
        );

        // An inbox written at its default, as `lode import` writes it, stays when only the date
        // changes.
        let imported = "format = 1\ninbox = \"Inbox.md\" # here\n";
        std::fs::write(root.join(".lode.toml"), imported).unwrap();
        let shown_default = super::MineSettings {
            inbox: Some("Inbox.md".into()),
            date: None,
        };
        let dated = super::MineSettings {
            date: Some("DD.MM.YYYY".into()),
            ..shown_default.clone()
        };
        ws.save_settings(&shown_default, dated).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(".lode.toml")).unwrap(),
            format!("{imported}date = \"DD.MM.YYYY\"\n")
        );
        std::fs::write(root.join(".lode.toml"), theirs.replace("Theirs", "Ours")).unwrap();

        // Resetting to defaults takes the keys out, and keeps the rest of the file as written.
        let shown = ours;
        ws.save_settings(
            &shown,
            super::MineSettings {
                inbox: Some("Inbox.md".into()),
                date: Some("YYYY-MM-DD".into()),
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(".lode.toml")).unwrap(),
            "# Kept by hand\nformat = 1\n"
        );

        // An inbox that isn't a string is shown as refused, and saving lode's own over it mends it.
        std::fs::write(root.join(".lode.toml"), "format = 1\ninbox = 5\n").unwrap();
        let mut ws = Workspace::open(&root).unwrap();
        let shown = ws.settings_view();
        assert_eq!(shown.refusing.len(), 1);
        let own = super::MineSettings {
            inbox: Some(shown.defaults.inbox.into()),
            date: Some(shown.defaults.date.into()),
        };
        ws.save_settings(&shown.set, own).unwrap();
        assert!(ws.settings_view().refusing.is_empty());
        assert_eq!(
            std::fs::read_to_string(root.join(".lode.toml")).unwrap(),
            "format = 1\n"
        );
    }
}
