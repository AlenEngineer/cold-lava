use serde_json::Value;
use std::process::{Command, Output};

const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example-workspace");

fn tally(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tally"))
        .args(args)
        .output()
        .unwrap()
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

#[test]
fn a_mistake_exits_1_with_its_reason_on_stderr_only() {
    let mistakes: [&[&str]; 6] = [
        &["frobnicate"],
        &["query", "no-such-workspace"],
        &["query", EXAMPLE, "--due-before", "12/10/2026"],
        &["query", EXAMPLE, r#"{"due":"2026-12-10"}"#],
        &["query", EXAMPLE, "--limit"],
        &["edit", EXAMPLE, "tick it please"],
    ];
    for args in mistakes {
        let out = tally(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert!(!out.stderr.is_empty(), "{args:?}");
    }
    let help = tally(&["help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("tally query"));
}

#[test]
#[ignore = "needs parse and workspace"]
fn queries_and_refusals_come_back_as_json() {
    let tasks = tally(&["query", EXAMPLE, "--tasks"]);
    assert_eq!(tasks.status.code(), Some(0));
    let tasks = json(&tasks);
    let tasks = tasks.as_array().expect("an array of items");
    assert!(!tasks.is_empty());
    assert!(tasks.iter().all(|t| t["kind"] == "task"));

    let open = json(&tally(&["query", EXAMPLE, r#"{"kind":"task"}"#, "--open"]));
    let open = open.as_array().expect("an array of items");
    assert!(!open.is_empty() && open.len() < tasks.len());
    assert!(open.iter().all(|t| t["done"] == false));

    let unknown = tally(&["toggle", EXAMPLE, "0000000000000000"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert_eq!(json(&unknown)["error"], "not-found");
}
