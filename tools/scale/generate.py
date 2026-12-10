"""Writes a 10,000-note vault for measuring lode at scale, and the same vault as a git repository
with about 2,000 commits for `lode history --backfill`.

    python3 tools/scale/generate.py [OUT]     OUT defaults to ~/.cache/lode-scale

OUT/vault: nested folders, frontmatter with tags and aliases, links with a few dense hubs, about
30,000 Tasks-plugin tasks (dates, priorities, repeats, `[time::]`, ids), five notes of 1 MB,
images, and a year of `.lode/history` moments in this machine's log, with each file's modified
time at its last logged change, so lode opens it the way it opens a vault it has been following,
and writes nothing.
OUT/vault-git: the notes alone, their history only in git. The same seed writes the same bytes.
"""

import datetime
import hashlib
import json
import os
import random
import re
import shutil
import socket
import struct
import subprocess
import sys
import zlib
from pathlib import Path

TODAY = datetime.date(2026, 12, 9)
YEAR_AGO = TODAY - datetime.timedelta(days=365)
ZONE = datetime.timezone(datetime.timedelta(hours=1))
NOTES = 10_000
TASKS = 30_000
COMMITS = 2_000
BIG_NOTES = 5
IMAGES = 400

WORDS = """lava basalt crater vent plume ash tephra magma caldera fissure dome shield cone summit flank
rift glacier fjord moraine basin delta estuary reef atoll lagoon tide current swell harbor
budget invoice contract review draft outline schedule roadmap estimate milestone release backlog
garden kitchen roof window boiler fence shed ladder paint tile drain gutter porch attic
meeting notes summary decision follow-up proposal feedback interview workshop retro planning
river valley ridge canyon mesa plateau trail camp permit gear map compass route pass peak""".split()
VERBS = ["Call", "Email", "Write", "Review", "Book", "Pay", "Fix", "Draft", "Plan", "Read", "Order",
         "Clean", "Check", "Send", "Update", "Ask", "Buy", "Prepare", "File", "Schedule", "Sort", "Test"]
PEOPLE = [f"{a} {b}" for a in ["Ana", "Ben", "Chen", "Dara", "Eli", "Fay", "Gus", "Hana", "Ivo", "Jun",
                                "Kai", "Lena", "Milo", "Nia", "Omar", "Pia", "Quin", "Rosa", "Sami", "Tove"]
          for b in ["Alves", "Berg", "Costa", "Diaz", "Engel", "Fox", "Gray", "Holm", "Ito", "Juhl",
                    "Kova", "Lund", "Moss", "Nash", "Ortiz", "Park", "Quist", "Roth", "Sato", "Tran"]]
TOPICS = ["Volcanology", "Geology", "Hydrology", "Climate", "Cooking", "Woodwork", "Finance", "Health",
          "Running", "Climbing", "Photography", "Rust", "Python", "Databases", "Networks", "Design",
          "Writing", "History", "Music", "Languages"]
PROJECTS = [f"{w.title()} {k}" for w, k in zip(random.Random(3).sample(WORDS, 40), ["project", "plan", "build", "study"] * 10)]
TAGS = [*(f"{t.lower()}" for t in TOPICS), *(f"work/{w}" for w in ["meeting", "review", "ops", "hiring", "planning"]),
        *(f"home/{w}" for w in ["repair", "garden", "kitchen", "money"]), "idea", "waiting", "someday", "urgent",
        "reading", "errand", "call", "trip", "health/run", "health/doctor"]
RULES = ["every day", "every week on Monday", "every week on Tuesday, Friday", "every 2 weeks", "every weekday",
         "every month on the 1st", "every month on the last Friday", "every 3 days", "every year", "every week when done"]
PRIORITY = ["⏫", "🔼", "🔽", "🔺", "⏬"]


def words(rnd, n):
    return " ".join(rnd.choice(WORDS) for _ in range(n))


def day(d):
    return d.isoformat()


def png(width, height, seed):
    """A noisy RGB PNG, so its size on disk is close to width × height × 3."""
    rnd = random.Random(seed)
    row = lambda: b"\0" + rnd.randbytes(width * 3)  # noqa: E731
    raw = b"".join(row() for _ in range(height))
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))  # noqa: E731
    head = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(raw, 1)) + chunk(b"IEND", b"")


def plan_notes(rnd):
    """Every note's path and kind: daily journals, meetings, people, projects, resources, areas,
    an archive, and the hubs (maps of content) that link to hundreds of notes each."""
    notes = []
    d = TODAY - datetime.timedelta(days=3 * 365)
    while d <= TODAY:
        notes.append((f"Journal/{d.year}/{d.month:02d}/{day(d)}.md", "journal", d))
        d += datetime.timedelta(days=1)
    for person in PEOPLE[:400]:
        notes.append((f"People/{person}.md", "person", None))
    for i in range(2000):
        when = TODAY - datetime.timedelta(days=rnd.randrange(0, 900))
        notes.append((f"Meetings/{when.year}/{day(when)} {words(rnd, 2).title()} {i}.md", "meeting", when))
    hubs = [f"Maps/{t} map.md" for t in TOPICS] + ["Maps/Home.md", "Maps/Projects.md", "Maps/People.md", "Maps/Reading.md", "Maps/Index.md"]
    for hub in hubs:
        notes.append((hub, "hub", None))
    rest = NOTES - len(notes) - BIG_NOTES
    for i in range(rest):
        r = rnd.random()
        if r < 0.3:
            project = rnd.choice(PROJECTS)
            notes.append((f"Projects/{project}/{words(rnd, 3).capitalize()} {i}.md", "project", None))
        elif r < 0.7:
            topic = rnd.choice(TOPICS)
            sub = rnd.choice(["Notes", "Papers", "Books", "Talks", "Snippets"])
            notes.append((f"Resources/{topic}/{sub}/{words(rnd, 3).capitalize()} {i}.md", "resource", None))
        elif r < 0.85:
            area = rnd.choice(["Work", "Home", "Health", "Finance", "Travel"])
            notes.append((f"Areas/{area}/{words(rnd, 2).capitalize()} {i}.md", "area", None))
        else:
            year = rnd.choice([2021, 2022, 2023, 2024])
            notes.append((f"Archive/{year}/{rnd.choice(PROJECTS)}/{words(rnd, 3).capitalize()} {i}.md", "archive", None))
    for i in range(BIG_NOTES):
        notes.append((f"Resources/Dumps/Export {i}.md", "big", None))
    assert len(notes) == NOTES, len(notes)
    return notes, hubs


def task_line(rnd, indent, ids):
    """One Tasks-plugin task: a status, words, maybe tags, `[time::]` and emoji fields, most with a
    date within half a year of today."""
    text = f"{rnd.choice(VERBS)} {words(rnd, rnd.randrange(2, 7))}"
    if rnd.random() < 0.2:
        text += f" with [[{rnd.choice(PEOPLE[:400])}]]"
    if rnd.random() < 0.35:
        text += f" #{rnd.choice(TAGS)}"
    r = rnd.random()
    status = " " if r < 0.38 else "/" if r < 0.41 else "-" if r < 0.45 else "x"
    fields = []
    when = TODAY + datetime.timedelta(days=int(rnd.gauss(0, 70)))
    if status == " " and rnd.random() < 0.08:
        start, end = rnd.randrange(7, 20), rnd.choice([None, 30, 45, 60, 90])
        at = f"{start:02d}:{rnd.choice(['00', '15', '30', '45'])}"
        if end:
            stop = datetime.datetime(2000, 1, 1, int(at[:2]), int(at[3:])) + datetime.timedelta(minutes=end)
            at += f"-{stop:%H:%M}"
        fields.append(f"[time:: {at}]")
    if rnd.random() < 0.25:
        fields.append(rnd.choice(PRIORITY))
    if rnd.random() < 0.04:
        fields.append(f"🔁 {rnd.choice(RULES)}")
    if ids and rnd.random() < 0.01:
        fields.append(f"🆔 {ids.pop()}")
    elif ids and rnd.random() < 0.01:
        fields.append(f"⛔ {rnd.choice(sorted(ids))}")
    if rnd.random() < 0.08:
        fields.append(f"🛫 {day(when - datetime.timedelta(days=rnd.randrange(1, 10)))}")
    if rnd.random() < 0.3:
        fields.append(f"⏳ {day(when - datetime.timedelta(days=rnd.randrange(0, 5)))}")
    if rnd.random() < 0.55:
        fields.append(f"📅 {day(when)}")
    if rnd.random() < 0.3:
        fields.append(f"➕ {day(when - datetime.timedelta(days=rnd.randrange(5, 60)))}")
    if status == "x":
        fields.append(f"✅ {day(min(when, TODAY))}")
    if status == "-":
        fields.append(f"❌ {day(min(when, TODAY))}")
    return f"{indent}- [{status}] {text} {' '.join(fields)}".rstrip()


def link(rnd, names, here, near):
    """A wikilink, mostly to a note in the same folder or one the note's kind ties it to, in one of
    the forms Obsidian writes; one in fifty leads nowhere yet."""
    if rnd.random() < 0.02:
        return f"[[{words(rnd, 2).title()}]]"
    target = rnd.choice(near) if near and rnd.random() < 0.6 else rnd.choice(names)
    stem = Path(target).stem
    r = rnd.random()
    if r < 0.1:
        return f"[[{stem}|{words(rnd, 2)}]]"
    if r < 0.15:
        return f"[[{stem}#{rnd.choice(['Notes', 'Tasks', 'Links'])}]]"
    if r < 0.18:
        rel = os.path.relpath(target, os.path.dirname(here) or ".").replace(" ", "%20")
        return f"[{stem}]({rel})"
    return f"[[{stem}]]"


def body(rnd, path, kind, when, names, by_folder, images, ids, tasks_left):
    """A note's text, with about `tasks_left` tasks."""
    near = by_folder.get(os.path.dirname(path), [])
    lines = []
    if rnd.random() < 0.6 or kind in ("person", "project"):
        tags = rnd.sample(TAGS, rnd.randrange(0, 4))
        lines.append("---")
        lines.append(f"tags: [{', '.join(tags)}]")
        if rnd.random() < 0.25:
            lines.append(f"aliases: [{words(rnd, 2).title()}, {words(rnd, 1).upper()}]")
        lines.append(f"created: {day(when or TODAY - datetime.timedelta(days=rnd.randrange(0, 1000)))}")
        if kind == "project":
            lines.append(f"status: {rnd.choice(['active', 'paused', 'done'])}")
        lines.append("---")
    lines.append(f"# {Path(path).stem}")
    lines.append("")
    sections = rnd.randrange(1, 5)
    for s in range(sections):
        if s:
            lines.append("")
            lines.append(f"## {rnd.choice(['Notes', 'Tasks', 'Links', 'Log', 'Ideas', 'Questions'])} {s}")
        for _ in range(rnd.randrange(1, 4)):
            sentence = f"{words(rnd, rnd.randrange(8, 30)).capitalize()}."
            for _ in range(rnd.randrange(0, 3)):
                sentence += f" See {link(rnd, names, path, near)}."
            if rnd.random() < 0.08:
                sentence += f" #{rnd.choice(TAGS)}"
            lines.append(sentence)
            lines.append("")
        if images and rnd.random() < 0.03:
            lines.append(f"![[{rnd.choice(images)}]]")
            lines.append("")
        for _ in range(rnd.randrange(0, 4)):
            lines.append(f"- {words(rnd, rnd.randrange(3, 10))}")
        n = tasks_left // (sections - s) if s < sections else 0
        n = max(0, int(rnd.gauss(n, 1)))
        for t in range(n):
            lines.append(task_line(rnd, "    " if t and rnd.random() < 0.15 else "", ids))
            tasks_left -= 1
        if n:
            lines.append("")
    return "\n".join(lines) + "\n", tasks_left


def big_body(rnd, path, names):
    """A pasted export of about 1 MB: many short sections, a few links, a few tasks."""
    lines = [f"# {Path(path).stem}", ""]
    size = 0
    while size < 1_000_000:
        lines.append(f"## {words(rnd, 3).title()}")
        for _ in range(8):
            line = f"{words(rnd, 25).capitalize()}."
            if rnd.random() < 0.02:
                line += f" [[{Path(rnd.choice(names)).stem}]]"
            lines.append(line)
            size += len(line) + 1
        if rnd.random() < 0.05:
            lines.append(task_line(rnd, "", set()))
        lines.append("")
    return "\n".join(lines) + "\n"


def hub_body(rnd, path, names):
    """A map of content: a list of links to 300 to 800 notes."""
    lines = [f"# {Path(path).stem}", "", "#map", ""]
    for target in sorted(rnd.sample(names, rnd.randrange(300, 800))):
        lines.append(f"- [[{Path(target).stem}]] {words(rnd, 4)}")
    return "\n".join(lines) + "\n"


def machine():
    """lode's name for this machine's log, as history.rs's `machine` makes it."""
    slug = "-".join(w for w in re.split(r"[^a-z0-9]", socket.gethostname().lower()) if w)
    return {"": "machine", "git": "git-machine"}.get(slug, slug)


def stamp(d, rnd):
    at = datetime.datetime(d.year, d.month, d.day, rnd.choice([7, 8, 9, 10, 11, 13, 14, 15, 16, 20, 21, 22]), rnd.randrange(60), tzinfo=ZONE)
    return at.isoformat()


def lives(rnd, notes):
    """Each note's life over the year before TODAY: the days it was changed (the first one made,
    when it was made in the year) and the days it was opened."""
    span = [YEAR_AGO + datetime.timedelta(days=i) for i in range(366)]
    out = {}
    for path, kind, when in notes:
        if kind == "journal":
            changed = [when] + ([when + datetime.timedelta(days=1)] if rnd.random() < 0.4 else [])
            changed = [d for d in changed if YEAR_AGO <= d <= TODAY]
            made = when >= YEAR_AGO
        else:
            made = rnd.random() < 0.45 if kind != "big" else False
            first = rnd.choice(span) if made else YEAR_AGO
            if kind == "meeting" and when:
                made, first = when >= YEAR_AGO, max(when, YEAR_AGO)
            rate = {"project": 0.04, "hub": 0.05, "area": 0.03, "person": 0.01}.get(kind, 0.008)
            changed = ([first] if made else []) + [d for d in span if d > first and rnd.random() < rate]
        opened = [d for d in span if rnd.random() < 0.006]
        out[path] = (made, sorted(set(changed)), opened)
    return out


def moments(rnd, notes, life):
    """The live log a year of lode use would have written: each change (a saved burst, logged
    several times while someone types), each task done or added, each note opened."""
    out = []
    for path, _, _ in notes:
        made, changed, opened = life[path]
        key = hashlib.sha1(path.encode()).hexdigest()[:16]
        add = lambda at, what, **more: out.append((at, {"at": at, "note": key, "source": "live", "what": what, "path": path, **more}))  # noqa: E731
        if not made:
            add(stamp(YEAR_AGO, rnd), "created")
        for i, d in enumerate(changed):
            at = stamp(d, rnd)
            add(at, "created" if made and i == 0 else "changed")
            for _ in range(rnd.randrange(0, 6)):
                add(at, "changed")
            for n in range(rnd.randrange(1, 4) if rnd.random() < 0.3 else 0):
                add(at, "task-done", text=f"{words(rnd, 4)} {n}")
            for n in range(rnd.randrange(1, 3) if rnd.random() < 0.3 else 0):
                add(at, "task-added", text=f"{words(rnd, 4)} {n}")
        for d in opened:
            add(stamp(d, rnd), "opened")
    out.sort(key=lambda m: m[0])
    return [m for _, m in out]


def write_vault(out, rnd):
    vault = out / "vault"
    shutil.rmtree(vault, ignore_errors=True)
    vault.mkdir(parents=True)
    notes, hubs = plan_notes(rnd)
    names = [p for p, _, _ in notes]
    by_folder = {}
    for p in names:
        by_folder.setdefault(os.path.dirname(p), []).append(p)
    images = []
    for i in range(IMAGES):
        side = 800 if i % 50 == 0 else rnd.choice([16, 32, 64, 120])
        name = f"Attachments/img {i:03d}.png"
        (vault / name).parent.mkdir(parents=True, exist_ok=True)
        (vault / name).write_bytes(png(side, side * 3 // 4, i))
        images.append(Path(name).name)
    ids = {f"t{n:04x}" for n in range(400)}
    texts = {}
    plain = [n for n in notes if n[1] not in ("hub", "big")]
    tasks_left = TASKS
    for i, (path, kind, when) in enumerate(plain):
        share = tasks_left // (len(plain) - i)
        want = max(0, int(rnd.expovariate(1 / share))) if share else 0
        text, left = body(rnd, path, kind, when, names, by_folder, images, ids, want)
        tasks_left -= want - left
        texts[path] = text
    for path, kind, _ in notes:
        if kind == "hub":
            texts[path] = hub_body(rnd, path, names)
        elif kind == "big":
            texts[path] = big_body(rnd, path, names)
    for path, text in texts.items():
        dest = vault / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(text)
    (vault / ".obsidian").mkdir()
    (vault / ".obsidian/app.json").write_text("{}\n")
    (vault / ".lode.toml").write_text('inbox = "Inbox.md"\n')
    life = lives(rnd, notes)
    log = vault / ".lode/history" / f"{machine()}.jsonl"
    log.parent.mkdir(parents=True)
    played = moments(rnd, notes, life)
    log.write_text("".join(json.dumps(m, ensure_ascii=False) + "\n" for m in played))
    last = {}
    for m in played:
        if m["what"] in ("created", "changed"):
            last[m["path"]] = max(last.get(m["path"], m["at"]), m["at"])
    for path, at in last.items():
        when = datetime.datetime.fromisoformat(at).timestamp()
        os.utime(vault / path, (when, when))
    return vault, notes, texts, life, len(played)


def write_git(out, rnd, notes, texts, life):
    """The notes as a git repository: one commit of the notes made before the year, then about
    2,000 commits over the year, each making or growing a few notes, ending at the vault's text."""
    repo = out / "vault-git"
    shutil.rmtree(repo, ignore_errors=True)
    repo.mkdir(parents=True)
    subprocess.run(["git", "init", "-q", "-b", "main", str(repo)], check=True)
    changes = {}
    for path, _, _ in notes:
        made, changed, _ = life[path]
        days = changed if made else [YEAR_AGO] + changed
        for i, d in enumerate(days):
            changes.setdefault(d, []).append((path, (i + 1) / len(days)))
    days = sorted(changes)
    stream = []
    ident = "Scale <scale@example.invalid>"
    per_day = max(1, round(sum(len(changes[d]) for d in days[1:]) / (COMMITS - 1)))
    commit = 0

    def version(path, share):
        lines = texts[path].splitlines(keepends=True)
        return "".join(lines[: max(1, round(len(lines) * share))]).encode()

    for d in days:
        touched = changes[d]
        batches = [touched] if d == YEAR_AGO else [touched[i:i + per_day] for i in range(0, len(touched), per_day)]
        for n, batch in enumerate(batches):
            commit += 1
            at = int(datetime.datetime(d.year, d.month, d.day, 8 + n % 14, n * 7 % 60, tzinfo=ZONE).timestamp())
            msg = f"notes {day(d)}".encode()
            stream.append(f"commit refs/heads/main\nmark :{commit}\nauthor {ident} {at} +0100\ncommitter {ident} {at} +0100\ndata {len(msg)}\n".encode() + msg + b"\n")
            if commit > 1:
                stream.append(f"from :{commit - 1}\n".encode())
            for path, share in batch:
                data = version(path, share)
                stream.append(f'M 100644 inline "{path}"\ndata {len(data)}\n'.encode() + data + b"\n")
    subprocess.run(["git", "-C", str(repo), "fast-import", "--quiet"], input=b"".join(stream), check=True)
    subprocess.run(["git", "-C", str(repo), "checkout", "-q", "-f", "main"], check=True)
    return repo, commit


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else Path.home() / ".cache/lode-scale").expanduser()
    if str(out.resolve()).startswith("/tmp"):
        sys.exit("/tmp is memory here: write the vault somewhere on disk.")
    rnd = random.Random(2026)
    vault, notes, texts, life, played = write_vault(out, rnd)
    tasks = sum(t.count("\n- [") + t.startswith("- [") + t.count("\n    - [") for t in texts.values())
    repo, commits = write_git(out, rnd, notes, texts, life)
    size = sum(f.stat().st_size for f in vault.rglob("*") if f.is_file())
    print(json.dumps({"vault": str(vault), "notes": len(texts), "tasks": tasks, "moments": played,
                      "bytes": size, "git": str(repo), "commits": commits}))


if __name__ == "__main__":
    main()
