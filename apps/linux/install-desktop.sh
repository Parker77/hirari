#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN_SRC="$REPO_ROOT/target/release/hirari"
BIN_DST="${XDG_BIN_HOME:-$HOME/.local/bin}/hirari"
APP_DST="${XDG_DATA_HOME:-$HOME/.local/share}/applications/org.hirari.Browser.desktop"
ICON_DST="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps/org.hirari.Browser.svg"

if [[ ! -x "$BIN_SRC" ]]; then
  echo "Release binary not found at $BIN_SRC"
  echo "Build it first with: cargo build --release -p hirari-linux"
  exit 1
fi

install -Dm755 "$BIN_SRC" "$BIN_DST"
install -Dm644 "$REPO_ROOT/apps/linux/assets/org.hirari.Browser.desktop" "$APP_DST"
install -Dm644 "$REPO_ROOT/apps/windows/assets/hirari-logo.svg" "$ICON_DST"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$(dirname "$APP_DST")" || true
fi

echo "Installed Hirari to $BIN_DST"
echo "Launcher installed to $APP_DST"
