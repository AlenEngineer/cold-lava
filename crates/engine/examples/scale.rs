//! Times what the desktop app asks of the engine, in one process as the app runs it: open, each
//! command the views call (with its answer as JSON, as Tauri sends it), an edit read back, and a
//! file saved by another program until the workspace has read it.
//!
//! cargo run --release -p lode-engine --example scale -- VAULT [RUNS]
//!
//! VAULT is written to (one task is ticked and put back, one note is saved twice), so point it at
//! the copy `tools/scale/generate.py` makes. Prints one JSON object.

use lode_engine::model::{Change, EditRequest, ItemKind, Query, RelPath, search_key};
use lode_engine::watch::{News, Watcher};
use lode_engine::{Workspace, edit, history, query, render};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

const TODAY: &str = "2026-12-09";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = Path::new(args.first().expect("VAULT"))
        .canonicalize()
        .unwrap();
    let runs: usize = args.get(1).map_or(7, |n| n.parse().unwrap());
    // SAFETY: set before any thread starts.
    unsafe { std::env::set_var("LODE_TODAY", TODAY) };
    let mut out = serde_json::Map::new();
    let mut put = |name: &str, value: Value| {
        eprintln!("{name}: {value}");
        out.insert(name.into(), value);
    };

    put("open_parts", open_parts(&root));
    let mut ws = Workspace::open(&root).unwrap();
    put("rss_after_open_mb", json!(rss_mb()));
    put("open", timed(runs, || Workspace::open(&root).unwrap()).0);
    let log = history_bytes(&root);
    let started = Instant::now();
    history::start(&mut ws);
    put("history_start_ms", json!(ms(started.elapsed())));
    put(
        "history_start_wrote_bytes",
        json!(history_bytes(&root) - log),
    );
    put("rss_after_history_mb", json!(rss_mb()));

    let q = |v: Value| -> Query { serde_json::from_value(v).unwrap() };
    let open = json!({"kind": "task", "done": false});
    let day = json!({"day": {"after": TODAY, "before": TODAY}});
    let queries = [
        ("query_open", open.clone()),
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
        let query = q(v);
        put(name, answered(runs, || query::run(&ws, &query)));
    }
    put("summary", answered(runs, || ws.summary()));
    put("notes", answered(runs, || note_rows(&ws, "")));
    put("notes_search", answered(runs, || note_rows(&ws, "basalt")));
    put("search_common", answered(runs, || ws.search("basalt")));
    put(
        "search_rare",
        answered(runs, || ws.search("zzqx no such words")),
    );
    let hub = RelPath::new("Maps/Index.md").unwrap();
    let plain = ws
        .notes()
        .find(|n| n.path.as_str().starts_with("Projects/"))
        .unwrap()
        .path
        .clone();
    put("note_hub", answered(runs, || note_page(&ws, &hub)));
    put("note_plain", answered(runs, || note_page(&ws, &plain)));
    let big = RelPath::new("Resources/Dumps/Export 0.md").unwrap();
    put(
        "render_big",
        answered(runs, || render::note(&ws, &big).unwrap()),
    );
    put("render_plain", answered(runs, || render::note(&ws, &plain)));
    put("history", answered(runs, || history::activity(&ws)));
    if let Ok(file) = std::env::var("SCALE_LINKS") {
        let links: serde_json::Map<String, Value> = (ws.notes())
            .map(|n| {
                let to = n.links.iter().filter_map(|l| l.resolved.as_ref());
                (n.path.to_string(), json!(to.collect::<Vec<_>>()))
            })
            .collect();
        std::fs::write(file, Value::Object(links).to_string()).unwrap();
    }
    let paths: Vec<RelPath> = ws.notes().map(|n| n.path.clone()).collect();
    let started = Instant::now();
    let bytes: usize = paths
        .iter()
        .map(|p| serde_json::to_vec(&note_page(&ws, p)).unwrap().len())
        .sum();
    put(
        "map_every_note",
        json!({"ms": ms(started.elapsed()), "calls": paths.len(), "bytes": bytes}),
    );

    let target = query::run(
        &ws,
        &q(json!({"kind": "task", "done": false, "path": "Projects", "limit": 1})),
    )
    .remove(0);
    let mut edits = Vec::new();
    let mut undos = Vec::new();
    for _ in 0..runs {
        let item = (ws.note(&target.path).unwrap().items.iter())
            .find(|i| i.id == target.id)
            .unwrap()
            .clone();
        let req = EditRequest {
            path: item.path.clone(),
            item: item.id.clone(),
            rev: item.rev.clone(),
            changes: vec![Change::Toggle],
        };
        let t = Instant::now();
        let done = edit::apply(&mut ws, &req).unwrap();
        edits.push(ms(t.elapsed()));
        let t = Instant::now();
        edit::undo(&mut ws, &done.undo).unwrap();
        undos.push(ms(t.elapsed()));
    }
    put("edit_toggle", spread(edits));
    put("edit_undo", spread(undos));

    let started = Instant::now();
    let (watcher, news) = Watcher::new(&root).unwrap();
    put("watch_start_ms", json!(ms(started.elapsed())));
    let saved = root.join(target.path.as_str());
    let text = std::fs::read_to_string(&saved).unwrap();
    let (mut heard_ms, mut applied_ms) = (Vec::new(), Vec::new());
    for n in 0..runs {
        std::thread::sleep(Duration::from_millis(300));
        while news.try_recv().is_ok() {}
        let t = Instant::now();
        // Another program's save, so not through lode's write.
        std::fs::write(&saved, format!("{text}\nSaved {n}.\n")).unwrap();
        let first = news.recv_timeout(Duration::from_secs(5)).unwrap();
        heard_ms.push(ms(t.elapsed()));
        let burst: Vec<News> = std::iter::once(first).chain(news.try_iter()).collect();
        let events = ws.heard(burst);
        assert!(!events.is_empty(), "the save was read");
        applied_ms.push(ms(t.elapsed()));
    }
    std::fs::write(&saved, &text).unwrap();
    drop(watcher);
    put("watch_heard", spread(heard_ms));
    put("watch_applied", spread(applied_ms));
    put("rss_peak_mb", json!(hwm_mb()));
    println!("{}", Value::Object(out));
}

/// `Workspace::open` taken apart, each part timed alone: listing the files, reading them,
/// parsing the notes, making the resolver, and leading every link.
fn open_parts(root: &Path) -> Value {
    let settings = lode_engine::settings::load(root);
    let t = Instant::now();
    let files: Vec<RelPath> = walkdir::WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| RelPath::from_fs(root, e.path()))
        .collect();
    let walk = ms(t.elapsed());
    let t = Instant::now();
    let texts: Vec<(RelPath, String)> = (files.iter())
        .filter(|p| p.extension() == Some("md"))
        .map(|p| (p.clone(), std::fs::read_to_string(p.to_fs(root)).unwrap()))
        .collect();
    let read = ms(t.elapsed());
    let t = Instant::now();
    let notes: Vec<lode_engine::Note> = (texts.iter())
        .map(|(p, text)| lode_engine::parse::note(p, text, &settings))
        .collect();
    let parse = ms(t.elapsed());
    let t = Instant::now();
    let resolver = lode_engine::resolve::Resolver::new(&files);
    let index = ms(t.elapsed());
    let t = Instant::now();
    let mut links = 0;
    for note in &notes {
        for link in &note.links {
            links += 1;
            std::hint::black_box(resolver.resolve(&note.path, &link.target));
        }
    }
    let resolve = ms(t.elapsed());
    let mut parse_by_size: Vec<(f64, usize)> = (texts.iter())
        .map(|(p, text)| {
            let t = Instant::now();
            std::hint::black_box(lode_engine::parse::note(p, text, &settings));
            (ms(t.elapsed()), text.len())
        })
        .collect();
    parse_by_size.sort_by(|a, b| b.0.total_cmp(&a.0));
    json!({"walk": walk, "read": read, "parse": parse, "resolver": index, "resolve": resolve,
           "files": files.len(), "notes": notes.len(), "links": links,
           "slowest_parses_ms_bytes": &parse_by_size[..5]})
}

/// The notes list, as the app's `notes` command makes it.
#[derive(Serialize)]
struct NoteRow<'a> {
    path: &'a RelPath,
    title: &'a str,
    folder: Option<&'a str>,
    tags: &'a [String],
    open: usize,
}

fn note_rows<'a>(ws: &'a Workspace, search: &str) -> Vec<NoteRow<'a>> {
    let words = search_key(search);
    let words: Vec<&str> = words.split_whitespace().collect();
    ws.notes()
        .filter(|note| {
            let (aliases, tags) = (note.aliases.join("\n"), note.tags.join("\n"));
            let key = search_key(&format!("{}\n{aliases}\n{tags}", note.path));
            words.iter().all(|word| key.contains(word))
        })
        .map(|note| NoteRow {
            path: &note.path,
            title: &note.title,
            folder: note.path.parent(),
            tags: &note.tags,
            open: (note.items.iter())
                .filter(|i| i.kind == ItemKind::Task && i.done == Some(false))
                .count(),
        })
        .collect()
}

fn note_page(ws: &Workspace, path: &RelPath) -> Value {
    json!({"note": ws.note(path), "backlinks": ws.backlinks(path)})
}

/// Runs `f` `runs` times: its time, and its answer's JSON size and time to make.
fn answered<T: Serialize>(runs: usize, mut f: impl FnMut() -> T) -> Value {
    let (mut engine, mut json) = (Vec::new(), Vec::new());
    let mut size = 0;
    let mut count = None;
    for _ in 0..runs {
        let t = Instant::now();
        let answer = f();
        engine.push(ms(t.elapsed()));
        let t = Instant::now();
        let bytes = serde_json::to_vec(&answer).unwrap();
        json.push(ms(t.elapsed()));
        size = bytes.len();
        if let Ok(Value::Array(list)) = serde_json::from_slice::<Value>(&bytes) {
            count = Some(list.len());
        }
    }
    json!({"engine": spread(engine), "json": spread(json), "bytes": size, "count": count})
}

fn timed<T>(runs: usize, mut f: impl FnMut() -> T) -> (Value, T) {
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..runs {
        let t = Instant::now();
        last = Some(f());
        times.push(ms(t.elapsed()));
    }
    (spread(times), last.unwrap())
}

fn spread(mut times: Vec<f64>) -> Value {
    times.sort_by(f64::total_cmp);
    let round = |x: f64| (x * 100.0).round() / 100.0;
    json!({"median": round(times[times.len() / 2]), "min": round(times[0]), "max": round(times[times.len() - 1]), "n": times.len()})
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn status(field: &str) -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find(|l| l.starts_with(field));
    let kb: f64 = line
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(0.0);
    (kb / 1024.0).round()
}

fn rss_mb() -> f64 {
    status("VmRSS:")
}

fn hwm_mb() -> f64 {
    status("VmHWM:")
}

fn history_bytes(root: &Path) -> u64 {
    let folder = root.join(".lode/history");
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    files
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}
