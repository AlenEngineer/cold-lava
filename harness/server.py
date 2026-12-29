"""Test-only: serves crates/app/ui and answers the app's commands with the real `lode` CLI.

POST /invoke/<command> with the command's arguments as JSON answers {"ok": value} or
{"err": error}, as Tauri's invoke resolves or rejects. GET /harness/calls lists the calls made.
"""

import base64
import json
import os
import subprocess
import sys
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

# The app's settings as a first start reads them; prefs.rs's test keeps the file to the app's.
FIRST_START = json.loads((HERE / "app-settings.json").read_text())

state = {
    "root": None,
    "calls": [],
    "prefs": FIRST_START["settings"],
}


class Refused(Exception):
    def __init__(self, error):
        self.error = error


def lode(*args, today=TODAY, stdin=None):
    env = {**os.environ, "LODE_TODAY": today}
    p = subprocess.run([str(LODE), *args], capture_output=True, input=stdin, env=env)
    if p.returncode == 0:
        return json.loads(p.stdout)
    if p.returncode == 2:
        raise Refused(json.loads(p.stdout))
    raise Refused(p.stderr.decode().strip().removeprefix("lode: "))


def root():
    if not state["root"]:
        raise Refused("No workspace is open.")
    return state["root"]


def open_workspace(path):
    """As main.rs's open_workspace: the mine the folder `path` is in, whose root `lode find`
    names, or why lode opens nothing there, as the engine refused it. `~`
    and the trim are main.rs's (`prefs::expand_tilde`), which the CLI leaves to the shell."""
    root = lode("find", os.path.expanduser(path.strip()))["mine"]
    state["root"] = root
    return {"root": root, "name": Path(root).name, "unwatched": None}


def history():
    return lode("history", root())


def opened(path):
    return lode("history", root(), "--opened", path)


def history_backfill():
    return lode("history", root(), "--backfill")


def notes(search=None, links=None):
    return lode("notes", root(), *(["--search", search] if search else []), *(["--links"] if links else []))


def tags(prefix=None):
    return lode("tags", root(), *(["--prefix", prefix] if prefix else []))


def note(path):
    try:
        page = lode("note", root(), path)
    except Refused:
        return None
    return {**page, "backlinks": [[b["from"], b["link"]] for b in page["backlinks"]]}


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
        raise Refused(f"Can't show {path}: the image is over 16 MB.")
    return f"data:{mime};base64,{base64.b64encode(data).decode()}"


def edit_frontmatter(path, change, rev=None):
    """As main.rs's edit_frontmatter: a `PropChange` (model.rs) as the flags `lode edit-frontmatter` takes."""
    flags = {"add-tag": "--add-tag", "remove-tag": "--remove-tag", "add-property": "--add", "set-property": "--set", "remove-property": "--remove"}
    values = [change[name] for name in ("tag", "key", "value") if name in change]
    return lode("edit-frontmatter", root(), path, *(["--rev", rev] if rev else []), flags[change["op"]], *values)


def add_image(note, mime, data, name=None):
    named = ["--name", name] if name else []
    return lode("add-image", root(), note, "--mime", mime, *named, stdin=base64.b64decode(data))


def add_image_file(note, file):
    """As main.rs's add_image_file: nothing for a folder, else the file's bytes and name, given to `lode`."""
    if Path(file).is_dir():
        return None
    return lode("add-image", root(), note, "--mime", "", "--name", Path(file).name, stdin=Path(file).read_bytes())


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
    """As main.rs's create_mine: `lode init`, then the mine it made opened."""
    return open_workspace(lode("init", os.path.expanduser(path.strip()))["mine"])


def app_settings():
    return {**FIRST_START, "settings": state["prefs"]}


def save_app_settings(settings):
    state["prefs"] = settings
    return app_settings()


def preview_mine_settings(inbox, date, today):
    return lode("settings", "--preview", json.dumps({"inbox": inbox, "date": date}), today=today)


def save_mine_settings(was, settings):
    return lode("settings", root(), "--save", json.dumps(settings), "--was", json.dumps(was))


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
    "mine_settings": lambda: lode("settings", root()),
    "preview_mine_settings": preview_mine_settings,
    "save_mine_settings": save_mine_settings,
    "open_mine_config": lambda: None,
    "summary": lambda: lode("summary", root()),
    "notes": notes,
    "tags": tags,
    "links": lambda: lode("links", root()),
    "ambiguous": lambda: [[f["from"], f["link"]] for f in lode("links", root(), "--ambiguous")],
    "search": lambda text: lode("search", root(), text),
    "places": lambda request: lode("places", root(), json.dumps(request)),
    "note": note,
    "read_note": lambda path: lode("read-note", root(), path),
    "save_note": lambda path, expected, text: lode("save-note", root(), path, "--text", text, "--was", expected),
    "create_note": lambda path: lode("create-note", root(), path),
    "rename_note": lambda **args: lode("rename-note", root(), args["from"], args["to"]),
    "delete_note": lambda path: lode("delete-note", root(), path),
    "edit_frontmatter": edit_frontmatter,
    "add_image": add_image,
    "add_image_file": add_image_file,
    "starts_under": lambda path, item, when: lode("starts-under", root(), item, json.dumps(when)),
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
    "marks": lambda text: lode("marks", stdin=text.encode()),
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
