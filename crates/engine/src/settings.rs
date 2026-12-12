//! The workspace's settings, from lode's own `.lode.toml`.

use crate::model::{Inbox, RelPath, Settings};
use serde::Deserialize;

/// `.lode.toml` as written. `format` decides whether the folder is a mine (`mine.rs`), so it is
/// kept where it was written; every setting is held as any TOML value and checked where it's
/// read, so a wrong one refuses what it sets and nothing else (docs/mine.md).
#[derive(Deserialize)]
pub(crate) struct Lode {
    pub(crate) format: Option<toml::Spanned<toml::Value>>,
    inbox: Option<toml::Value>,
}

/// Never fails: a setting the mine's `.lode.toml` leaves out is its default, and one lode can't
/// follow is its default too, with why in `Settings::unread` so a client can say so.
pub(crate) fn load(lode: &Lode) -> Settings {
    let mut unread = Vec::new();
    let inbox = inbox(lode, &mut unread).unwrap_or_default();
    Settings { inbox, unread }
}

/// `.lode.toml`'s `inbox`: `inbox = "Inbox.md"` is one note, `inbox = "Journal/{date}.md"` one a
/// day, and `.md` is added to a path without it. `None` when it sets none, or when lode can't
/// follow it, which then goes in `unread`.
fn inbox(lode: &Lode, unread: &mut Vec<String>) -> Option<Inbox> {
    let path = match &lode.inbox {
        None => return None,
        Some(toml::Value::String(path)) => path.clone(),
        Some(_) => {
            unread.push(".lode.toml: inbox is a path in quotes, like inbox = \"Inbox.md\"".into());
            return None;
        }
    };
    let path = if path.ends_with(".md") {
        path
    } else {
        format!("{path}.md")
    };
    if path.contains("{date}") {
        return Some(Inbox::Daily { pattern: path });
    }
    match RelPath::new(&path) {
        Ok(path) => Some(Inbox::Note { path }),
        Err(e) => {
            unread.push(format!(".lode.toml: inbox {path:?}: {e}"));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::model::Day;
    use crate::workspace::Workspace;

    #[test]
    fn an_inbox_lode_cant_read_refuses_new_tasks_there_and_nothing_else() {
        let root = crate::write::tests::mine("settings-broken");
        std::fs::write(root.join("n.md"), "- [ ] Pack\n").unwrap();
        std::fs::create_dir(root.join(".obsidian")).unwrap();
        std::fs::write(root.join(".lode.toml"), "format = 1\ninbox = 3\n").unwrap();
        let mut ws = Workspace::open(&root).unwrap();
        let day = Day::parse("2026-12-10").unwrap();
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
            "an inbox lode can't read isn't added to as Inbox.md"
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
    fn the_inbox_is_lodes_setting_else_inbox_md() {
        let root = crate::write::tests::mine("settings-inbox");
        let inbox = || {
            let day = Day::parse("2026-12-09").unwrap();
            Workspace::open(&root)
                .unwrap()
                .summary(day)
                .inbox
                .to_string()
        };
        assert_eq!(inbox(), "Inbox.md");
        let write = |text: &str| std::fs::write(root.join(".lode.toml"), text).unwrap();
        write("format = 1\ninbox = \"Todo/{date}\"\n");
        assert_eq!(inbox(), "Todo/2026-12-09.md");
        write("# mine\nformat = 1\ninbox = 'Tasks.md'\n");
        assert_eq!(inbox(), "Tasks.md");
    }
}
