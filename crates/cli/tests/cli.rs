use lode_engine::{End, RefusedDay};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example-mine");

fn command(args: &[&str]) -> Command {
    let mut lode = Command::new(env!("CARGO_BIN_EXE_lode"));
    lode.args(args);
    lode
}

fn lode(args: &[&str]) -> Output {
    lode_on(None, args)
}

/// `lode` with `LODE_TODAY` set to `today`, or left as it is.
fn lode_on(today: Option<&str>, args: &[&str]) -> Output {
    let today = today.map(|today| ("LODE_TODAY", today));
    command(args).envs(today).output().unwrap()
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

/// An empty folder of the test's own. It stays when the test ends, and the next run empties it.
fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `files` under `dir`, each a path and its text, with the folders they are in.
fn put(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
}

/// `folder` made a mine by `lode init`, holding `files`.
fn mine(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = folder(name);
    let init = lode(&["init", dir.to_str().unwrap()]);
    assert_eq!(init.status.code(), Some(0), "{init:?}");
    put(&dir, files);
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
    let next = |times: &[&str]| {
        let args = [
            &["repeat", "every day", "--from", "2026-12-31", "-n", "1"],
            times,
        ]
        .concat();
        json(&lode(&args))["next"].clone()
    };
    assert_eq!(next(&[]), serde_json::json!([{"day": "2027-01-01"}]));
    let nine = serde_json::json!([{"day": "2027-01-01", "time": "09:00"}]);
    assert_eq!(next(&["--times", "09:00"]), nine);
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
    let trip = "- [ ] Pack the kit 📅 2026-12-12\n";
    let today = Some("2026-12-11");
    let alone = folder("cli-vault");
    put(&alone, &[(".obsidian/app.json", "{}"), ("Trip.md", trip)]);
    let (root, child) = (alone.to_str().unwrap(), alone.join("Child"));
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

    // A mine leaves out a vault inside it, and `lode init` succeeds on a folder holding one.
    let around = folder("cli-vault-inside");
    put(
        &around,
        &[("Vault/.obsidian/app.json", "{}"), ("Vault/Trip.md", trip)],
    );
    let root = around.to_str().unwrap();
    let init = lode(&["init", root]);
    assert_eq!(init.status.code(), Some(0), "{init:?}");
    let why = "Vault has its own .lode.toml or .obsidian/, so it's left out";
    let summary = json(&lode_on(today, &["summary", root]));
    assert_eq!(summary["left_out"], serde_json::json!(["Vault"]));
    assert_eq!(summary["left_out_why"], why);
    let reads = summary["reads"].as_str().unwrap();
    let root_said = summary["root"].as_str().unwrap();
    for said in [root_said, "hidden files", "node_modules", "symlinks"] {
        assert!(reads.contains(said), "{said}: {reads}");
    }
    let tasks = json(&lode(&["query", root, "--tasks"]));
    assert_eq!(tasks, serde_json::json!([]), "its tasks aren't the mine's");
    let render = lode(&["render", root, "Vault/Trip.md"]);
    assert_eq!(render.status.code(), Some(1), "{render:?}");
    assert!(render.stdout.is_empty(), "{render:?}");
    assert!(
        String::from_utf8_lossy(&render.stderr).contains("no note Vault/Trip.md"),
        "{render:?}"
    );
    for to in ["Vault/Trip.md", "Vault/New.md"] {
        let add = lode_on(today, &["add", root, "Call Ana", "--to", to]);
        assert_eq!(add.status.code(), Some(2), "{to}: {add:?}");
        let said = json(&add)["why"].to_string();
        assert!(said.contains(why), "{to}: {said}");
    }

    for vault in [alone, around.join("Vault")] {
        let entries = std::fs::read_dir(&vault).unwrap();
        let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, [".obsidian", "Trip.md"], "nothing new in {vault:?}");
        let kept = std::fs::read_to_string(vault.join("Trip.md")).unwrap();
        assert_eq!(kept, trip);
    }
}

#[test]
fn a_control_character_in_a_folder_name_or_a_note_never_reaches_the_terminal() {
    let red = folder("cli-shown/Red\u{1b}[31m");
    let refused = lode(&["query", red.to_str().unwrap()]);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains("Red[31m isn't in a mine"), "{said:?}");

    // U+009B starts a sequence as ESC [ does. An item's text holds the others as a space.
    let (path, text) = (
        "Six\u{85}\u{2028}\u{2029}.md",
        "Ring Ana\u{1b}[2J\u{7f}\u{9b}2J",
    );
    let dir = mine("cli-shown-mine", &[(path, &format!("- [ ] {text}\n"))]);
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
}

#[test]
fn lode_init_makes_a_mine_only_where_lode_finds_nothing() {
    let dir = folder("cli-init").canonicalize().unwrap();
    // A folder that already holds content, or isn't there yet, can be made a mine.
    put(&dir, &[("Sub/n.md", ""), ("f.md", "")]);
    let fresh = folder("cli-init-fresh").canonicalize().unwrap();
    for made in [dir.clone(), fresh.join("New/Nested")] {
        let init = lode(&["init", made.to_str().unwrap()]);
        assert_eq!(init.status.code(), Some(0), "{init:?}");
        assert_eq!(json(&init)["mine"], made.to_str().unwrap());
        let lode_toml = std::fs::read_to_string(made.join(".lode.toml")).unwrap();
        assert_eq!(lode_toml, "format = 1\n");
    }
    // A path through a file names nothing, so it isn't the file it goes through.
    let (root, sub) = (dir.to_str().unwrap(), dir.join("Sub"));
    let missing = sub.join("Child");
    let gone = format!("lode: There's no folder at {}.\n", missing.display());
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
}

#[test]
fn lode_watch_ends_with_why_when_the_mine_stops_opening_but_not_while_lode_toml_is_saved() {
    use std::io::{BufRead, BufReader, Read};
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let dir = mine("cli-watch-closes", &[]);
    let lode_toml = dir.join(".lode.toml");
    let mut watch = command(&["watch", dir.to_str().unwrap()])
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
}

#[test]
fn set_status_takes_the_word_an_items_state_holds_and_cancel_sets_cancelled() {
    let dir = mine("cli-statuses", &[("n.md", "- [ ] a\n- [ ] b\n")]);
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
}

#[test]
fn the_summary_a_search_the_tags_and_the_notes_come_back_as_json() {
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

    let all = json(&lode(&["tags", EXAMPLE]));
    assert_eq!(all, summary["tags"]);
    let some = json(&lode(&["tags", EXAMPLE, "--prefix", "TRIP"]));
    let trip = |tag: &&Value| tag["tag"].as_str().is_some_and(|t| t.starts_with("trip"));
    let mut want: Vec<Value> = (all.as_array().unwrap().iter())
        .filter(trip)
        .cloned()
        .collect();
    let whole = want.iter_mut().find(|tag| tag["tag"] == "trip").unwrap();
    whole["exact"] = true.into();
    assert_eq!(some, serde_json::json!(want));

    let find = |flags: &[&str]| {
        json(&lode(
            &[&["notes", EXAMPLE, "--search", "krakatoa"], flags].concat(),
        ))
    };
    let (plain, mut linked) = (find(&[]), find(&["--links"]));
    assert_eq!(linked[0]["link"], "Krakatoa", "{linked}");
    for row in linked.as_array_mut().unwrap() {
        row.as_object_mut().unwrap().remove("link");
    }
    assert_eq!(linked, plain, "only --links gives each note's link");
}

/// The CLI's only check that `lode add` without `--to` succeeds.
#[test]
fn lode_add_writes_to_todays_note_named_as_the_date_setting_says() {
    let lode_toml = "format = 1\ninbox = \"Journal/{date}\"\ndate = \"DD.MM.YYYY\"\n";
    let dir = mine("cli-daily", &[(".lode.toml", lode_toml)]);
    let added = lode_on(
        Some("2026-12-12"),
        &["add", dir.to_str().unwrap(), "Call Ana due:2026-12-24"],
    );
    assert_eq!(added.status.code(), Some(0), "{added:?}");
    assert_eq!(json(&added)["created"]["path"], "Journal/12.12.2026.md");
    let note = std::fs::read_to_string(dir.join("Journal/12.12.2026.md")).unwrap();
    assert_eq!(note, "- [ ] Call Ana due:2026-12-24\n");
}

/// What the app's Settings reads, previews and saves, which the harness asks through `lode`.
#[test]
fn lode_settings_shows_previews_and_saves_the_inbox() {
    let dir = mine("cli-settings", &[]);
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
}

#[test]
fn a_link_by_a_name_two_notes_have_is_listed_with_both_and_leads_to_neither() {
    let files = [
        ("Trip.md", "Pack for [[Lode]] and [[Concepts/Lode]].\n"),
        ("Concepts/Lode.md", "# Lode\n"),
        ("Mines/Lode.md", "# Lode\n"),
    ];
    let dir = mine("cli-ambiguous", &files);
    let root = dir.to_str().unwrap();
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
}

#[test]
fn tasks_with_a_field_lode_cant_trust_are_found_counted_and_shown_with_why() {
    let note = "- [ ] Water the fern every:fortnightly\n- [ ] Pack due:2026-12-12\n";
    let dir = mine("cli-problems", &[("n.md", note)]);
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
}

#[test]
fn history_says_why_when_git_cant_run_in_a_repository() {
    let dir = mine("cli-history-no-git", &[(".git/HEAD", "")]);
    let out = command(&["history", dir.to_str().unwrap()])
        .env("PATH", dir.join("no-programs-here"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let history = json(&out);
    assert_eq!(history["git"], false);
    let why = history["problems"][0].as_str().expect("a problem");
    assert!(why.contains("can't run git"), "{why}");
}

#[cfg(unix)]
#[test]
fn opened_with_a_log_it_cant_read_exits_1_since_nothing_was_logged() {
    use std::os::unix::fs::PermissionsExt;
    let dir = mine("cli-opened-unread", &[("a.md", "# A\n")]);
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
}

/// What the app does to a whole note, which the harness asks through `lode`.
#[test]
fn a_note_is_read_saved_made_renamed_and_deleted_and_each_refusal_says_its_kind() {
    let before = "---\ntags: [trip]\r\n---\r\n";
    let dir = mine("cli-note-text", &[("n.md", before)]);
    let root = dir.to_str().unwrap();
    let on_disk = |path: &str| std::fs::read_to_string(dir.join(path)).unwrap();
    let read = json(&lode(&["read-note", root, "n.md"]));
    let text = serde_json::json!({ "path": "n.md", "title": "n", "text": before, "eol": "\n" });
    assert_eq!(read, text);
    let reread = |was: &str| json(&lode(&["read-note", root, "n.md", "--was", was]));
    assert_eq!(reread(before), text, "the text it holds still");

    let after = "--- not front matter\n";
    let save = ["save-note", root, "n.md", "--text", after, "--was", before];
    let saved = lode(&save);
    assert_eq!(saved.status.code(), Some(0), "{saved:?}");
    assert_eq!(on_disk("n.md"), after);
    let undo = lode(&["undo", root, &json(&saved)["undo"].to_string()]);
    assert_eq!(undo.status.code(), Some(0), "{undo:?}");
    assert_eq!(on_disk("n.md"), before);
    assert_eq!(lode(&save).status.code(), Some(0));

    put(&dir, &[("trip.md", "- [x] Pack due:2026-12-30\n")]);
    let was = "# Trip\n- [ ] Pack\n";
    let reread = json(&lode(&["read-note", root, "trip.md", "--was", was]));
    let follow = serde_json::json!({ "moved": [{ "was": 1, "now": 0 }], "ends": [10] });
    assert_eq!(reread["follow"], follow);

    let made = lode(&["create-note", root, "Trips/New", "--text", "# New\n"]);
    assert_eq!(json(&made)["path"], "Trips/New.md", "{made:?}");
    assert_eq!(on_disk("Trips/New.md"), "# New\n");

    let moved = json(&lode(&["rename-note", root, "Trips/New.md", "Old"]));
    assert_eq!(moved["path"], "Old.md", "{moved}");
    assert!(!dir.join("Trips/New.md").exists());
    let gone = json(&lode(&["delete-note", root, "Old.md"]));
    assert!(!dir.join("Old.md").exists(), "{gone}");
    for undo in [&gone["undo"], &moved["undo"]] {
        let undone = lode(&["undo", root, &undo.to_string()]);
        assert_eq!(undone.status.code(), Some(0), "{undone:?}");
    }
    assert_eq!(on_disk("Trips/New.md"), "# New\n");

    for (args, kind) in [
        (&save[..], "changed"),
        (&["rename-note", root, "Trips/New.md", "n"], "exists"),
        (&["delete-note", root, "gone.md"], "not-found"),
        (&["create-note", root, "n"], "exists"),
        (&["create-note", root, "n.MD"], "refused"),
        (&["create-note", root, "../n.md"], "refused"),
        (&["read-note", root, "gone.md"], "not-found"),
    ] {
        let out = lode(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert_eq!(json(&out)["error"], kind, "{args:?}");
    }
    assert_eq!(on_disk("n.md"), after, "a refusal writes nothing");
}

#[test]
fn edit_frontmatter_changes_one_entry_is_undone_and_says_why_not() {
    let before = "---\ntags: [trip]\nkeep: 1\n---\n#camp\n";
    let dir = mine("cli-frontmatter", &[("n.md", before), ("bare.md", "")]);
    let root = dir.to_str().unwrap();
    let on_disk = || std::fs::read_to_string(dir.join("n.md")).unwrap();
    let change = |flags: &[&str]| lode(&[&["edit-frontmatter", root, "n.md"], flags].concat());
    let note = json(&lode(&["note", root, "n.md"]));
    assert_eq!(note["frontmatter_tags"], serde_json::json!(["trip"]));
    assert_eq!(note["number_texts"], serde_json::json!({"keep": "1"}));
    let bare = json(&lode(&["note", root, "bare.md"]));
    assert!(bare.get("number_texts").is_none(), "{bare}");
    let rev = note["note"]["rev"].as_str().unwrap();

    let mut undos = Vec::new();
    for (flags, name, yaml) in [
        (
            &["--rev", rev, "--add", "mood", "--calm"][..],
            "mood",
            "tags: [trip]\nkeep: 1\nmood: --calm\n",
        ),
        (
            &["--set", "mood", "wild"],
            "mood",
            "tags: [trip]\nkeep: 1\nmood: wild\n",
        ),
        (
            &["--add-tag", "#sea"],
            "sea",
            "tags: [trip, sea]\nkeep: 1\nmood: wild\n",
        ),
        (
            &["--remove-tag", "trip"],
            "trip",
            "tags: [sea]\nkeep: 1\nmood: wild\n",
        ),
        (&["--remove", "mood"], "mood", "tags: [sea]\nkeep: 1\n"),
    ] {
        let out = change(flags);
        assert_eq!(out.status.code(), Some(0), "{flags:?}: {out:?}");
        assert_eq!(json(&out)["name"], name, "{flags:?}");
        assert_eq!(on_disk(), format!("---\n{yaml}---\n#camp\n"), "{flags:?}");
        undos.push(json(&out)["undo"].to_string());
    }
    for (flags, kind) in [
        (&["--rev", rev, "--add-tag", "a"][..], "changed"),
        (&["--remove-tag", "camp"], "refused"),
        (&["--add", "keep", "2"], "refused"),
    ] {
        let out = change(flags);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
        assert_eq!(json(&out)["error"], kind, "{flags:?}");
    }
    let two = change(&["--add-tag", "a", "--remove", "mood"]);
    assert_eq!(two.status.code(), Some(1), "one change at a time: {two:?}");
    for undo in undos.iter().rev() {
        let undone = lode(&["undo", root, undo]);
        assert_eq!(undone.status.code(), Some(0), "{undone:?}");
    }
    assert_eq!(on_disk(), before);
}

/// `lode` with `stdin` on its stdin.
fn fed(args: &[&str], stdin: &[u8]) -> Output {
    let mut lode = command(args);
    let lode = lode
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut lode = lode.spawn().unwrap();
    lode.stdin.take().unwrap().write_all(stdin).unwrap();
    lode.wait_with_output().unwrap()
}

#[test]
fn marks_reads_a_text_on_stdin_and_no_mine() {
    let marks = fed(&["marks"], "🌋 #a\n".as_bytes());
    let tag = serde_json::json!([{ "from": 3, "to": 5, "kind": "tag" }]);
    assert_eq!(json(&marks), tag);
    let not_text = fed(&["marks"], b"\xff");
    assert_eq!(not_text.status.code(), Some(1), "{not_text:?}");
    assert!(!not_text.stderr.is_empty(), "it says why");
}

#[test]
fn an_image_on_stdin_is_put_beside_its_note() {
    let dir = mine("cli-image", &[("Trips/n.md", "")]);
    let png = b"\x89PNG\r\n\x1a\n\0\xff";
    let add = |mime: &str| {
        let note = [dir.to_str().unwrap(), "Trips/n.md"];
        fed(
            &[
                "add-image",
                note[0],
                note[1],
                "--mime",
                mime,
                "--name",
                "Map.png",
            ],
            png,
        )
    };
    let made = add("image/png");
    assert_eq!(made.status.code(), Some(0), "{made:?}");
    let saved = serde_json::json!({ "path": "Trips/Map.png", "embed": "![[Map.png]]" });
    assert_eq!(json(&made), saved);
    assert_eq!(std::fs::read(dir.join("Trips/Map.png")).unwrap(), png);

    let refused = add("text/plain");
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert_eq!(json(&refused)["error"], "refused");
}
