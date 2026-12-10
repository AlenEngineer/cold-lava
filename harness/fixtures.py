"""Test-only: a copy of example-workspace with the design's sample tasks, a note to render with
a table and an image, a note of pasted HTML, a task that repeats by a rule the engine can't
follow, a day planned by the hour (9 December), an inbox at Inbox.md, and an empty folder.

Run from anywhere; writes harness/ws/{example-workspace,empty}.
"""

import shutil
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

- [ ] Book the flight to [[Kīlauea]] #trip ⏫ 📅 2026-12-09
- [ ] Pack the gas masks #trip 📅 2026-12-12
- [ ] Renew the travel insurance #admin ⏫ 📅 2026-12-05
- [ ] Email the observatory about access to the lava lake viewpoint, and ask whether the Crater Rim Drive closure is still in place after the summit collapse #trip 📅 2026-12-09
- [ ] Plan a week at [[Yellowstone]] #trip 🔽 📅 2027-03-01

## Doing

- [/] Read up on [[Pāhoehoe]] and [[ʻAʻā]] #reading 📅 2026-12-11

## Done

- [x] Renew the park permit #admin ✅ 2026-12-02
- [-] Buy a second tripod ❌ 2026-12-01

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

- [ ] Finish the [[Katia and Maurice Krafft]] film notes #reading 🔽 📅 2026-12-15
- [x] Sketch the [[Subduction Zone]] diagram #diagram ✅ 2026-12-07
- [ ] Draft the VEI comparison table for the talk [talk:: school visit] 🔼 📅 2026-12-14
    - [ ] Pick three eruptions per step
    - [x] Check [[Krakatoa]] numbers ✅ 2026-12-08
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
    "People/Pliny the Younger.md": "\n## Reading\n\n- [/] Read both letters to Tacitus #reading\n- [x] Find a translation ✅ 2026-11-28\n",
    "Volcanoes/Eyjafjallajökull.md": "\n- [ ] Add photos of the 2010 ash plume\n- [ ] Check the ash advisory 🔁 every fortnight on Monday 📅 2026-12-14\n",
    "Volcanoes/Krakatoa.md": "\n## To check\n\n- [ ] Read the Royal Society report on [[Krakatoa]] #source 🔼 📅 2026-11-20\n",
    "Volcanoes/Mount Fuji.md": "\n## Next\n\n- [ ] Compare [[Mount Fuji]] with [[Mount St. Helens]] before and after 1980 #reading 📅 2027-01-08\n",
    "Concepts/Subduction Zone.md": "\n- [x] Draw the cross-section #diagram ✅ 2026-12-07\n",
    "Journal/2026-12-09.md": """
## Plan

- [ ] Call the assay office about the sample fees ⏳ 2026-12-09 [time:: 08:00]
- [ ] Log the weather 🔁 every day ⏳ 2026-12-09 [time:: 09:00, 21:00]
- [ ] Sort the sample bags ⏳ 2026-12-09 [time:: 10:30-12:00]
- [ ] Video call with the assay lab ⏳ 2026-12-09 [time:: 13:00-14:00]
- [ ] Load the truck ⏳ 2026-12-09 [time:: 13:30-14:30]
- [ ] Buy fuel for the camp stove 🆔 fuel ⏳ 2026-12-09
- [ ] Test the camp stove ⛔ fuel ⏳ 2026-12-09 [time:: 16:00-16:30]
- [ ] Draft the claim application ⏳ 2026-12-09 📅 2026-12-11
- [ ] Book the motel in Virginia City 🛫 2026-12-12 📅 2026-12-14
""",
}


def main():
    shutil.rmtree(WS, ignore_errors=True)
    ex = WS / "example-workspace"
    shutil.copytree(REPO / "example-workspace", ex)
    (ex / ".lode.toml").write_text('inbox = "Inbox.md"\n')
    (WS / "empty").mkdir()
    (ex / "Inbox/Field Season.md").write_text(FIELD_SEASON)
    (ex / "Journal/2026-12-08.md").write_text(JOURNAL)
    (ex / "Inbox/Pasted page.md").write_text(PASTED)
    (ex / "Volcanoes/vei-scale.png").write_bytes(png(488, 200, vei_scale))
    old = ex / "Journal/2026-11-05.md"
    text = old.read_text()
    assert "⏳ 2026-11-09" in text
    old.write_text(text.replace("⏳ 2026-11-09", "⏳ 2026-12-09"))
    for path, more in APPEND.items():
        with open(ex / path, "a") as f:
            f.write(more)
    print(ex)


if __name__ == "__main__":
    main()
