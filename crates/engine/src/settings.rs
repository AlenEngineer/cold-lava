//! The workspace's settings, read from Obsidian's files under `.obsidian/` when present.

use crate::model::{Settings, Status, StatusKind};
use serde::Deserialize;
use std::path::Path;

/// Never fails: a missing or unreadable file gives the defaults.
pub fn load(root: &Path) -> Settings {
    let file = root.join(".obsidian/plugins/obsidian-tasks-plugin/data.json");
    let tasks: Option<Tasks> = std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    tasks.map_or_else(Settings::default, Tasks::settings)
}

/// The Tasks plugin's `data.json`, as far as lode reads it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tasks {
    global_filter: Option<String>,
    set_done_date: Option<bool>,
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
            inbox: Default::default(),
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
    fn a_missing_or_broken_file_gives_the_defaults() {
        assert_eq!(
            load(&workspace_with("settings-missing", None)),
            Settings::default()
        );
        assert_eq!(
            load(&workspace_with(
                "settings-broken",
                Some("{ \"globalFilter\": ")
            )),
            Settings::default()
        );
        let empty_filter = load(&workspace_with(
            "settings-empty",
            Some(r#"{ "globalFilter": "" }"#),
        ));
        assert_eq!(empty_filter, Settings::default());
    }
}
