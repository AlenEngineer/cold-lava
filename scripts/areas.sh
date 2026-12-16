#!/usr/bin/env bash
# Names the areas a change falls in: reads paths, one per line, and prints the
# area: label of each area in scripts/labels.sh, the one list, that a path
# matches, in that list's order. A change can fall in two areas, or none.
# The areas workflow labels each PR with what it prints; a commit's scope and
# a branch's topic are one of these names (CONTRIBUTING.md, "Areas and
# scopes").
#
#   git diff --name-only origin/main... | scripts/areas.sh
#
# A pattern matches as bash's [[ == ]] does: * matches any characters, / too.
# It reads the paths as text and never opens them, so it is safe to run on the
# file list of a PR whose code isn't trusted.
set -euo pipefail
cd "$(dirname "$0")/.."

mapfile -t paths

while IFS='|' read -r name _ _ _ patterns; do
    [[ $name == area:* ]] || continue
    read -ra globs <<<"$patterns"
    for pattern in "${globs[@]}"; do
        for path in "${paths[@]}"; do
            # shellcheck disable=SC2053 # the pattern is meant to match as a glob
            if [[ $path == $pattern ]]; then
                echo "$name"
                continue 3
            fi
        done
    done
done <scripts/labels.sh
