"""Test-only: a copy of example-mine with the design's sample tasks, a note to render with a
table and an image, a note of pasted HTML, a task that repeats by a rule the picker can't build,
a task whose box lode can't tick, a day planned by the hour (9 December), an inbox at Inbox.md,
and an empty mine. Besides: `fresh`, a git repository lode has kept no history of, and `big`,
1,000 linked notes. The example mine and `big` get about fourteen months of history as moments
in .lode/history/, read back by the real `lode history`; `fresh` has its history only in git.
Each of those is a mine: its .lode.toml says format = 1. So is `nested`, which holds a folder with
its own .lode.toml and a vault, a folder with its own .obsidian/. The folders lode opens nothing in, each for a row of docs/mine.md's table:
`broken` (a .lode.toml that isn't valid TOML), `old` (a .lode.toml from before the mine), `vault`
(.obsidian/) and `plain` (nothing).

Run from anywhere; writes harness/ws/{example-mine,empty,nested,broken,old,vault,plain,fresh,big}.
"""

import datetime
import hashlib
import json
import os
import random
import shutil
import subprocess
import struct
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
WS = HERE / "ws"

FIELD_SEASON = """---
tags: [trip]
kanban-plugin: basic
---

## To do

- [ ] Book the flight to [[Kīlauea]] #trip priority:high due:2026-12-09
- [ ] Pack the gas masks #trip due:2026-12-12
- [ ] Renew the travel insurance #admin priority:high due:2026-12-05
- [ ] Email the observatory about access to the lava lake viewpoint, and ask whether the Crater Rim Drive closure is still in place after the summit collapse #trip due:2026-12-09
- [ ] Plan a week at [[Yellowstone]] #trip priority:low due:2027-03-01

## Doing

- [/] Read up on [[Pāhoehoe]] and [[ʻAʻā]] #reading due:2026-12-11

## Done

- [x] Renew the park permit #admin done:2026-12-02
- [-] Buy a second tripod cancelled:2026-12-01

%% kanban:settings
```
{"kanban-plugin":"basic"}
```
%%
"""

JOURNAL = """---
tags: [journal]
mood: curious
---
# Tuesday 8 December

Watched the Krafft film again; the talk needs a table that compares eruptions by VEI.

| Eruption | Year | VEI |
| :-- | --: | :-: |
| [[Krakatoa]] | 1883 | 6 |
| [[Mount St. Helens]] | 1980 | 5 |
| [[Eyjafjallajökull]] | 2010 | 4 |

![[vei-scale.png|360]]

> Each step on the scale is about **ten times** the erupted volume of the one before.

See the [USGS page on the VEI](https://www.usgs.gov/programs/VHP) and [[Tambora]], which has no
note yet. The numbers are in `Eruptions.csv`. #talk

## Tasks

- [ ] Finish the [[Katia and Maurice Krafft]] film notes #reading priority:low due:2026-12-15
- [x] Sketch the [[Subduction Zone]] diagram #diagram done:2026-12-07
- [ ] Draft the VEI comparison table for the talk priority:medium due:2026-12-14
    - [ ] Pick three eruptions per step
    - [x] Check [[Krakatoa]] numbers done:2026-12-08
- [ ] Find a source for the 1980 death toll #source

## Ideas

- A board of every eruption by year
- Colour volcano notes by country
"""

PASTED = """---
source: clipboard
---
# Pasted from a web page

<script>window.__pwned = "script"</script>
<img src="x" onerror="window.__pwned = 'onerror'">
<iframe src="https://example.com"></iframe>
<p style="color: red" onclick="window.__pwned = 'onclick'">A paragraph that came with a style and a click handler.</p>
<a href="javascript:window.__pwned = 'link'">A javascript: link</a> and <a href="https://example.com/vei">a web link</a>.

<details><summary>Notes from the page</summary>

The <kbd>Esc</kbd> key closes the viewer. <mark>Marked</mark> text, H<sub>2</sub>O and m<sup>3</sup> stay.

</details>

- [ ] Check the pasted numbers #source
"""


def png(width, height, pixel):
    """A PNG of `pixel(x, y)` -> (r, g, b)."""
    rows = b"".join(b"\0" + bytes(c for x in range(width) for c in pixel(x, y)) for y in range(height))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    head = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


def vei_scale(x, y):
    """Eight bars, VEI 0 to 7, from ember yellow to deep red, on sand."""
    bar, gap = 52, 8
    i, inside = divmod(x - gap, bar + gap)
    if 0 <= i < 8 and x >= gap and inside < bar and y >= 200 - 12 - 22 * (i + 1):
        return (240 - 12 * i, 200 - 24 * i, 60 - 6 * i)
    return (244, 239, 230)


APPEND = {
    "People/Pliny the Younger.md": "\n## Reading\n\n- [/] Read both letters to Tacitus #reading\n- [x] Find a translation done:2026-11-28\n",
    "Volcanoes/Eyjafjallajökull.md": "\n- [?] Add photos of the 2010 ash plume\n- [ ] Check the ash advisory every:month-on-the-1st-and-15th due:2026-12-14\n",
    "Volcanoes/Krakatoa.md": "\n## To check\n\n- [ ] Read the Royal Society report on [[Krakatoa]] #source priority:medium due:2026-11-20\n",
    "Volcanoes/Mount Fuji.md": "\n## Next\n\n- [ ] Compare [[Mount Fuji]] with [[Mount St. Helens]] before and after 1980 #reading due:2027-01-08\n",
    "Concepts/Subduction Zone.md": "\n- [x] Draw the cross-section #diagram done:2026-12-07\n",
    "Journal/2026-12-09.md": """
## Plan

- [ ] Call the assay office about the sample fees time:08:00 scheduled:2026-12-09
- [ ] Log the weather time:09:00,21:00 every:day scheduled:2026-12-09
- [ ] Sort the sample bags time:10:30-12:00 scheduled:2026-12-09
- [ ] Video call with the assay lab time:13:00-14:00 scheduled:2026-12-09
- [ ] Load the truck time:13:30-14:30 scheduled:2026-12-09
- [ ] Buy fuel for the camp stove scheduled:2026-12-09
- [ ] Test the camp stove time:16:00-16:30 scheduled:2026-12-09
- [ ] Draft the claim application scheduled:2026-12-09 due:2026-12-11
- [ ] Book the motel in Virginia City start:2026-12-12 due:2026-12-14
""",
}


TODAY = datetime.date(2026, 12, 9)
FIRST_DAY = datetime.date(2025, 10, 1)
ZONE = datetime.timezone(datetime.timedelta(hours=-5))
LINKS = WS / "big.links.json"
HISTORY = ".lode/history/harness.jsonl"

# Per note, how it lived, from which its moments are made.
# "steady": written in all along; "faded": busy for a while, then dropped; "settled": written
# once and since only read now and then; "old": made before the history starts, rarely touched.
LIVES = {
    "Inbox/Field Season.md": "steady",
    "Journal/2026-12-08.md": "journal",
    "Journal/2026-12-09.md": "journal",
    "Journal/2026-11-05.md": "journal",
    "Projects/Prospecting Trip.md": "steady",
    "Projects/Assay Log.md": "steady",
    "Inbox/Loose thought.md": "steady",
    "Inbox/Pasted page.md": "settled",
    "Volcanoes/Kīlauea.md": "steady",
    "Volcanoes/Krakatoa.md": "steady",
    "Volcanoes/Eyjafjallajökull.md": "steady",
    "Volcanoes/Mount Fuji.md": "faded",
    "Volcanoes/Mount St. Helens.md": "faded",
    "Volcanoes/Yellowstone.md": "faded",
    "Volcanoes/Vesuvius.md": "faded",
    "Volcanoes/Parícutin.md": "old",
    "Volcanoes/Mauna Loa.md": "settled",
    "People/Katia and Maurice Krafft.md": "steady",
    "People/Pliny the Younger.md": "faded",
    "People/David A. Johnston.md": "old",
    "Mines/Comstock Lode.md": "faded",
    "Mines/Kalgoorlie.md": "old",
    "Mines/Potosí.md": "old",
    "Concepts/Subduction Zone.md": "steady",
    "Concepts/Volcanic Explosivity Index.md": "steady",
    "Concepts/Lava.md": "faded",
    "Concepts/Lode.md": "faded",
}


def stamp(day, rnd):
    hour = rnd.choice([7, 8, 9, 10, 11, 13, 14, 15, 16, 20, 21, 22])
    at = datetime.datetime(day.year, day.month, day.day, hour, rnd.randrange(60), tzinfo=ZONE)
    return at.isoformat()


AWAY = (datetime.date(2026, 8, 3), datetime.date(2026, 8, 16))


def away(day):
    return AWAY[0] <= day <= AWAY[1]


def busy(day):
    """How likely a day is to see writing: weekdays more, none on an August fortnight away, a busy run-up to the field season."""
    p = 0.55 if day.weekday() < 5 else 0.2
    if away(day):
        return 0
    if day >= datetime.date(2026, 11, 2):
        p = min(0.95, p * 1.6)
    if datetime.date(2026, 3, 1) <= day <= datetime.date(2026, 4, 15):
        p *= 1.3
    return p


def lived(path, lives, rnd, span):
    """The days a note was made, changed and opened on, as `lives` says it lived."""
    life = lives(path, rnd)
    if life == "journal":
        first = datetime.date.fromisoformat(Path(path).stem)
        changed = [first, *(d for d in (first + datetime.timedelta(days=1),) if d <= TODAY and rnd.random() < 0.5)]
    else:
        if life == "old":
            first = FIRST_DAY - datetime.timedelta(days=rnd.randrange(60, 500))
        else:
            first = rnd.choice(span[: len(span) * 3 // 4])
            if away(first):
                first = AWAY[1] + datetime.timedelta(days=1)
        stop = {
            "steady": TODAY,
            "faded": first + datetime.timedelta(days=rnd.randrange(40, 160)),
            "settled": first + datetime.timedelta(days=rnd.randrange(1, 6)),
            "old": FIRST_DAY + datetime.timedelta(days=rnd.randrange(0, 90)),
        }[life]
        rate = {"steady": 0.15, "faded": 0.13, "settled": 0.5, "old": 0.03}[life]
        changed = [first]
        changed += [d for d in span if max(first, FIRST_DAY) < d <= min(stop, TODAY) and rnd.random() < rate * busy(d) * 2]
        if life == "steady" and changed[-1:] != [TODAY] and rnd.random() < 0.5:
            changed.append(TODAY - datetime.timedelta(days=rnd.randrange(0, 4)))
    changed = sorted(set(changed))
    opened = [d for d in span if changed[-1] < d and not away(d) and rnd.random() < {"settled": 0.01, "old": 0.002}.get(life, 0.02)]
    return changed, opened


def history(root, lives, seed):
    """Writes the moments of every note under `root`, each living as `lives` says, to HISTORY, and
    sets each file's modified time to its last change, so lode finds nothing newer to catch up on."""
    rnd = random.Random(seed)
    span = [FIRST_DAY + datetime.timedelta(days=i) for i in range((TODAY - FIRST_DAY).days + 1)]
    paths = sorted(str(p.relative_to(root)) for p in root.rglob("*.md") if not any(part.startswith(".") for part in p.relative_to(root).parts))
    moments = []
    for path in paths:
        changed, opened = lived(path, lives, rnd, span)
        key = "fixture-" + hashlib.sha1(path.encode()).hexdigest()[:12]
        moment = lambda at, what, **more: moments.append({"at": at, "note": key, "source": "live", "what": what, "path": path, **more})  # noqa: E731
        last = None
        for i, d in enumerate(changed):
            last = stamp(d, rnd)
            moment(last, "created" if i == 0 else "changed")
            for n in range(rnd.randrange(1, 4) if rnd.random() < 0.35 else 0):
                moment(last, "task-done", text=f"{path} {d} done {n}")
            for n in range(rnd.randrange(1, 3) if rnd.random() < 0.3 else 0):
                moment(last, "task-added", text=f"{path} {d} added {n}")
        for d in opened:
            moment(stamp(d, rnd), "opened")
        when = datetime.datetime.fromisoformat(last).timestamp()
        os.utime(root / path, (when, when))
    moments.sort(key=lambda m: m["at"])
    log = root / HISTORY
    log.parent.mkdir(parents=True, exist_ok=True)
    log.write_text("".join(json.dumps(m, ensure_ascii=False) + "\n" for m in moments))


FRESH = ["Concepts/Lava.md", "Concepts/Hotspot.md", "Concepts/Shield Volcano.md", "Volcanoes/Kīlauea.md",
         "Volcanoes/Mauna Loa.md", "Volcanoes/Krakatoa.md", "Mines/Comstock Lode.md", "Inbox/Loose thought.md"]


def git(ws, *args, when=None):
    env = {**os.environ, "GIT_AUTHOR_NAME": "harness", "GIT_AUTHOR_EMAIL": "harness@example.invalid",
           "GIT_COMMITTER_NAME": "harness", "GIT_COMMITTER_EMAIL": "harness@example.invalid"}
    if when:
        env |= {"GIT_AUTHOR_DATE": when, "GIT_COMMITTER_DATE": when}
    subprocess.run(["git", "-C", str(ws), *args], check=True, capture_output=True, env=env)


def fresh():
    """A git repository of eight notes that lode has no history of: a year of commits, and files
    whose modified times are all lode can see until it reads them."""
    ws = WS / "fresh.git-template"
    rnd = random.Random(5)
    span = [FIRST_DAY + datetime.timedelta(days=i) for i in range((TODAY - FIRST_DAY).days + 1)]
    days = {}
    for path in FRESH:
        changed, _ = lived(path, lambda p, r: "steady", rnd, span)
        for d in changed:
            days.setdefault(d, []).append(path)
    git(ws.parent, "init", "-q", "-b", "main", ws.name)
    for d in sorted(days):
        for path in days[d]:
            dest = ws / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            if not dest.exists():
                shutil.copy(REPO / "example-mine" / path, dest)
            else:
                with open(dest, "a") as f:
                    f.write(f"\nWritten on {d}.\n")
        git(ws, "add", "-A")
        git(ws, "commit", "-q", "-m", f"Notes of {d}", when=stamp(d, rnd))
    for i, path in enumerate(FRESH):
        when = datetime.datetime.combine(TODAY - datetime.timedelta(days=[2, 9, 15, 40, 41, 75, 130, 160][i]), datetime.time(15), ZONE)
        os.utime(ws / path, (when.timestamp(), when.timestamp()))
    return ws


BIG = 1000
FOLDERS = ["Volcanoes", "Concepts", "People", "Mines", "Journal", "Projects", "Reading", "Field", "Maps", "Samples", "Talks", "Inbox"]


def big():
    """1,000 notes in twelve folders: each links to one to four others, mostly near it in its own folder, a few anywhere."""
    rnd = random.Random(11)
    ws = WS / "big"
    names = [f"{FOLDERS[i % len(FOLDERS)]}/Note {i:04d}" for i in range(BIG)]
    links = {}
    linked = [0] * BIG
    for i in range(BIG):
        targets = set()
        for _ in range(rnd.choice([1, 1, 2, 2, 3, 4])):
            if rnd.random() < 0.9:
                j = i + len(FOLDERS) * rnd.choice([-3, -2, -1, 1, 2, 3])
            else:
                j = rnd.choices(range(BIG), weights=[1 + 4 * n for n in linked])[0] if i % 5 == 0 else rnd.randrange(BIG)
            if j != i and 0 <= j < BIG:
                targets.add(j)
        for j in targets:
            linked[j] += 1
        links[names[i] + ".md"] = sorted(names[j] + ".md" for j in targets)
    for i, name in enumerate(names):
        dest = ws / f"{name}.md"
        dest.parent.mkdir(parents=True, exist_ok=True)
        body = " ".join(f"[[{Path(t).stem}]]" for t in links[name + ".md"])
        dest.write_text(f"# {Path(name).stem}\n\nSee {body}.\n")
    LINKS.write_text(json.dumps(links))
    return ws


def lives(path, rnd):
    return LIVES.get(path, rnd.choice(["steady", "faded", "faded", "settled", "old", "old"]))


def main():
    """Writes everything afresh but `fresh` and `big`, which nothing writes to and which take a while to make."""
    for made in ("example-mine", "empty", "nested", "broken", "old", "vault", "plain"):
        shutil.rmtree(WS / made, ignore_errors=True)
    ex = WS / "example-mine"
    # Only the tracked notes: lode run on the repo's copy leaves this machine's .lode/ there.
    shutil.copytree(REPO / "example-mine", ex, ignore=shutil.ignore_patterns(".lode"))
    (ex / ".lode.toml").write_text('format = 1\ninbox = "Inbox.md"\n')
    (WS / "empty").mkdir()
    (WS / "empty/.lode.toml").write_text("format = 1\n")
    for path, text in (
        (".lode.toml", "format = 1\n"),
        ("Trip.md", "- [ ] Pack the kit due:2026-12-12\n"),
        ("Plans/Week.md", "# Week\n"),
        ("Their notes/.lode.toml", "format = 1\n"),
        ("Their notes/Theirs.md", "- [ ] Not this mine's\n"),
        ("Their vault/Trip.md", "- [ ] Pack the kit 📅 2026-12-12\n"),
    ):
        (WS / "nested" / path).parent.mkdir(parents=True, exist_ok=True)
        (WS / "nested" / path).write_text(text)
    (WS / "nested/Their vault/.obsidian").mkdir()
    for folder, lode_toml in (("broken", 'format = 1\ninbox = "Inbox.md\n'), ("old", 'inbox = "Inbox.md"\n')):
        (WS / folder).mkdir()
        (WS / folder / ".lode.toml").write_text(lode_toml)
    (WS / "vault/.obsidian").mkdir(parents=True)
    (WS / "vault/Trip.md").write_text("- [ ] Pack the kit 📅 2026-12-12\n")
    (WS / "plain").mkdir()
    (WS / "plain/Trip.md").write_text("- [ ] Pack the kit due:2026-12-12\n")
    (ex / "Inbox/Field Season.md").write_text(FIELD_SEASON)
    (ex / "Journal/2026-12-08.md").write_text(JOURNAL)
    (ex / "Inbox/Pasted page.md").write_text(PASTED)
    (ex / "Volcanoes/vei-scale.png").write_bytes(png(488, 200, vei_scale))
    old = ex / "Journal/2026-11-05.md"
    text = old.read_text()
    assert "scheduled:2026-11-09" in text
    old.write_text(text.replace("scheduled:2026-11-09", "scheduled:2026-12-09"))
    for path, more in APPEND.items():
        with open(ex / path, "a") as f:
            f.write(more)
    history(ex, lives, 3)
    template = WS / "fresh.git-template"
    if not template.exists():
        fresh()
    shutil.rmtree(WS / "fresh", ignore_errors=True)
    shutil.copytree(template, WS / "fresh")
    (WS / "fresh/.lode.toml").write_text("format = 1\n")
    if not LINKS.exists():
        shutil.rmtree(WS / "big", ignore_errors=True)
        history(big(), lambda path, rnd: rnd.choice(["steady", "faded", "settled", "old"]), 7)
    (WS / "big/.lode.toml").write_text("format = 1\n")
    print(ex)


if __name__ == "__main__":
    main()
