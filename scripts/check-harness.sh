#!/usr/bin/env bash
# Checks that harness/server.py answers the app's commands by asking the lode
# CLI, not with answers of its own (root #556): each command
# crates/app/src/main.rs gives the UI has a route in server.py's COMMANDS, and
# each route calls lode, itself or through server.py's own functions, unless it
# is on FAKED below with why. A route on FAKED that calls lode now fails too,
# so the list stays true. It reads server.py without running it: a rule copied
# inside a route that also calls lode is the design review's to see. CI runs
# it; it lists the routes still faked, or prints each problem and fails.
#
#   scripts/check-harness.sh
set -euo pipefail
cd "$(dirname "$0")/.."

python3 -I - <<'PY'
import ast
import re
import sys

# The routes server.py answers without lode, and why. One that asks lode now
# comes off the list.
FAKED = {
    "startup": "stub.js answers it with the scenario's folder; server.py never hears it",
    "pick_folder": "the system's folder picker",
    "app_settings": "the app's own settings file, which no lode command reads: the harness "
    "answers with harness/app-settings.json, which prefs.rs's test keeps to a first start",
    "save_app_settings": "the app's own settings file, kept in the server's memory",
    "open_mine_config": "opens .lode.toml in the system's editor",
    "starts_under": "no lode command yet: it refuses, through unfaked",
    "image": "no lode command reads an image as a data: URL yet, so it restates main.rs's image: "
    "the types, the 16 MB and the files lode lists",
    "open_in_obsidian": "opens Obsidian",
    "open_in_editor": "opens the system's editor",
    "open_url": "opens the browser or the mail app; it restates main.rs's web_or_mail to refuse "
    "the rest",
}

MAIN, SERVER, CHECK = "crates/app/src/main.rs", "harness/server.py", "scripts/check-harness.sh"
handler = re.search(r"generate_handler!\[(.*?)\]", open(MAIN, encoding="utf-8").read(), re.S)
if not handler:
    sys.exit(f"{MAIN} has no generate_handler![...]: this check can't find the app's commands")
commands = re.findall(r"\w+", handler.group(1))

tree = ast.parse(open(SERVER, encoding="utf-8").read())
functions = {node.name: node for node in tree.body if isinstance(node, ast.FunctionDef)}
tables = [
    node.value
    for node in tree.body
    if isinstance(node, ast.Assign)
    and isinstance(node.value, ast.Dict)
    and any(isinstance(target, ast.Name) and target.id == "COMMANDS" for target in node.targets)
]
if len(tables) != 1:
    sys.exit(f"{SERVER} has no one COMMANDS = {{...}}: this check can't find its routes")
routes = {
    key.value: value
    for key, value in zip(tables[0].keys, tables[0].values)
    if isinstance(key, ast.Constant)
}


def reaches(node):
    """The names `node` holds, with those of server.py's own functions it reaches."""
    seen, todo = set(), [node]
    while todo:
        for inner in ast.walk(todo.pop()):
            if isinstance(inner, ast.Name) and inner.id not in seen:
                seen.add(inner.id)
                if inner.id in functions:
                    todo.append(functions[inner.id])
    return seen


problems = []
for command in commands:
    if command not in routes:
        problems.append(f"{command}: the app's command has no route in {SERVER}")
asking = [route for route, value in routes.items() if "lode" in reaches(value)]
for route in routes:
    if route not in commands:
        problems.append(f"{route}: {SERVER} routes a command {MAIN} doesn't have")
    elif route in asking and route in FAKED:
        problems.append(f"{route}: {SERVER} asks lode for it now; take it off FAKED in {CHECK}")
    elif route not in asking and route not in FAKED:
        problems.append(
            f"{route}: {SERVER} answers it without lode; forward it to a lode command, or put "
            f"it on FAKED in {CHECK} with why"
        )
for route in FAKED:
    if route not in routes:
        problems.append(f"{route}: on FAKED in {CHECK}, but {SERVER} has no such route")

if problems:
    sys.exit("\n".join(problems))
print(f"{SERVER} asks lode for {len(asking)} of the app's {len(commands)} commands; it fakes:")
for route, why in FAKED.items():
    print(f"  {route}: {why}")
PY
