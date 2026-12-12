//! The workspace's settings, from lode's own `.lode.toml`.

use crate::model::{DateFormat, Inbox, RelPath, Settings};
use serde::Deserialize;

/// `.lode.toml` as written. `format` decides whether the folder is a mine (`mine.rs`), so it is
/// kept where it was written; every setting is held as any TOML value and checked where it's
/// read, so a wrong one refuses what it sets and nothing else (docs/mine.md).
#[derive(Deserialize)]
pub(crate) struct Lode {
    pub(crate) format: Option<toml::Spanned<toml::Value>>,
    inbox: Option<toml::Value>,
    date: Option<toml::Value>,
}

/// Never fails: a setting the mine's `.lode.toml` leaves out is its default. While lode can't
/// follow `inbox` or `date`, `Settings::unread` says why, so a client can say so, and a new task
/// that would go to the inbox is refused.
pub(crate) fn load(lode: &Lode) -> Settings {
    match inbox(lode) {
        Ok(inbox) => Settings {
            inbox,
            unread: Vec::new(),
        },
        Err(unread) => Settings {
            inbox: Inbox::default(),
            unread,
        },
    }
}

/// The inbox `.lode.toml` sets: `inbox = "Inbox.md"` is one note, `inbox = "Journal/{date}.md"`
/// one a day, its `{date}` written as `date` says, and `.md` is added to a path without it. Else
/// why lode can't follow `inbox` or `date`: a wrong type, a token `date` doesn't have, or a path
/// lode refuses. A path is checked once both can be read.
fn inbox(lode: &Lode) -> Result<Inbox, Vec<String>> {
    let (path, date) = match (path(lode), date(lode)) {
        (Ok(path), Ok(date)) => (path, date),
        (path, date) => return Err([path.err(), date.err()].into_iter().flatten().collect()),
    };
    let Some(path) = path else {
        return Ok(Inbox::default());
    };
    let shaped = RelPath::new(path.replace("{date}", &date.shape()));
    let shaped = shaped.map_err(|e| vec![format!(".lode.toml: inbox {path:?}: {e}")])?;
    Ok(if path.contains("{date}") {
        Inbox::Daily {
            pattern: path,
            date,
        }
    } else {
        Inbox::Note { path: shaped }
    })
}

/// `.lode.toml`'s `inbox` as written, `.md` added when missing: `None` when it sets none.
fn path(lode: &Lode) -> Result<Option<String>, String> {
    match &lode.inbox {
        None => Ok(None),
        Some(toml::Value::String(path)) if path.ends_with(".md") => Ok(Some(path.clone())),
        Some(toml::Value::String(path)) => Ok(Some(format!("{path}.md"))),
        Some(_) => Err(".lode.toml: inbox is a path in quotes, like inbox = \"Inbox.md\"".into()),
    }
}

/// `.lode.toml`'s `date`, how `{date}` in `inbox` is written: `YYYY-MM-DD` when it sets none.
fn date(lode: &Lode) -> Result<DateFormat, String> {
    let written = match &lode.date {
        None => "YYYY-MM-DD",
        Some(toml::Value::String(written)) => written,
        Some(_) => {
            return Err(
                ".lode.toml: date is a format in quotes, like date = \"DD.MM.YYYY\"".into(),
            );
        }
    };
    DateFormat::parse(written).map_err(|why| format!(".lode.toml: date {written:?}: {why}"))
}

#[cfg(test)]
mod tests {
    use crate::model::{CreateRequest, Day, EditError};
    use crate::workspace::Workspace;

    #[test]
    fn an_inbox_lode_cant_read_refuses_new_tasks_there_and_nothing_else() {
        let root = crate::write::tests::mine("settings-broken");
        std::fs::write(root.join("n.md"), "- [ ] Pack\n").unwrap();
        std::fs::create_dir(root.join(".obsidian")).unwrap();
        let day = Day::parse("2026-12-10").unwrap();
        // What `.lode.toml` sets besides `format`, and words of why lode refuses it.
        let rows = [
            ("inbox = 3", &["inbox is a path in quotes"][..]),
            (
                "inbox = \"/Journal/{date}\"",
                &["inbox \"/Journal/{date}.md\"", "\"/Journal/YYYY-MM-DD.md\""],
            ),
            (
                "inbox = \"Journal/{date}\"\ndate = \"YYYY/MM/\"",
                &["\"Journal/YYYY/MM/.md\""],
            ),
            ("date = 2026", &["date is a format in quotes"]),
            (
                "inbox = \"Journal/{date}\"\ndate = \"Do MMMM YYYY\"",
                &["date \"Do MMMM YYYY\"", "\"Do\" isn't one"],
            ),
            ("date = \"dd\"", &["\"dd\" isn't one"]),
            ("date = \"YYYY-MM-DD hh\"", &["\"hh\" isn't one"]),
        ];
        for (set, said) in rows {
            let lode = format!("format = 1\n{set}\n");
            std::fs::write(root.join(".lode.toml"), &lode).unwrap();
            let mut ws = Workspace::open(&root).unwrap();
            let unread = ws.settings().unread.clone();
            let [why] = &unread[..] else {
                panic!("{lode}: {unread:?}")
            };
            assert!(said.iter().all(|s| why.contains(s)), "{lode}: {why}");
            assert_eq!(ws.summary(day).inbox, None, "{lode}");
            let add = CreateRequest {
                place: None,
                text: "Call".into(),
                changes: Vec::new(),
            };
            let added = crate::edit::create(&mut ws, &add, day);
            let refused =
                |e: &EditError| matches!(e, EditError::Refused { why: r } if r.contains(why));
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
            summary.inbox.map(|path| path.to_string())
        };
        assert_eq!(inbox("2026-12-09").as_deref(), Some("Inbox.md"));
        let write = |text: &str| std::fs::write(root.join(".lode.toml"), text).unwrap();
        write("# mine\nformat = 1\ninbox = 'Tasks.md'\n");
        assert_eq!(inbox("2026-12-09").as_deref(), Some("Tasks.md"));
        // `date`, a day, and the day as it writes it. 2027-01-03 is a Sunday in the 53rd week of
        // 2026, as ISO counts weeks; 2026-01-05 is in the 2nd.
        let rows = [
            (None, "2027-01-03", "2027-01-03"),
            (Some("YYYY"), "2027-01-03", "2027"),
            (Some("YY"), "2027-01-03", "27"),
            (Some("MMMM"), "2027-01-03", "January"),
            (Some("MMM"), "2027-01-03", "Jan"),
            (Some("MM"), "2027-01-03", "01"),
            (Some("M"), "2027-01-03", "1"),
            (Some("DDDD"), "2027-01-03", "003"),
            (Some("DDD"), "2027-01-03", "3"),
            (Some("DD"), "2027-01-03", "03"),
            (Some("D"), "2027-01-03", "3"),
            (Some("dddd"), "2027-01-03", "Sunday"),
            (Some("ddd"), "2027-01-03", "Sun"),
            (Some("d"), "2027-01-03", "0"),
            (Some("E"), "2027-01-03", "7"),
            (Some("WW"), "2026-01-05", "02"),
            (Some("W"), "2026-01-05", "2"),
            (Some("GGGG"), "2027-01-03", "2026"),
            (Some("DD.MM.YYYY"), "2027-01-03", "03.01.2027"),
            (Some("YYYY/MM/DD"), "2027-01-03", "2027/01/03"),
            (Some("[Week] W, dddd"), "2027-01-03", "Week 53, Sunday"),
        ];
        for (date, day, written) in rows {
            let date = date.map(|date| format!("date = {date:?}\n"));
            let date = date.unwrap_or_default();
            write(&format!("format = 1\ninbox = \"Todo/{{date}}\"\n{date}"));
            let want = format!("Todo/{written}.md");
            assert_eq!(inbox(day), Some(want), "{date}");
        }
    }
}
