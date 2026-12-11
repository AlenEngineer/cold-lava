//! The workspace's settings, read from Obsidian's files under `.obsidian/` when present, and
//! from lode's own `.lode.toml`.

use crate::model::{Inbox, RelPath, Settings};
use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Never fails: a missing file gives the defaults, and one lode can't read or follow gives them
/// too, with what went wrong in `Settings::unread` so a client can say so.
pub fn load(root: &Path) -> Settings {
    let mut unread = Vec::new();
    let inbox = inbox(root, &mut unread);
    Settings { inbox, unread }
}

/// The bytes of the settings file at `path`, `None` when there is none. One lode can't read is
/// `None` too, and why goes in `unread`.
fn read(root: &Path, path: &str, unread: &mut Vec<String>) -> Option<Vec<u8>> {
    match fs::read(root.join(path)) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            unread.push(format!("{path}: {e}"));
            None
        }
    }
}

/// `.lode.toml`'s `inbox`, else Obsidian's daily notes when they're set up and on, else
/// `Inbox.md`.
fn inbox(root: &Path, unread: &mut Vec<String>) -> Inbox {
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
fn lodes(root: &Path, unread: &mut Vec<String>) -> Option<Inbox> {
    let bytes = read(root, ".lode.toml", unread)?;
    let lode = std::str::from_utf8(&bytes)
        .map_err(|e| e.to_string())
        .and_then(|text| toml::from_str::<Lode>(text).map_err(|e| e.to_string()));
    let path = match lode {
        Ok(lode) => lode.inbox?,
        Err(e) => {
            unread.push(format!(".lode.toml: {e}"));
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
            unread.push(format!(".lode.toml: inbox {path:?}: {e}"));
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
fn daily_notes(root: &Path, unread: &mut Vec<String>) -> Option<Inbox> {
    let file = ".obsidian/daily-notes.json";
    let bytes = read(root, file, unread)?;
    if core_plugin_off(&root.join(".obsidian"), "daily-notes") {
        return None;
    }
    let daily: DailyNotes = match serde_json::from_slice(&bytes) {
        Ok(daily) => daily,
        Err(e) => {
            unread.push(format!("{file}: {e}"));
            return None;
        }
    };
    let format = match daily.format.trim() {
        "" => "YYYY-MM-DD",
        format => format,
    };
    let Some(format) = strftime(format) else {
        unread.push(format!(
            "{file}: lode can't name daily notes by the format {format:?}"
        ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace_with(name: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".obsidian")).unwrap();
        root
    }

    #[test]
    fn an_inbox_lode_cant_read_refuses_new_tasks_there_and_nothing_else() {
        let root = workspace_with("settings-broken");
        std::fs::write(root.join("n.md"), "- [ ] Pack\n").unwrap();
        std::fs::write(
            root.join(".obsidian/daily-notes.json"),
            r#"{ "format": "Do MMMM YYYY" }"#,
        )
        .unwrap();
        let mut ws = crate::workspace::Workspace::open(&root).unwrap();
        let day = crate::model::Day::parse("2026-12-10").unwrap();
        assert!(
            matches!(
                crate::edit::create(
                    &mut ws,
                    &crate::model::CreateRequest {
                        place: None,
                        text: "Call".into(),
                        changes: Vec::new(),
                    },
                    day
                ),
                Err(crate::model::EditError::Refused { .. })
            ),
            "a daily note lode can't name isn't added to as Inbox.md"
        );
        assert!(!root.join("Inbox.md").exists());
        let task = ws.notes().next().unwrap().items[0].clone();
        let tick = crate::model::EditRequest {
            path: task.path.clone(),
            item: task.id.clone(),
            rev: task.rev.clone(),
            changes: vec![crate::model::Change::Toggle],
        };
        assert!(
            crate::edit::apply(&mut ws, &tick, day).is_ok(),
            "an inbox lode can't read doesn't stop a tick"
        );
    }

    #[test]
    fn the_inbox_is_lodes_setting_else_obsidians_daily_note_else_inbox_md() {
        let root = workspace_with("settings-inbox");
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
