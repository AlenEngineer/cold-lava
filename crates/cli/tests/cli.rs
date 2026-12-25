use lode_engine::{End, RefusedDay};
use serde_json::Value;
use std::process::{Command, Output};

const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example-mine");

fn lode(args: &[&str]) -> Output {
    lode_on(None, args)
}

/// `lode` with `LODE_TODAY` set to `today`, or left as it is.
fn lode_on(today: Option<&str>, args: &[&str]) -> Output {
    let mut lode = Command::new(env!("CARGO_BIN_EXE_lode"));
    if let Some(today) = today {
        lode.env("LODE_TODAY", today);
    }
    lode.args(args).output().unwrap()
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

/// A new folder of the tests' own, made a mine by `lode init`.
fn mine(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let init = lode(&["init", dir.to_str().unwrap()]);
    assert_eq!(init.status.code(), Some(0), "{init:?}");
    dir
}

#[test]
fn a_mistake_exits_1_with_its_reason_on_stderr_only() {
    let mistakes: [(Option<&str>, &[&str]); 14] = [
        (None, &["frobnicate"]),
        (None, &["query", "no-such-workspace"]),
        (None, &["agenda", EXAMPLE, "--started", "+2026-12-10"]),
        (None, &["query", EXAMPLE, "--date", "due"]),
        (None, &["query", EXAMPLE, "--state", "later"]),
        (None, &["query", EXAMPLE, r#"{"due":"2026-12-10"}"#]),
        (None, &["query", EXAMPLE, "--limit"]),
        (None, &["edit", EXAMPLE, "tick it please"]),
        (None, &["history", EXAMPLE, "--opened", "No such note.md"]),
        (
            None,
            &["history", EXAMPLE, "--backfill", "--opened", "Inbox.md"],
        ),
        (None, &["repeat", "every", "day", "--from", "2026-13-01"]),
        (None, &["day", "2026-02-30"]),
        (Some("garbage"), &["agenda", EXAMPLE]),
        (Some("2026-13-01"), &["summary", EXAMPLE]),
    ];
    for (today, args) in mistakes {
        let out = lode_on(today, args);
        assert_eq!(out.status.code(), Some(1), "{today:?} {args:?}");
        assert!(out.stdout.is_empty(), "{today:?} {args:?}");
        assert!(!out.stderr.is_empty(), "{today:?} {args:?}");
    }
    let help = lode_on(Some("garbage"), &["help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("lode query"));
}

#[test]
fn queries_and_refusals_come_back_as_json() {
    let tasks = lode(&["query", EXAMPLE, "--tasks"]);
    assert_eq!(tasks.status.code(), Some(0));
    let tasks = json(&tasks);
    let tasks = tasks.as_array().expect("an array of items");
    assert!(!tasks.is_empty());
    assert!(tasks.iter().all(|t| t["kind"] == "task"));

    let open = json(&lode(&["query", EXAMPLE, r#"{"kind":"task"}"#, "--open"]));
    let open = open.as_array().expect("an array of items");
    assert!(!open.is_empty() && open.len() < tasks.len());
    assert!(open.iter().all(|t| t["done"] == false));

    let found = |flags: &[&str]| {
        let args = [&["query", EXAMPLE][..], flags].concat();
        json(&lode(&args))
            .as_array()
            .expect("an array of items")
            .len()
    };
    let done_on = |day: &str| found(&["--done-after", day, "--done-before", day]);
    assert_eq!((done_on("2026-11-05"), done_on("2026-11-06")), (1, 0));
    assert_eq!(
        found(&["--date", "done:2026-11-05"]),
        1,
        "FIELD:DAY is that day"
    );
    assert_eq!(json(&lode(&["day", "2026-02-28"])), "2026-02-28");
    for command in ["query", "agenda"] {
        let refused = lode(&[command, EXAMPLE, "--on", "2026-02-30"]);
        assert_eq!(refused.status.code(), Some(2), "{command}");
        let ends: Vec<RefusedDay> = serde_json::from_slice(&refused.stdout).expect("ends refused");
        let ends: Vec<_> = (ends.iter())
            .map(|e| (e.field.as_str(), e.end, e.text.as_str()))
            .collect();
        let day = |end| ("day", end, "2026-02-30");
        assert_eq!(ends, [day(End::After), day(End::Before)], "{command}");
    }

    let unknown = lode(&["toggle", EXAMPLE, "0000000000000000"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert_eq!(json(&unknown)["error"], "not-found");
    let gone = lode(&["when", EXAMPLE, "--item", "0000000000000000", "{}"]);
    assert_eq!(gone.status.code(), Some(2));
    assert_eq!(json(&gone)["error"], "not-found");
}

#[test]
fn an_obsidian_vault_is_refused_and_nothing_is_written_into_it() {
    let top = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-vault");
    let _ = std::fs::remove_dir_all(&top);
    let trip = "- [ ] Pack the kit 📅 2026-12-12\n";
    let today = Some("2026-12-11");
    // A vault on its own, and a vault inside a mine, which leaves it out.
    for (vault, mine) in [
        (top.join("Alone"), None),
        (top.join("Mine/Vault"), Some(top.join("Mine"))),
    ] {
        std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
        std::fs::write(vault.join("Trip.md"), trip).unwrap();
        if let Some(mine) = &mine {
            let mine = mine.to_str().unwrap();
            let init = lode(&["init", mine]);
            assert_eq!(init.status.code(), Some(0), "{init:?}");
            let summary = json(&lode_on(today, &["summary", mine]));
            assert_eq!(summary["left_out"], serde_json::json!(["Vault"]));
            let why = "Vault has its own .lode.toml or .obsidian/, so it's left out";
            assert_eq!(summary["left_out_why"], why);
            let tasks = json(&lode(&["query", mine, "--tasks"]));
            assert_eq!(
                tasks,
                serde_json::json!([]),
                "the vault's tasks aren't the mine's"
            );
            for to in ["Vault/Trip.md", "Vault/New.md"] {
                let add = lode_on(today, &["add", mine, "Call Ana", "--to", to]);
                assert_eq!(add.status.code(), Some(2), "{to}: {add:?}");
            }
        }
        let root = vault.to_str().unwrap();
        let child = vault.join("Child");
        for args in [
            &["query", root][..],
            &["toggle", root, "0000000000000000"],
            &["add", root, "Call Ana"],
            &["history", root, "--backfill"],
            &["init", root],
            &["init", child.to_str().unwrap()],
        ] {
            let out = lode_on(today, args);
            assert_eq!(out.status.code(), Some(1), "{args:?}");
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(said.contains("is an Obsidian vault"), "{args:?}: {said}");
        }
        let mut names: Vec<String> = std::fs::read_dir(&vault)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, [".obsidian", "Trip.md"], "nothing new in {root}");
        assert_eq!(
            std::fs::read_to_string(vault.join("Trip.md")).unwrap(),
            trip
        );
    }
    std::fs::remove_dir_all(&top).unwrap();
}

#[test]
fn a_control_character_in_a_folder_name_or_a_note_never_reaches_the_terminal() {
    let top = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-shown");
    let _ = std::fs::remove_dir_all(&top);
    let red = top.join("Red\u{1b}[31m");
    std::fs::create_dir_all(&red).unwrap();
    let refused = lode(&["query", red.to_str().unwrap()]);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains("Red[31m isn't in a mine"), "{said:?}");

    let dir = mine("cli-shown-mine");
    // U+009B starts a sequence as ESC [ does. An item's text holds the others as a space.
    let (path, text) = (
        "Six\u{85}\u{2028}\u{2029}.md",
        "Ring Ana\u{1b}[2J\u{7f}\u{9b}2J",
    );
    std::fs::write(dir.join(path), format!("- [ ] {text}\n")).unwrap();
    let root = dir.to_str().unwrap();
    let lines = lode(&["query", root, "--tasks", "--text-output"]);
    let lines = String::from_utf8_lossy(&lines.stdout);
    assert!(lines.contains("Ring Ana[2J2J"), "{lines:?}");
    // JSON keeps them all, escaped.
    let out = lode(&["query", root, "--tasks"]);
    let item = &json(&out)[0];
    assert_eq!(item["path"], path);
    assert_eq!(item["text"], text);
    let raw = String::from_utf8(out.stdout).unwrap();
    let acted_on = |c: char| c != '\n' && (c.is_control() || "\u{2028}\u{2029}".contains(c));
    assert!(!raw.contains(acted_on), "{raw:?}");
    std::fs::remove_dir_all(&top).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn lode_init_makes_a_mine_only_where_lode_finds_nothing() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-init");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Sub")).unwrap();
    let dir = dir.canonicalize().unwrap();
    let (root, sub) = (dir.to_str().unwrap(), dir.join("Sub"));
    let made = lode(&["init", root]);
    assert_eq!(made.status.code(), Some(0), "{made:?}");
    assert_eq!(json(&made)["mine"], root);
    let lode_toml = std::fs::read_to_string(dir.join(".lode.toml")).unwrap();
    assert_eq!(lode_toml, "format = 1\n");
    // A folder that isn't there yet is made, with the folders above it.
    let fresh = dir.parent().unwrap().join("cli-init-fresh/Nested");
    let _ = std::fs::remove_dir_all(fresh.parent().unwrap());
    let made = lode(&["init", fresh.to_str().unwrap()]);
    assert_eq!(made.status.code(), Some(0), "{made:?}");
    let lode_toml = std::fs::read_to_string(fresh.join(".lode.toml")).unwrap();
    assert_eq!(lode_toml, "format = 1\n");
    std::fs::remove_dir_all(fresh.parent().unwrap()).unwrap();
    let missing = sub.join("Child");
    let gone = format!("lode: There's no folder at {}.\n", missing.display());
    // A path through a file names nothing, so it isn't the file it goes through.
    std::fs::write(dir.join("f.md"), "").unwrap();
    let through = dir.join("f.md/a/b");
    let nothing = format!("lode: There's no folder at {}.\n", through.display());
    for (args, found) in [
        (["init", root], "is a mine already"),
        (["init", sub.to_str().unwrap()], "is in the mine at"),
        (["init", missing.to_str().unwrap()], "is in the mine at"),
        // The engine's words, which the app shows too: the CLI adds none of its own.
        (["summary", missing.to_str().unwrap()], gone.as_str()),
        (["summary", through.to_str().unwrap()], nothing.as_str()),
    ] {
        let out = lode(&args);
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(said.contains(found), "{args:?}: {said}");
    }
    assert!(!sub.join(".lode.toml").exists(), "no mine inside another");
    assert!(!missing.exists(), "nothing made where it's refused");
    let from_sub = json(&lode(&["summary", sub.to_str().unwrap()]));
    assert_eq!(from_sub["root"], root, "a folder in a mine opens it");
    assert_eq!(json(&lode(&["find", sub.to_str().unwrap()]))["mine"], root);
    std::fs::remove_file(dir.join(".lode.toml")).unwrap();
    let nothing = lode(&["find", root]);
    assert_eq!(nothing.status.code(), Some(2), "{nothing:?}");
    assert_eq!(json(&nothing)["unopened"], "nothing", "{nothing:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn lode_watch_ends_with_why_when_the_mine_stops_opening_but_not_while_lode_toml_is_saved() {
    use std::io::{BufRead, BufReader, Read};
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let dir = mine("cli-watch-closes");
    let lode_toml = dir.join(".lode.toml");
    let mut watch = Command::new(env!("CARGO_BIN_EXE_lode"))
        .args(["watch", dir.to_str().unwrap()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (said, lines) = std::sync::mpsc::channel();
    let out = BufReader::new(watch.stdout.take().unwrap());
    std::thread::spawn(move || out.lines().for_each(|line| drop(said.send(line))));
    let deadline = Instant::now() + Duration::from_secs(10);
    for n in 0.. {
        assert!(
            Instant::now() < deadline,
            "lode watch never said a note changed"
        );
        std::fs::write(dir.join("n.md"), format!("- [ ] {n}\n")).unwrap();
        if lines.recv_timeout(Duration::from_millis(100)).is_ok() {
            break;
        }
    }

    // vim saves so: the old file moved aside, and a new one written a moment later.
    std::fs::rename(&lode_toml, dir.join(".lode.toml~")).unwrap();
    std::thread::sleep(Duration::from_millis(10));
    std::fs::write(&lode_toml, "format = 1\ninbox = \"Inbox.md\"\n").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        watch.try_wait().unwrap().is_none(),
        "the mine opens, so it is still watched"
    );

    std::fs::write(&lode_toml, "format = 2\n").unwrap();
    let ended = loop {
        if let Some(ended) = watch.try_wait().unwrap() {
            break ended;
        }
        if Instant::now() > deadline + Duration::from_secs(10) {
            watch.kill().unwrap();
            panic!("lode watch kept watching a folder that no longer opens");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut why = String::new();
    watch
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut why)
        .unwrap();
    assert_eq!(ended.code(), Some(1));
    assert!(why.contains(".lode.toml:1 says format = 2"), "{why}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn set_status_takes_the_word_an_items_state_holds_and_cancel_sets_cancelled() {
    let dir = mine("cli-statuses");
    std::fs::write(dir.join("n.md"), "- [ ] a\n- [ ] b\n").unwrap();
    let root = dir.to_str().unwrap();
    let tasks = json(&lode(&["query", root, "--tasks"]));
    let [a, b] = &tasks.as_array().expect("an array of items")[..] else {
        panic!("{tasks}")
    };
    let doing = serde_json::json!({
        "path": a["path"], "item": a["id"], "rev": a["rev"],
        "changes": [{"op": "set-status", "state": "doing"}],
    });
    let today = Some("2026-12-11");
    let edit = lode_on(today, &["edit", root, &doing.to_string()]);
    assert_eq!(edit.status.code(), Some(0), "{edit:?}");
    let cancel = lode_on(today, &["cancel", root, b["id"].as_str().unwrap()]);
    assert_eq!(cancel.status.code(), Some(0), "{cancel:?}");
    assert_eq!(
        std::fs::read_to_string(dir.join("n.md")).unwrap(),
        "- [/] a\n- [-] b cancelled:2026-12-11\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_summary_and_a_search_come_back_as_json() {
    let summary = json(&lode(&["summary", EXAMPLE]));
    assert!(
        summary["notes"].as_u64().is_some_and(|n| n > 20),
        "{summary}"
    );
    let inbox = summary["inbox"]["path"].as_str().unwrap_or_default();
    assert!(inbox.starts_with("Journal/"), "today's daily note: {inbox}");
    let unset = json(&lode_on(Some(""), &["summary", EXAMPLE]));
    assert_eq!(
        unset["inbox"], summary["inbox"],
        "an empty LODE_TODAY is unset"
    );

    let hits = json(&lode(&["search", EXAMPLE, "OLYMPUS"]));
    assert_eq!(hits[0]["path"], "Inbox/Loose thought.md", "{hits}");
}

/// The CLI's only check that `lode add` without `--to` succeeds.
#[test]
fn lode_add_writes_to_todays_note_named_as_the_date_setting_says() {
    let dir = mine("cli-daily");
    let lode_toml = "format = 1\ninbox = \"Journal/{date}\"\ndate = \"DD.MM.YYYY\"\n";
    std::fs::write(dir.join(".lode.toml"), lode_toml).unwrap();
    let added = lode_on(
        Some("2026-12-12"),
        &["add", dir.to_str().unwrap(), "Call Ana due:2026-12-24"],
    );
    assert_eq!(added.status.code(), Some(0), "{added:?}");
    assert_eq!(json(&added)["created"]["path"], "Journal/12.12.2026.md");
    let note = std::fs::read_to_string(dir.join("Journal/12.12.2026.md")).unwrap();
    assert_eq!(note, "- [ ] Call Ana due:2026-12-24\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What the app's Settings reads, previews and saves, which the harness asks through `lode`.
#[test]
fn lode_settings_shows_previews_and_saves_the_inbox() {
    let dir = mine("cli-settings");
    let root = dir.to_str().unwrap();
    let read = json(&lode(&["settings", root]));
    assert_eq!(read["inbox"], Value::Null, "{read}");
    assert_eq!(read["defaults"]["inbox"], "Inbox.md", "{read}");

    let preview = |settings: &str| {
        json(&lode_on(
            Some("2026-12-12"),
            &["settings", "--preview", settings],
        ))
    };
    let daily = preview(r#"{"inbox": "Journal/{date}", "date": "DD.MM.YYYY"}"#);
    assert_eq!(daily["path"], "Journal/12.12.2026.md", "{daily}");
    let refused = preview(r#"{"inbox": "Journal/{date}", "date": "Do MMMM"}"#);
    assert_eq!(
        refused["daily"], true,
        "still a daily inbox's date: {refused}"
    );
    assert_eq!(refused["refused"][0]["key"], "date", "{refused}");
    let why = refused["refused"][0]["why"].as_str().unwrap_or_default();
    assert!(!why.is_empty(), "a reason is given: {refused}");

    let unset = r#"{"inbox": null, "date": null}"#;
    let set = r#"{"inbox": "Journal/{date}", "date": "DD.MM.YYYY"}"#;
    let saved = lode(&["settings", root, "--save", set, "--was", unset]);
    assert_eq!(json(&saved)["date"], "DD.MM.YYYY", "{saved:?}");
    let file = std::fs::read_to_string(dir.join(".lode.toml")).unwrap();
    let written = "format = 1\ninbox = \"Journal/{date}\"\ndate = \"DD.MM.YYYY\"\n";
    assert_eq!(file, written);

    // A default written by hand is printed as written, so each printed view is the next `--was`.
    let by_hand = "format = 1\ninbox = \"Inbox.md\"\n";
    std::fs::write(dir.join(".lode.toml"), by_hand).unwrap();
    let mut shown = lode(&["settings", root]).stdout;
    for date in ["DD.MM.YYYY", "YYYY/MM/DD"] {
        let next = format!(r#"{{"inbox": "Inbox.md", "date": "{date}"}}"#);
        let was = String::from_utf8(shown).unwrap();
        let saved = lode(&["settings", root, "--save", &next, "--was", &was]);
        assert_eq!(saved.status.code(), Some(0), "after {was}: {saved:?}");
        assert_eq!(json(&saved)["inbox"], "Inbox.md", "{saved:?}");
        shown = saved.stdout;
    }
    let file = std::fs::read_to_string(dir.join(".lode.toml")).unwrap();
    assert_eq!(file, format!("{by_hand}date = \"YYYY/MM/DD\"\n"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_link_by_a_name_two_notes_have_is_listed_with_both_and_leads_to_neither() {
    let mine = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-ambiguous");
    let _ = std::fs::remove_dir_all(&mine);
    for (path, text) in [
        (".lode.toml", "format = 1\n"),
        ("Trip.md", "Pack for [[Lode]] and [[Concepts/Lode]].\n"),
        ("Concepts/Lode.md", "# Lode\n"),
        ("Mines/Lode.md", "# Lode\n"),
    ] {
        let at = mine.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    let root = mine.to_str().unwrap();
    let listed = json(&lode(&["links", root, "--ambiguous"]));
    let link = serde_json::json!({
        "target": "Lode", "embed": false, "form": "wiki", "line": 0,
        "ambiguous": ["Concepts/Lode.md", "Mines/Lode.md"],
    });
    assert_eq!(
        listed,
        serde_json::json!([{ "from": "Trip.md", "link": link }])
    );
    let graph = json(&lode(&["links", root]));
    assert_eq!(graph["Trip.md"], serde_json::json!(["Concepts/Lode.md"]));
    std::fs::remove_dir_all(&mine).unwrap();
}

#[test]
fn tasks_with_a_field_lode_cant_trust_are_found_counted_and_shown_with_why() {
    let dir = mine("cli-problems");
    let note = "- [ ] Water the fern every:fortnightly\n- [ ] Pack due:2026-12-12\n";
    std::fs::write(dir.join("n.md"), note).unwrap();
    let root = dir.to_str().unwrap();
    let found = json(&lode(&["query", root, "--problems"]));
    let [fern] = &found.as_array().expect("an array of items")[..] else {
        panic!("{found}")
    };
    assert_eq!(
        (&fern["text"], &fern["problems"][0]["word"]),
        (&"Water the fern".into(), &"every:fortnightly".into())
    );
    let shown = lode(&["query", root, "--problems", "--text-output"]);
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(
        shown.starts_with(
            "n.md:1  [ ] Water the fern  (fix every:fortnightly: lode can't follow the repeat rule"
        ),
        "{shown}"
    );
    let summary = json(&lode_on(Some("2026-12-11"), &["summary", root]));
    assert_eq!(
        (&summary["tasks"], &summary["problem_tasks"]),
        (&2.into(), &1.into())
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn history_says_why_when_git_cant_run_in_a_repository() {
    let dir = mine("cli-history-no-git");
    std::fs::create_dir(dir.join(".git")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_lode"))
        .args(["history", dir.to_str().unwrap()])
        .env("PATH", dir.join("no-programs-here"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let history = json(&out);
    assert_eq!(history["git"], false);
    let why = history["problems"][0].as_str().expect("a problem");
    assert!(why.contains("can't run git"), "{why}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn opened_with_a_log_it_cant_read_exits_1_since_nothing_was_logged() {
    use std::os::unix::fs::PermissionsExt;
    let dir = mine("cli-opened-unread");
    std::fs::write(dir.join("a.md"), "# A\n").unwrap();
    let root = dir.to_str().unwrap();
    assert_eq!(lode(&["history", root]).status.code(), Some(0));
    let logs = dir.join(".lode/history");
    let log = std::fs::read_dir(&logs).unwrap().next().unwrap().unwrap();
    std::fs::set_permissions(log.path(), std::fs::Permissions::from_mode(0o000)).unwrap();
    let out = lode(&["history", root, "--opened", "a.md"]);
    std::fs::set_permissions(log.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("couldn't read"));
    std::fs::remove_dir_all(&dir).unwrap();
}
