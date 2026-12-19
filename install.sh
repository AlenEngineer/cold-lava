#!/usr/bin/env bash
# Build lode and install it for this user: the app in the app launcher, the CLI on PATH.
# Run it again after pulling to update. Copies the binaries, so `cargo clean` can't break it.
set -euo pipefail

cd "$(dirname "$0")"

bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"

(cd crates/app/ui && bun install --frozen-lockfile || bun install)
(cd crates/app/ui && bun run build)
cargo build --release -p lode-app -p lode

install -Dm755 target/release/lode-app "$bin/lode-app"
install -Dm755 target/release/lode "$bin/lode"
install -Dm644 crates/app/icons/icon.png "$data/icons/hicolor/256x256/apps/lode.png"

install -Dm644 /dev/stdin "$data/applications/lode.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=lode
GenericName=Notes
Comment=Your notes as data: agenda, tasks, queries
Exec=$bin/lode-app %f
Icon=lode
Terminal=false
Categories=Office;
Keywords=tasks;todo;obsidian;markdown;agenda;
EOF

echo "Installed lode-app and lode to $bin; lode is in the app launcher."
