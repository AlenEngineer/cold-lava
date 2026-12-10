"""Test-only: serves crates/app/ui and answers the app's commands with the real `lode` CLI.

POST /invoke/<command> with the command's arguments as JSON answers {"ok": value} or
{"err": error}, as Tauri's invoke resolves or rejects. GET /harness/calls lists the calls made.
"""

import base64
import json
import os
import re
import subprocess
import sys
import unicodedata
from collections import Counter
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
UI = REPO / "crates/app/ui"
LODE = Path(os.environ.get("LODE", REPO / "target/debug/lode"))
TODAY = "2026-12-09"
CSP = json.loads((REPO / "crates/app/tauri.conf.json").read_text())["app"]["security"]["csp"]
IMAGES = {"avif": "image/avif", "bmp": "image/bmp", "gif": "image/gif", "jpeg": "image/jpeg", "jpg": "image/jpeg",
          "png": "image/png", "svg": "image/svg+xml", "webp": "image/webp"}

state = {"root": None, "calls": []}


class Refused(Exception):
    def __init__(self, error):
        self.error = error


def lode(*args):
    env = {**os.environ, "LODE_TODAY": TODAY}
    p = subprocess.run([str(LODE), *args], capture_output=True, text=True, env=env)
    if p.returncode == 0:
        return json.loads(p.stdout)
    if p.returncode == 2:
        raise Refused(json.loads(p.stdout))
    raise Refused(p.stderr.strip().removeprefix("lode: "))


DATE = re.compile(r"\d{4}-\d{2}-\d{2}")
SLOT = re.compile(r"(\d{1,2}:\d{2})(?:\s*-\s*(\d{1,2}:\d{2}))?")


def contract_standin(items, q=None):
    """Delete once the engine merges E1 and E2. Does what model.rs promises and this engine reads
    but doesn't do yet: fills Item::times from `[time:: ...]` and Item::blocked from 🆔/⛔ in the
    task's words, and applies Query::dates (with `day`, Item::day), started, state and blocked."""
    if any("⛔" in item["text"] for item in items):
        tasks = lode("query", root(), json.dumps({"kind": "task"}))
        open_ids = {i for t in tasks if not t.get("done") for i in re.findall(r"🆔\s*([\w-]+)", t["text"])}
        for item in items:
            waits = [i for ids in re.findall(r"⛔\s*([\w,-]+)", item["text"]) for i in ids.split(",")]
            if any(i in open_ids for i in waits):
                item["blocked"] = True
    for item in items:
        time = item.get("fields", {}).get("time")
        if time:
            item["times"] = [{"start": s, **({"end": e} if e else {})} for s, e in SLOT.findall(time)]
    if not q:
        return items

    def day_of(item, name):
        value = item.get("day") if name == "day" else item.get("fields", {}).get(name)
        return value[:10] if value and DATE.match(value) else None

    def holds(item):
        for name, r in q.get("dates", {}).items():
            day = day_of(item, name)
            if day is None:
                if not r.get("missing"):
                    return False
            elif (r.get("after") and day < r["after"]) or (r.get("before") and day > r["before"]):
                return False
        start = day_of(item, "start")
        return (
            (not q.get("started") or start is None or start <= q["started"])
            and (q.get("state") is None or item.get("state") == q["state"])
            and (q.get("blocked") is None or bool(item.get("blocked")) == q["blocked"])
        )

    return [item for item in items if holds(item)]


def edited(result):
    """An edit's result, its items as contract_standin fills them."""
    contract_standin([result["item"], *([result["created"]] if result.get("created") else [])])
    return result


def fold(s):
    s = unicodedata.normalize("NFD", s.replace("ʻ", ""))
    return "".join(c for c in s if not unicodedata.combining(c)).lower()


def root():
    if not state["root"]:
        raise Refused("No workspace is open.")
    return state["root"]


def open_workspace(path):
    typed = path.strip()
    p = Path(os.path.expanduser(typed))
    if not p.exists():
        raise Refused(f"There's no folder at {typed}.")
    if not p.is_dir():
        raise Refused(f"{typed} is a file. Pick the folder your notes are in.")
    p = p.resolve()
    state["root"] = str(p)
    s = lode("summary", str(p))
    settings = {"statuses": s["statuses"], "global_filter": None, "done_date": s["done_date"]}
    return {"root": str(p), "name": p.name, "settings": settings, "unwatched": None}


def notes(search=None):
    words = fold(search or "").split()
    open_by_path = Counter(i["path"] for i in lode("query", root(), json.dumps({"kind": "task", "done": False})))
    rows = []
    for n in lode("notes", root()):
        key = fold("\n".join([n["path"], *n.get("aliases", []), *n.get("tags", [])]))
        if all(w in key for w in words):
            folder = n["path"].rsplit("/", 1)[0] if "/" in n["path"] else None
            rows.append({"path": n["path"], "title": n["title"], "folder": folder, "tags": n.get("tags", []), "open": open_by_path[n["path"]]})
    return rows


def note(path):
    try:
        page = lode("note", root(), path)
    except Refused:
        return None
    return {"note": page["note"], "backlinks": [[b["from"], b["link"]] for b in page["backlinks"]]}


def render(path):
    try:
        return lode("render", root(), path)
    except Refused:
        return None


def image(path):
    """As main.rs's image: an image the workspace holds, a plain file of at most 16 MB."""
    mime = IMAGES.get(path.rsplit(".", 1)[-1].lower())
    if not mime:
        raise Refused(f"{path} isn't an image.")
    file = Path(root(), path)
    if any(part.startswith(".") for part in path.split("/")) or file.is_symlink() or not file.is_file():
        raise Refused(f"There's no {path} in the workspace.")
    data = file.read_bytes()
    if len(data) > 16 << 20:
        raise Refused(f"Can't show {path}: it's over 16 MB.")
    return f"data:{mime};base64,{base64.b64encode(data).decode()}"


def undo(undo):
    """As main.rs's undo: nothing on success, where the CLI also lists the files it put back."""
    lode("undo", root(), json.dumps(undo))


def open_url(url):
    scheme = url.split(":", 1)[0].lower() if ":" in url else ""
    if scheme not in ("http", "https", "mailto"):
        raise Refused(f"lode opens web and mail links only, not {url}")


COMMANDS = {
    "startup": lambda: None,
    "open_workspace": open_workspace,
    "summary": lambda: lode("summary", root()),
    "notes": notes,
    "search": lambda text: lode("search", root(), text),
    "note": note,
    "render": render,
    "image": image,
    "query": lambda q: contract_standin(lode("query", root(), json.dumps(q)), q),
    "edit": lambda req: edited(lode("edit", root(), json.dumps(req))),
    "create": lambda req: edited(lode("create", root(), json.dumps(req))),
    "undo": undo,
    "open_in_obsidian": lambda path: None,
    "open_in_editor": lambda path: None,
    "open_url": open_url,
}


class Handler(SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=str(UI), **kwargs)

    def log_message(self, *args):
        pass

    def end_headers(self):
        self.send_header("Content-Security-Policy", CSP)
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def answer(self, body):
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/harness/calls":
            return self.answer(state["calls"])
        if self.path == "/harness/pid":
            return self.answer(os.getpid())
        return super().do_GET()

    def do_POST(self):
        size = int(self.headers.get("Content-Length", 0))
        args = json.loads(self.rfile.read(size) or b"{}")
        if self.path == "/harness/reset":
            state.update(root=None, calls=[])
            return self.answer({"ok": None})
        command = self.path.removeprefix("/invoke/")
        state["calls"].append([command, args])
        try:
            return self.answer({"ok": COMMANDS[command](**args)})
        except Refused as e:
            return self.answer({"err": e.error})


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8775
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"server {os.getpid()} answers on port {port}", flush=True)
    server.serve_forever()
