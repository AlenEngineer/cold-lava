"""Times the `lode` CLI on the vault generate.py writes: each command several times, its wall time
and peak memory, with the machine's load. Prints one JSON object.

    python3 tools/scale/bench.py LODE [OUT] [RUNS]

LODE is a release build of the CLI; OUT is generate.py's folder (~/.cache/lode-scale). A cold
run first drops the vault's files from the page cache (posix_fadvise, no root needed); the
folder entries stay cached. The vault is written to: one task is ticked and put back.
"""

import json
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

LODE = sys.argv[1]
OUT = Path(sys.argv[2] if len(sys.argv) > 2 else Path.home() / ".cache/lode-scale").expanduser()
RUNS = int(sys.argv[3]) if len(sys.argv) > 3 else 5
VAULT = str(OUT / "vault")
GIT = str(OUT / "vault-git")
TODAY = "2026-12-09"
ENV = {**os.environ, "LODE_TODAY": TODAY}


def evict(root):
    for folder, _, files in os.walk(root):
        for name in files:
            try:
                fd = os.open(os.path.join(folder, name), os.O_RDONLY)
            except OSError:
                continue
            try:
                os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
            finally:
                os.close(fd)


def measure(name, args, runs=RUNS, cold=False, root=VAULT, ok=(0,)):
    walls, rss = [], []
    out = b""
    for _ in range(runs):
        before = os.getloadavg()[0]
        if cold:
            evict(root)
        start = time.perf_counter()
        p = subprocess.Popen([LODE, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=ENV)
        out = p.stdout.read()
        err = p.stderr.read()
        _, status, usage = os.wait4(p.pid, 0)
        walls.append((time.perf_counter() - start) * 1000)
        rss.append(usage.ru_maxrss / 1024)
        code = os.waitstatus_to_exitcode(status)
        assert code in ok, f"{name}: exit {code}: {err.decode()[:300]}"
    walls.sort()
    result = {
        "median_ms": round(statistics.median(walls), 1),
        "min_ms": round(walls[0], 1),
        "max_ms": round(walls[-1], 1),
        "runs": runs,
        "peak_rss_mb": round(max(rss)),
        "out_bytes": len(out),
        "load": round(before, 2),
    }
    print(f"{name}: {result}", file=sys.stderr)
    return result, out


def main():
    results = {}
    q = lambda name, query: results.__setitem__(name, measure(name, ["query", VAULT, json.dumps(query)])[0])  # noqa: E731
    day = {"day": {"after": TODAY, "before": TODAY}}
    for cold in (True, False):
        results[f"summary_{'cold' if cold else 'warm'}"] = measure("summary " + ("cold" if cold else "warm"), ["summary", VAULT], cold=cold)[0]
    q("query_open", {"kind": "task", "done": False})
    q("query_started", {"kind": "task", "done": False, "started": TODAY})
    q("query_headings", {"kind": "heading"})
    q("query_day_open", {"kind": "task", "done": False, "dates": day})
    q("query_day_done", {"kind": "task", "state": "done", "dates": day})
    q("query_overdue", {"kind": "task", "done": False, "started": TODAY, "dates": {"day": {"before": "2026-12-08"}}})
    results["notes"] = measure("notes", ["notes", VAULT])[0]
    results["search_common"] = measure("search common", ["search", VAULT, "basalt"])[0]
    results["search_rare"] = measure("search rare", ["search", VAULT, "zzqx no such words"])[0]
    results["note_hub"] = measure("note hub", ["note", VAULT, "Maps/Index.md"])[0]
    results["render_big"] = measure("render big", ["render", VAULT, "Resources/Dumps/Export 0.md"])[0]
    results["history"] = measure("history", ["history", VAULT])[0]
    git_log = Path(GIT, ".lode/history/git.jsonl")
    if git_log.exists():
        git_log.unlink()
    results["backfill_first"] = measure("backfill first", ["history", GIT, "--backfill"], runs=1)[0]
    results["backfill_again"] = measure("backfill again", ["history", GIT, "--backfill"])[0]
    results["history_git"] = measure("history git", ["history", GIT])[0]
    _, found = measure("find task", ["query", VAULT, json.dumps({"kind": "task", "done": False, "path": "Projects", "limit": 1})], runs=1)
    task = json.loads(found)[0]
    toggles = []
    for _ in range(RUNS):
        req = {"path": task["path"], "item": task["id"], "rev": task["rev"], "changes": [{"op": "toggle"}]}
        result, out = measure("edit", ["edit", VAULT, json.dumps(req)], runs=1)
        toggles.append(result)
        undo = json.loads(out)["undo"]
        measure("undo", ["undo", VAULT, json.dumps(undo)], runs=1)
    walls = sorted(t["median_ms"] for t in toggles)
    results["edit"] = {"median_ms": statistics.median(walls), "min_ms": walls[0], "max_ms": walls[-1], "runs": RUNS,
                       "peak_rss_mb": max(t["peak_rss_mb"] for t in toggles), "load": toggles[-1]["load"]}
    results["watch"] = watch()
    print(json.dumps(results))


def watch():
    """`lode watch`: from another program's save to the JSON line saying so."""
    p = subprocess.Popen([LODE, "watch", VAULT], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=ENV)
    os.set_blocking(p.stdout.fileno(), False)
    note = Path(VAULT, "Inbox scale.md")
    lat = []
    time.sleep(3)
    for n in range(RUNS + 1):
        start = time.perf_counter()
        note.write_text(f"# Inbox\n\n- [ ] Saved {n}\n")
        line = b""
        while not line.endswith(b"\n"):
            chunk = p.stdout.read()
            if chunk:
                line += chunk
            elif time.perf_counter() - start > 10:
                raise SystemExit("watch: no line in 10 s")
            else:
                time.sleep(0.0005)
        if n:
            lat.append((time.perf_counter() - start) * 1000)
        time.sleep(0.3)
    p.terminate()
    note.unlink()
    lat.sort()
    return {"median_ms": round(statistics.median(lat), 1), "min_ms": round(lat[0], 1), "max_ms": round(lat[-1], 1), "runs": RUNS, "load": round(os.getloadavg()[0], 2)}


if __name__ == "__main__":
    main()
