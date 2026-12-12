#!/bin/sh
# Install the steamcompat binary, desktop entry, and icon under ~/.local.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
PREFIX=${PREFIX:-"$HOME/.local"}

install -Dm755 "$ROOT/steamcompat" "$PREFIX/bin/steamcompat"
install -Dm644 "$ROOT/io.github.preciziei.Steamcompat.desktop" \
  "$PREFIX/share/applications/io.github.preciziei.Steamcompat.desktop"
install -Dm644 "$ROOT/io.github.preciziei.Steamcompat.svg" \
  "$PREFIX/share/icons/hicolor/scalable/apps/io.github.preciziei.Steamcompat.svg"

printf 'Installed steamcompat into %s\n' "$PREFIX"
printf 'Open steamcompat from the app grid, or run: steamcompat gui\n'
