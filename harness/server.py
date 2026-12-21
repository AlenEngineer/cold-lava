"""Test-only: serves crates/app/ui and answers the app's commands with the real `lode` CLI.

POST /invoke/<command> with the command's arguments as JSON answers {"ok": value} or
{"err": error}, as Tauri's invoke resolves or rejects. GET /harness/calls lists the calls made.
"""

import base64
import json
import os
import subprocess
import sys
import unicodedata
from collections import Counter
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
UI = REPO / "crates/app/dist"
LODE = Path(os.environ.get("LODE", REPO / "target/debug/lode"))
TODAY = "2026-12-09"
CSP = json.loads((REPO / "crates/app/tauri.conf.json").read_text())["app"]["security"]["csp"]
IMAGES = {"avif": "image/avif", "bmp": "image/bmp", "gif": "image/gif", "jpeg": "image/jpeg", "jpg": "image/jpeg",
          "png": "image/png", "svg": "image/svg+xml", "webp": "image/webp"}

state = {
    "root": None,
    "calls": [],
    "prefs": {"theme": "system", "start_view": "agenda", "show_unstarted": False, "mines_dir": None, "recent": []},
}


class Refused(Exception):
    def __init__(self, error):
        self.error = error


def lode(*args, today=TODAY):
    env = {**os.environ, "LODE_TODAY": today}
    p = subprocess.run([str(LODE), *args], capture_output=True, text=True, env=env)
    if p.returncode == 0:
        return json.loads(p.stdout)
    if p.returncode == 2:
        raise Refused(json.loads(p.stdout))
    raise Refused(p.stderr.strip().removeprefix("lode: "))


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
    lode("summary", str(p))
    state["root"] = str(p)
    return {"root": str(p), "name": p.name, "unwatched": None}


def history():
    return lode("history", root())


def opened(path):
    return lode("history", root(), "--opened", path)


def history_backfill():
    return lode("history", root(), "--backfill")


def notes(search=None):
    words = fold(search or "").split()
    open_by_path = Counter(i["path"] for i in lode("query", root(), json.dumps({"kind": "task", "done": False})))
    rows = []
    for n in lode("notes", root()):
        key = fold("\n".join([n["path"], *n.get("tags", [])]))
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


def preview_repeat(rule, times, count, **args):
    """As main.rs's preview_repeat, through `lode repeat`. A refusal rejects with the engine's
    reason alone, as main.rs's `Err(String)` does."""
    spans = ", ".join(t["start"] + (f"-{t['end']}" if t.get("end") else "") for t in times)
    try:
        until = ["--until", args["until"]] if args.get("until") else []
        return lode("repeat", rule, *(["--times", spans] if spans else []), "--from", args["from"], *until, "-n", str(count))
    except Refused as e:
        raise Refused(e.error["why"] if isinstance(e.error, dict) else e.error) from None


def create_mine(path):
    typed = path.strip()
    p = Path(os.path.expanduser(typed))
    out = lode("init", str(p))
    made = Path(out["mine"])
    state["root"] = str(made)
    return {"root": str(made), "name": made.name, "unwatched": None}


def app_settings():
    return {
        "settings": state["prefs"],
        "xdg_mines_dir": "~/Documents",
        "config_path": "~/.config/org.lode.desktop/settings.json",
    }


def save_app_settings(settings):
    state["prefs"] = settings
    return app_settings()


def mine_settings():
    s = lode("summary", root())
    return {
        "inbox": None,
        "date": None,
        "resolved_inbox": s.get("inbox"),
        "refusing": s["refusing"][0] if s.get("refusing") else None,
        "file_path": f"{root()}/.lode.toml",
    }


def unfaked(command):
    """A command the harness has no `lode` command for: a scenario that reaches it fails loudly
    rather than passing against a copy of the engine's rule."""
    raise Refused(f"{command} isn't faked in the harness: drive it through lode first")


def open_url(url):
    scheme = url.split(":", 1)[0].lower() if ":" in url else ""
    if scheme not in ("http", "https", "mailto"):
        raise Refused(f"lode opens web and mail links only, not {url}")


COMMANDS = {
    "startup": lambda: None,
    "open_workspace": open_workspace,
    "create_mine": create_mine,
    "pick_folder": lambda title=None, start=None: None,
    "app_settings": app_settings,
    "save_app_settings": save_app_settings,
    "mine_settings": mine_settings,
    "preview_mine_settings": lambda inbox=None, date=None, today=TODAY: {"path": inbox or "Inbox.md", "daily": "{date}" in (inbox or "")},
    "save_mine_settings": lambda was, settings: mine_settings(),
    "open_mine_config": lambda: None,
    "summary": lambda: lode("summary", root()),
    "notes": notes,
    "links": lambda: lode("links", root()),
    "ambiguous": lambda: [[f["from"], f["link"]] for f in lode("links", root(), "--ambiguous")],
    "search": lambda text: lode("search", root(), text),
    "note": note,
    "starts_under": lambda path, item: unfaked("starts_under"),
    "render": render,
    "image": image,
    "query": lambda q: lode("query", root(), json.dumps(q)),
    "when_writes": lambda when, item=None: lode("when", root(), *(["--item", item] if item else []), json.dumps(when)),
    "agenda": lambda q, today: lode("agenda", root(), json.dumps(q), today=today),
    "edit": lambda req: lode("edit", root(), json.dumps(req)),
    "create": lambda req: lode("create", root(), json.dumps(req)),
    "undo": undo,
    "preview_repeat": preview_repeat,
    "read_day": lambda text: lode("day", text),
    "open_in_obsidian": lambda path: None,
    "open_in_editor": lambda path: None,
    "open_url": open_url,
    "history": history,
    "opened": opened,
    "history_backfill": history_backfill,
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
