//! Times what the desktop app asks of the engine, in one process as the app runs it: open, each
//! command the views call (with its answer as JSON, as Tauri sends it), an edit read back, and a
//! file saved by another program until the workspace has read it.
//!
//! cargo run --release -p lode-engine --example scale -- VAULT [RUNS]
//!
//! VAULT is written to (one task is ticked and put back, one note is saved twice), so point it at
//! the copy `tools/scale/generate.py` makes. Prints one JSON object.

use lode_engine::model::{Change, EditRequest, Query, RelPath};
use lode_engine::watch::{News, Watcher};
use lode_engine::{Workspace, edit, history, query, render};
use serde::Serialize;
use serde_json::{Value, json};
use std::error::Error;
use std::path::Path;
use std::time::{Duration, Instant};

const TODAY: &str = "2026-12-09";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: scale VAULT [RUNS]";
    let root = Path::new(args.first().ok_or(usage)?).canonicalize()?;
    let runs: usize = args.get(1).map_or(Ok(7), |n| n.parse())?;
    if runs == 0 {
        return Err(usage.into());
    }
    let mut out = serde_json::Map::new();
    let mut put = |name: &str, value: Value| {
        eprintln!("{name}: {value}");
        out.insert(name.into(), value);
    };

    let mut ws = Workspace::open(&root)?;
    put("rss_after_open_mb", json!(status("VmRSS:")));
    let mut opens = Vec::new();
    for _ in 0..runs {
        let t = Instant::now();
        Workspace::open(&root)?;
        opens.push(ms(t.elapsed()));
    }
    put("open", spread(opens));
    let log = history_bytes(&root)?;
    let started = Instant::now();
    history::start(&mut ws);
    put("history_start_ms", json!(ms(started.elapsed())));
    put(
        "history_start_wrote_bytes",
        json!(history_bytes(&root)? - log),
    );
    put("rss_after_history_mb", json!(status("VmRSS:")));

    let day = json!({"day": {"after": TODAY, "before": TODAY}});
    let queries = [
        ("query_open", json!({"kind": "task", "done": false})),
        (
            "query_started",
            json!({"kind": "task", "done": false, "started": TODAY}),
        ),
        ("query_headings", json!({"kind": "heading"})),
        (
            "query_day_open",
            json!({"kind": "task", "done": false, "dates": day}),
        ),
        (
            "query_day_done",
            json!({"kind": "task", "state": "done", "dates": day}),
        ),
        (
            "query_overdue",
            json!({"kind": "task", "done": false, "started": TODAY,
                   "dates": {"day": {"before": "2026-12-08"}}}),
        ),
        (
            "query_tag",
            json!({"kind": "task", "done": false, "tag": "work"}),
        ),
    ];
    for (name, v) in queries {
        let query: Query = serde_json::from_value(v)?;
        // Each query's days are days, so it is never refused: a refusal is a mistake in this file.
        query::run(&ws, &query).map_err(|refused| format!("{name}: {refused:?}"))?;
        put(
            name,
            answered(runs, || query::run(&ws, &query).unwrap_or_default())?,
        );
    }
    let today = lode_engine::Day::parse(TODAY)?;
    put("summary", answered(runs, || ws.summary(today))?);
    put("search_common", answered(runs, || ws.search("basalt"))?);
    put(
        "search_rare",
        answered(runs, || ws.search("zzqx no such words"))?,
    );
    let hub = RelPath::new("Maps/Index.md")?;
    let plain = (ws.notes())
        .find(|n| n.path.as_str().starts_with("Projects/"))
        .ok_or("no note under Projects/")?
        .path
        .clone();
    let page = |path: &RelPath| (ws.note(path), ws.backlinks(path));
    put("note_hub", answered(runs, || page(&hub))?);
    put("note_plain", answered(runs, || page(&plain))?);
    let big = RelPath::new("Resources/Dumps/Export 0.md")?;
    put("render_big", answered(runs, || render::note(&ws, &big))?);
    put(
        "render_plain",
        answered(runs, || render::note(&ws, &plain))?,
    );
    put("history", answered(runs, || history::activity(&ws))?);
    put("links", answered(runs, || ws.links())?);

    let first = json!({"kind": "task", "done": false, "path": "Projects", "limit": 1});
    let open = query::run(&ws, &serde_json::from_value(first)?);
    let target = (open.map_err(|refused| format!("{refused:?}"))?.into_iter())
        .next()
        .ok_or("no open task under Projects/")?;
    let mut edits = Vec::new();
    let mut undos = Vec::new();
    for _ in 0..runs {
        let note = ws.note(&target.path).ok_or("the task's note is gone")?;
        let item = (note.items.iter())
            .find(|i| i.id == target.id)
            .ok_or("the task is gone")?;
        let req = EditRequest {
            path: item.path.clone(),
            item: item.id.clone(),
            rev: item.rev.clone(),
            changes: vec![Change::Toggle],
        };
        let t = Instant::now();
        let done = edit::apply(&mut ws, &req, today)?;
        edits.push(ms(t.elapsed()));
        let t = Instant::now();
        edit::undo(&mut ws, &done.undo)?;
        undos.push(ms(t.elapsed()));
    }
    put("edit_toggle", spread(edits));
    put("edit_undo", spread(undos));

    let started = Instant::now();
    let (watcher, news) = Watcher::new(&root)?;
    put("watch_start_ms", json!(ms(started.elapsed())));
    let saved = root.join(target.path.as_str());
    let text = std::fs::read_to_string(&saved)?;
    let (mut heard_ms, mut applied_ms) = (Vec::new(), Vec::new());
    for n in 0..runs {
        std::thread::sleep(Duration::from_millis(300));
        while news.try_recv().is_ok() {}
        let t = Instant::now();
        // Another program's save, so not through lode's write.
        std::fs::write(&saved, format!("{text}\nSaved {n}.\n"))?;
        let first = news.recv_timeout(Duration::from_secs(5))?;
        heard_ms.push(ms(t.elapsed()));
        let burst: Vec<News> = std::iter::once(first).chain(news.try_iter()).collect();
        if ws.heard(burst)?.is_empty() {
            return Err(format!("the save of {} was heard but not read", target.path).into());
        }
        applied_ms.push(ms(t.elapsed()));
    }
    std::fs::write(&saved, &text)?;
    drop(watcher);
    put("watch_heard", spread(heard_ms));
    put("watch_applied", spread(applied_ms));
    put("rss_peak_mb", json!(status("VmHWM:")));
    println!("{}", Value::Object(out));
    Ok(())
}

/// Runs `f` `runs` times: its time, and its answer's JSON size and time to make.
fn answered<T: Serialize>(runs: usize, mut f: impl FnMut() -> T) -> serde_json::Result<Value> {
    let (mut engine, mut json) = (Vec::new(), Vec::new());
    let mut size = 0;
    let mut count = None;
    for _ in 0..runs {
        let t = Instant::now();
        let answer = f();
        engine.push(ms(t.elapsed()));
        let t = Instant::now();
        let bytes = serde_json::to_vec(&answer)?;
        json.push(ms(t.elapsed()));
        size = bytes.len();
        if let Value::Array(list) = serde_json::from_slice::<Value>(&bytes)? {
            count = Some(list.len());
        }
    }
    Ok(json!({"engine": spread(engine), "json": spread(json), "bytes": size, "count": count}))
}

/// The median, least and most of `times`; null when there are none.
fn spread(mut times: Vec<f64>) -> Value {
    times.sort_by(f64::total_cmp);
    let round = |x: f64| (x * 100.0).round() / 100.0;
    let (Some(min), Some(max)) = (times.first(), times.last()) else {
        return Value::Null;
    };
    let median = times[times.len() / 2];
    json!({"median": round(median), "min": round(*min), "max": round(*max), "n": times.len()})
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// A memory line of `/proc/self/status`, such as `VmRSS:`, in MB; null where there is no such
/// line, as off Linux.
fn status(field: &str) -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with(field))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some((kb / 1024.0).round())
}

fn history_bytes(root: &Path) -> std::io::Result<u64> {
    let mut bytes = 0;
    for entry in std::fs::read_dir(root.join(".lode/history"))? {
        bytes += entry?.metadata()?.len();
    }
    Ok(bytes)
}
