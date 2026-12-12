#!/bin/sh
# Install the prefixvault binary, desktop entry, and icon under ~/.local.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
PREFIX=${PREFIX:-"$HOME/.local"}

install -Dm755 "$ROOT/prefixvault" "$PREFIX/bin/prefixvault"
install -Dm644 "$ROOT/io.github.preciziei.PrefixVault.desktop" \
  "$PREFIX/share/applications/io.github.preciziei.PrefixVault.desktop"
install -Dm644 "$ROOT/io.github.preciziei.PrefixVault.svg" \
  "$PREFIX/share/icons/hicolor/scalable/apps/io.github.preciziei.PrefixVault.svg"

printf 'Installed PrefixVault into %s\n' "$PREFIX"
printf 'Open PrefixVault from the app grid, or run: prefixvault gui\n'
