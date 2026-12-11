//! The workspace's settings, read from Obsidian's files under `.obsidian/` when present, and
//! from lode's own `.lode.toml`.

use crate::model::{Inbox, RelPath, Settings, SettingsPart, Status, StatusKind, Unread};
use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Never fails: a missing file gives the defaults, and one lode can't read or follow gives them
/// too, with what went wrong in `Settings::unread` so a client can say so.
pub fn load(root: &Path) -> Settings {
    let mut unread = Vec::new();
    let file = ".obsidian/plugins/obsidian-tasks-plugin/data.json";
    let tasks: Option<Tasks> =
        read(root, file, SettingsPart::Tasks, &mut unread).and_then(|bytes| {
            serde_json::from_slice(&bytes)
                .map_err(|e| {
                    unread.push(Unread {
                        part: SettingsPart::Tasks,
                        why: format!("{file}: {e}"),
                    })
                })
                .ok()
        });
    let inbox = inbox(root, &mut unread);
    Settings {
        inbox,
        unread,
        ..tasks.map_or_else(Settings::default, Tasks::settings)
    }
}

/// The bytes of the settings file at `path`, `None` when there is none. One lode can't read is
/// `None` too, and why goes in `unread`.
fn read(root: &Path, path: &str, part: SettingsPart, unread: &mut Vec<Unread>) -> Option<Vec<u8>> {
    match fs::read(root.join(path)) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            unread.push(Unread {
                part,
                why: format!("{path}: {e}"),
            });
            None
        }
    }
}

/// `.lode.toml`'s `inbox`, else Obsidian's daily notes when they're set up and on, else
/// `Inbox.md`.
fn inbox(root: &Path, unread: &mut Vec<Unread>) -> Inbox {
    lodes(root, unread)
        .or_else(|| daily_notes(root, unread))
        .unwrap_or_default()
}

/// `.lode.toml`, for a workspace that Obsidian doesn't set up, or to override it.
#[derive(Deserialize)]
struct Lode {
    inbox: Option<String>,
}

/// `inbox = "Inbox.md"` is one note, `inbox = "Journal/{date}.md"` one a day. `.md` is added to
/// a path without it.
fn lodes(root: &Path, unread: &mut Vec<Unread>) -> Option<Inbox> {
    let bytes = read(root, ".lode.toml", SettingsPart::Inbox, unread)?;
    let lode = std::str::from_utf8(&bytes)
        .map_err(|e| e.to_string())
        .and_then(|text| toml::from_str::<Lode>(text).map_err(|e| e.to_string()));
    let path = match lode {
        Ok(lode) => lode.inbox?,
        Err(e) => {
            unread.push(Unread {
                part: SettingsPart::Inbox,
                why: format!(".lode.toml: {e}"),
            });
            return None;
        }
    };
    let path = if path.ends_with(".md") {
        path
    } else {
        format!("{path}.md")
    };
    if path.contains("{date}") {
        return Some(Inbox::Daily {
            pattern: path,
            format: None,
        });
    }
    match RelPath::new(&path) {
        Ok(path) => Some(Inbox::Note { path }),
        Err(e) => {
            unread.push(Unread {
                part: SettingsPart::Inbox,
                why: format!(".lode.toml: inbox {path:?}: {e}"),
            });
            None
        }
    }
}

/// Obsidian's daily notes settings, as far as lode reads them. Not the template: lode writes only
/// the task into a daily note it makes.
#[derive(Default, Deserialize)]
#[serde(default)]
struct DailyNotes {
    folder: String,
    format: String,
}

/// A note a day in the folder Obsidian's settings name, called by the date in their format.
/// `None` when the daily notes plugin is off, or its format has a token strftime can't write.
fn daily_notes(root: &Path, unread: &mut Vec<Unread>) -> Option<Inbox> {
    let file = ".obsidian/daily-notes.json";
    let bytes = read(root, file, SettingsPart::Inbox, unread)?;
    if core_plugin_off(&root.join(".obsidian"), "daily-notes") {
        return None;
    }
    let daily: DailyNotes = match serde_json::from_slice(&bytes) {
        Ok(daily) => daily,
        Err(e) => {
            unread.push(Unread {
                part: SettingsPart::Inbox,
                why: format!("{file}: {e}"),
            });
            return None;
        }
    };
    let format = match daily.format.trim() {
        "" => "YYYY-MM-DD",
        format => format,
    };
    let Some(format) = strftime(format) else {
        unread.push(Unread {
            part: SettingsPart::Inbox,
            why: format!("{file}: lode can't name daily notes by the format {format:?}"),
        });
        return None;
    };
    let pattern = match daily.folder.trim().trim_matches('/') {
        "" => "{date}.md".to_string(),
        folder => format!("{folder}/{{date}}.md"),
    };
    let format = (format != "%Y-%m-%d").then_some(format);
    Some(Inbox::Daily { pattern, format })
}

/// Whether `core-plugins.json` turns a core plugin off: it maps each plugin to whether it is on,
/// or (older Obsidian) lists those that are.
fn core_plugin_off(obsidian: &Path, id: &str) -> bool {
    let Ok(bytes) = fs::read(obsidian.join("core-plugins.json")) else {
        return false;
    };
    match serde_json::from_slice(&bytes) {
        Ok(Value::Object(on)) => on.get(id) == Some(&Value::Bool(false)),
        Ok(Value::Array(on)) => !on.iter().any(|plugin| plugin.as_str() == Some(id)),
        _ => false,
    }
}

/// A moment.js date format, which Obsidian's settings hold, as strftime. `None` when it has a
/// token strftime has nothing for, like `Do` (`9th`).
fn strftime(moment: &str) -> Option<String> {
    const TOKENS: [(&str, Option<&str>); 19] = [
        ("YYYY", Some("%Y")),
        ("YY", Some("%y")),
        ("MMMM", Some("%B")),
        ("MMM", Some("%b")),
        ("MM", Some("%m")),
        ("M", Some("%-m")),
        ("Do", None),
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
    let mut out = String::new();
    let mut rest = moment;
    while let Some(c) = rest.chars().next() {
        if let Some(literal) = rest.strip_prefix('[') {
            let (inside, after) = literal.split_once(']').unwrap_or((literal, ""));
            out.push_str(&inside.replace('%', "%%"));
            rest = after;
        } else if let Some((token, written)) = TOKENS.iter().find(|(t, _)| rest.starts_with(t)) {
            out.push_str((*written)?);
            rest = &rest[token.len()..];
        } else if c.is_ascii_alphabetic() {
            return None;
        } else {
            out.push_str(if c == '%' {
                "%%"
            } else {
                &rest[..c.len_utf8()]
            });
            rest = &rest[c.len_utf8()..];
        }
    }
    Some(out)
}

/// The Tasks plugin's `data.json`, as far as lode reads it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tasks {
    global_filter: Option<String>,
    set_done_date: Option<bool>,
    set_created_date: Option<bool>,
    status_settings: Option<Statuses>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Statuses {
    core_statuses: Vec<Configured>,
    custom_statuses: Vec<Configured>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Configured {
    symbol: String,
    name: String,
    next_status_symbol: String,
    r#type: String,
}

impl Tasks {
    /// As the plugin reads its settings: its statuses replace the defaults, and a symbol
    /// named twice keeps its first status.
    fn settings(self) -> Settings {
        let mut statuses: Vec<Status> = Vec::new();
        let configured = self.status_settings.unwrap_or_default();
        for status in configured
            .core_statuses
            .into_iter()
            .chain(configured.custom_statuses)
        {
            if let Some(s) = status.status()
                && statuses.iter().all(|known| known.symbol != s.symbol)
            {
                statuses.push(s);
            }
        }
        if statuses.is_empty() {
            statuses = Settings::default().statuses;
        }
        Settings {
            statuses,
            global_filter: self.global_filter.filter(|f| !f.is_empty()),
            done_date: self.set_done_date.unwrap_or(true),
            created_date: self.set_created_date.unwrap_or(false),
            inbox: Default::default(),
            unread: Vec::new(),
        }
    }
}

impl Configured {
    fn status(self) -> Option<Status> {
        let kind = match self.r#type.as_str() {
            "TODO" => StatusKind::Todo,
            "IN_PROGRESS" => StatusKind::InProgress,
            "DONE" => StatusKind::Done,
            "CANCELLED" => StatusKind::Cancelled,
            "NON_TASK" => StatusKind::NonTask,
            _ => return None,
        };
        let done = kind.done();
        let next = one_char(&self.next_status_symbol).unwrap_or(if done { ' ' } else { 'x' });
        Some(Status {
            symbol: one_char(&self.symbol)?,
            name: self.name,
            next,
            done,
            kind,
        })
    }
}

fn one_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    let c = chars.next()?;
    chars.next().is_none().then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace_with(name: &str, data_json: Option<&str>) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join(".obsidian/plugins/obsidian-tasks-plugin");
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(text) = data_json {
            std::fs::write(dir.join("data.json"), text).unwrap();
        }
        root
    }

    #[test]
    fn reads_the_tasks_plugin_settings() {
        let root = workspace_with(
            "settings-sample",
            Some(
                r##"{
  "globalFilter": "#task",
  "removeGlobalFilter": false,
  "taskFormat": "tasksPluginEmoji",
  "setDoneDate": false,
  "setCancelledDate": true,
  "statusSettings": {
    "coreStatuses": [
      { "symbol": " ", "name": "Todo", "nextStatusSymbol": "x", "availableAsCommand": true, "type": "TODO" },
      { "symbol": "x", "name": "Done", "nextStatusSymbol": " ", "availableAsCommand": true, "type": "DONE" }
    ],
    "customStatuses": [
      { "symbol": "/", "name": "In Progress", "nextStatusSymbol": "x", "availableAsCommand": true, "type": "IN_PROGRESS" },
      { "symbol": "-", "name": "Cancelled", "nextStatusSymbol": " ", "availableAsCommand": true, "type": "CANCELLED" },
      { "symbol": "i", "name": "Info", "nextStatusSymbol": "i", "availableAsCommand": false, "type": "NON_TASK" },
      { "symbol": "x", "name": "Done again", "nextStatusSymbol": "/", "availableAsCommand": false, "type": "TODO" },
      { "symbol": "", "name": "Empty", "nextStatusSymbol": "", "availableAsCommand": false, "type": "TODO" }
    ]
  }
}"##,
            ),
        );
        let settings = load(&root);
        assert_eq!(settings.global_filter.as_deref(), Some("#task"));
        assert!(!settings.done_date);
        let symbols: String = settings.statuses.iter().map(|s| s.symbol).collect();
        assert_eq!(
            symbols, " x/-i",
            "the plugin's statuses, in order, each symbol once"
        );
        let read = |c| settings.status(c).map(|s| (s.kind, s.done));
        use StatusKind::{Cancelled, Done, InProgress, NonTask, Todo};
        assert_eq!(
            [
                read(' '),
                read('x'),
                read('/'),
                read('-'),
                read('i'),
                read('X')
            ],
            [
                Some((Todo, false)),
                Some((Done, true)),
                Some((InProgress, false)),
                Some((Cancelled, true)),
                Some((NonTask, true)),
                None
            ]
        );
        assert_eq!(
            settings.status('/').map(|s| (s.name.as_str(), s.next)),
            Some(("In Progress", 'x'))
        );
    }

    #[test]
    fn a_missing_or_broken_file_gives_the_defaults_and_a_broken_one_says_so() {
        assert_eq!(
            load(&workspace_with("settings-missing", None)),
            Settings::default()
        );
        let broken = load(&workspace_with(
            "settings-broken",
            Some("{ \"globalFilter\": "),
        ));
        assert!(
            matches!(&broken.unread[..], [u] if u.part == SettingsPart::Tasks
                && u.why.contains("obsidian-tasks-plugin/data.json")),
            "{:?}",
            broken.unread
        );
        assert_eq!(
            Settings {
                unread: Vec::new(),
                ..broken
            },
            Settings::default()
        );
        let root = workspace_with("settings-broken-edit", Some("{ \"setDoneDate\": fal"));
        std::fs::write(root.join("n.md"), "- [ ] Pack\n").unwrap();
        let mut ws = crate::workspace::Workspace::open(&root).unwrap();
        let task = ws.notes().next().unwrap().items[0].clone();
        let tick = crate::model::EditRequest {
            path: task.path.clone(),
            item: task.id.clone(),
            rev: task.rev.clone(),
            changes: vec![crate::model::Change::Toggle],
        };
        assert!(
            matches!(
                crate::edit::apply(
                    &mut ws,
                    &tick,
                    crate::model::Day::parse("2026-12-10").unwrap()
                ),
                Err(crate::model::EditError::Refused { .. })
            ),
            "an edit isn't written by defaults the person may have changed"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("n.md")).unwrap(),
            "- [ ] Pack\n"
        );

        std::fs::remove_file(root.join(".obsidian/plugins/obsidian-tasks-plugin/data.json"))
            .unwrap();
        std::fs::write(
            root.join(".obsidian/daily-notes.json"),
            r#"{ "format": "Do MMMM YYYY" }"#,
        )
        .unwrap();
        let mut ws = crate::workspace::Workspace::open(&root).unwrap();
        assert!(
            matches!(
                crate::edit::create(
                    &mut ws,
                    &crate::model::CreateRequest {
                        place: None,
                        text: "Call".into(),
                        changes: Vec::new(),
                    },
                    crate::model::Day::parse("2026-12-10").unwrap()
                ),
                Err(crate::model::EditError::Refused { .. })
            ),
            "a daily note lode can't name isn't added to as Inbox.md"
        );
        assert!(!root.join("Inbox.md").exists());
        assert!(
            crate::edit::apply(
                &mut ws,
                &tick,
                crate::model::Day::parse("2026-12-10").unwrap()
            )
            .is_ok(),
            "an inbox lode can't read doesn't stop a tick"
        );
        let empty_filter = load(&workspace_with(
            "settings-empty",
            Some(r#"{ "globalFilter": "" }"#),
        ));
        assert_eq!(empty_filter, Settings::default());
    }

    #[test]
    fn the_inbox_is_lodes_setting_else_obsidians_daily_note_else_inbox_md() {
        let root = workspace_with("settings-inbox", None);
        let write = |path: &str, text: &str| std::fs::write(root.join(path), text).unwrap();
        let inbox = || {
            load(&root)
                .inbox
                .path_on(crate::model::Day::parse("2026-12-09").unwrap())
                .to_string()
        };
        assert_eq!(inbox(), "Inbox.md");

        let daily =
            r#"{ "folder": "/Journal/", "format": "YYYY/MM/YYYY-MM-DD ddd", "template": "T" }"#;
        write(".obsidian/daily-notes.json", daily);
        assert_eq!(inbox(), "Journal/2026/12/2026-12-09 Wed.md");
        write(".obsidian/core-plugins.json", r#"{ "daily-notes": false }"#);
        assert_eq!(inbox(), "Inbox.md", "the daily notes plugin is off");
        write(
            ".obsidian/core-plugins.json",
            r#"["file-explorer", "daily-notes"]"#,
        );
        assert_eq!(inbox(), "Journal/2026/12/2026-12-09 Wed.md");
        write(
            ".obsidian/daily-notes.json",
            r#"{ "format": "MMMM Do, YYYY" }"#,
        );
        assert_eq!(inbox(), "Inbox.md", "no strftime for Do");
        write(".obsidian/daily-notes.json", "{}");
        assert_eq!(inbox(), "2026-12-09.md");

        write(".lode.toml", "inbox = \"Todo/{date}\"\n");
        assert_eq!(inbox(), "Todo/2026-12-09.md");
        write(".lode.toml", "# mine\ninbox = 'Tasks.md'\n");
        assert_eq!(inbox(), "Tasks.md");
    }
}
