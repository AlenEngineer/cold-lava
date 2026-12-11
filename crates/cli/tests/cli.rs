use serde_json::Value;
use std::process::{Command, Output};

const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example-workspace");

fn lode(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lode"))
        .args(args)
        .output()
        .unwrap()
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

#[test]
fn a_mistake_exits_1_with_its_reason_on_stderr_only() {
    let mistakes: [&[&str]; 11] = [
        &["frobnicate"],
        &["query", "no-such-workspace"],
        &["query", EXAMPLE, "--due-before", "12/10/2026"],
        &["query", EXAMPLE, "--done-after", "Dec 9"],
        &["query", EXAMPLE, "--date", "due"],
        &["query", EXAMPLE, "--state", "later"],
        &["query", EXAMPLE, r#"{"due":"2026-12-10"}"#],
        &["query", EXAMPLE, "--limit"],
        &["edit", EXAMPLE, "tick it please"],
        &["history", EXAMPLE, "--opened", "No such note.md"],
        &["history", EXAMPLE, "--backfill", "--opened", "Inbox.md"],
    ];
    for args in mistakes {
        let out = lode(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert!(!out.stderr.is_empty(), "{args:?}");
    }
    let help = lode(&["help"]);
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

    let unknown = lode(&["toggle", EXAMPLE, "0000000000000000"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert_eq!(json(&unknown)["error"], "not-found");
}

#[test]
fn the_summary_and_a_search_come_back_as_json() {
    let summary = json(&lode(&["summary", EXAMPLE]));
    assert!(
        summary["notes"].as_u64().is_some_and(|n| n > 20),
        "{summary}"
    );
    let statuses = summary["statuses"].as_array().expect("the statuses");
    let kinds: Vec<&str> = statuses.iter().filter_map(|s| s["kind"].as_str()).collect();
    assert_eq!(kinds, ["todo", "done", "done", "in-progress", "cancelled"]);
    let inbox = summary["inbox"].as_str().unwrap_or_default();
    assert!(inbox.starts_with("Journal/"), "today's daily note: {inbox}");

    let hits = json(&lode(&["search", EXAMPLE, "OLYMPUS"]));
    assert_eq!(hits[0]["path"], "Inbox/Loose thought.md", "{hits}");
}
