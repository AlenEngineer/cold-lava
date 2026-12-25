#!/usr/bin/env bash
# Checks that no global CSS rule is left behind by the markup it was for (root
# #623): every class and id named by a selector in crates/app/ui/src/style.css,
# or inside a component's :global(...), is written somewhere in the UI (a
# component's markup or script, lib/*.js, index.html) or in the HTML
# crates/engine/src/render.rs makes. Svelte warns of unused selectors itself,
# but only in a component's scoped rules. A name counts as written when it is
# in a string made only of names, or in class:name; `lv{n}` stands for lv and a
# number, `tone-${tone}` for tone- and anything. It can't see that two names
# in one selector never meet, that a tag or an attribute matches nothing, or
# that another use of the same name keeps a dead rule: the design review does.
# CI runs it; it prints each selector with a name nothing uses and fails.
#
#   scripts/check-css.sh
set -euo pipefail
cd "$(dirname "$0")/.."

python3 -I - <<'PY'
import re
import sys
from pathlib import Path

UI, RENDER = Path("crates/app/ui"), Path("crates/engine/src/render.rs")
STYLE = UI / "src/style.css"
NAME = r"[a-z_][\w-]*"
# A name, or one with a hole in it: lv{cell.lv}, tone-${tone}.
WORD = re.compile(rf"(?:{NAME})?(?:\$?\{{[^{{}}]*\}})?")


def blank(pattern, text):
    """`text` with what matches taken out, its lines kept so that line numbers hold."""
    return re.sub(pattern, lambda m: "\n" * m.group().count("\n"), text, flags=re.S)


def names_in(string):
    """The names a string of names holds, each with whether a hole follows it; none for prose."""
    words = re.sub(r"\{[^{}]*\}", lambda m: re.sub(r"\s", "", m.group()), string).split()
    if not all(WORD.fullmatch(word) for word in words):
        return []
    return [(re.split(r"\$?\{", word)[0], "{" in word) for word in words]


def selectors(css, path, only=None):
    """Each selector of `css`, as (path, line, selector); with `only`, just the parts it matches."""
    css = blank(r"/\*.*?\*/", css)
    for rule in re.finditer(r"[^{};]+(?=\{)", css):
        if rule.group().lstrip().startswith("@"):
            continue
        # A comma inside :is(...) doesn't end a selector.
        for one in re.finditer(r"(?:[^,()]|\((?:[^()]|\([^()]*\))*\))+", rule.group()):
            text = one.group()
            start = rule.start() + one.start() + len(text) - len(text.lstrip())
            text = " ".join(only.findall(text)) if only else text.strip()
            if text:
                yield path, css.count("\n", 0, start) + 1, text


exact, open_ended, found = set(), set(), []
sources = [UI / "index.html", *sorted((UI / "src").rglob("*.svelte")), *sorted((UI / "src").rglob("*.js"))]
for path in sources:
    text = path.read_text(encoding="utf-8")
    if path.suffix == ".svelte":
        style = re.search(r"<style>(.*?)</style>", text, re.S)
        if style:
            above = "\n" * text.count("\n", 0, style.start(1))
            inside = re.compile(r":global\(((?:[^()]|\([^()]*\))*)\)")
            found += selectors(above + style.group(1), path, inside)
        text = blank(r"<style>.*?</style>", text)
    text = blank(r"<!--.*?-->|/\*.*?\*/|(?<!\S)//[^\n]*", text)
    strings = [s for quote in "\"'`" for s in re.findall(f"{quote}([^{quote}\n]*){quote}", text)]
    for name, hole in (pair for string in strings for pair in names_in(string)):
        (open_ended if hole else exact).add(name)
    exact.update(re.findall(rf"\bclass:({NAME})", text))
    for obj in re.findall(r"\bclass=\{\{([^{}]*)\}\}", text):
        exact.update(re.findall(rf"({NAME})\s*:", obj))
for string in re.findall(r'class=\\"([^"\\]*)', RENDER.read_text(encoding="utf-8")):
    exact.update(string.split())
if not exact:
    sys.exit(f"no class or id in {UI}: this check can't find the markup")

in_style = list(selectors(STYLE.read_text(encoding="utf-8"), STYLE))
if not in_style:
    sys.exit(f"no selector in {STYLE}: this check can't find the rules")


def used(name):
    if name in exact:
        return True
    return any(
        stem and name.startswith(stem) and (stem.endswith("-") or name[len(stem) :].isdigit())
        for stem in open_ended
    )


dead = []
for path, line, selector in in_style + found:
    bare = re.sub(r"\[[^\]]*\]", "", selector)
    unused = [name for name in re.findall(rf"[.#]({NAME})", bare) if not used(name)]
    if unused:
        dead.append(f"{path}:{line}: {selector}: nothing uses {', '.join(unused)}")
if dead:
    sys.exit("\n".join(dead))
print(f"every class and id in the {len(in_style) + len(found)} global selectors is used in the UI")
PY
