#!/usr/bin/env bash
# Fetch the pinned Tasks plugin release into the cache and install its packages, without
# running their install scripts. Prints the source folder. Does nothing when it is there.
set -euo pipefail

TAG=8.7.0
CACHE="${LODE_ORACLE_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/lode-tasks-oracle}"
SRC="$CACHE/obsidian-tasks-$TAG"

if [[ ! -f "$SRC/.lode-ready" ]]; then
    rm -rf "$SRC"
    mkdir -p "$SRC"
    curl -fsSL "https://codeload.github.com/obsidian-tasks-group/obsidian-tasks/tar.gz/refs/tags/$TAG" |
        tar -xz -C "$SRC" --strip-components=1
    (cd "$SRC" && bun install --ignore-scripts >&2)
    # The `obsidian` package holds only types: its imports resolve to the mock Tasks' tests use.
    printf '%s' '{"extends":"./tsconfig.json","compilerOptions":{"paths":{"obsidian":["./tests/__mocks__/obsidian.ts"],"*":["./src/*"]}}}' \
        >"$SRC/lode-tsconfig.json"
    touch "$SRC/.lode-ready"
fi
echo "$SRC"
