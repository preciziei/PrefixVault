#!/usr/bin/env bash
# Set the next PrefixVault version. You commit and push from GitHub Desktop.
# After that, this script creates vX.Y.Z and pushes the tag.
# The tag publishes the GitHub release (Flatpak and Linux tarball) and updates Homebrew.
#
# Usage, from the PrefixVault repo:
#   bash scripts/release.sh

set -eu
set -o pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

read_version() {
  sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1
}

current=$(read_version)
if [ -z "$current" ]; then
  printf 'version is missing from Cargo.toml\n' >&2
  exit 1
fi

printf 'Current version is %s\n' "$current"
printf 'New version: '
read -r version
version=${version#v}
version=${version%"${version##*[![:space:]]}"}
version=${version#"${version%%[![:space:]]*}"}

if ! printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  printf 'Enter a version like 1.2.0\n' >&2
  exit 1
fi

if [ "$version" != "$current" ]; then
  tmp=$(mktemp)
  updated=0
  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$updated" -eq 0 ] && [ "$line" = "version = \"${current}\"" ]; then
      printf 'version = "%s"\n' "$version"
      updated=1
    else
      printf '%s\n' "$line"
    fi
  done <Cargo.toml >"$tmp"
  mv "$tmp" Cargo.toml
  if [ "$(read_version)" != "$version" ]; then
    printf 'Could not update version in Cargo.toml\n' >&2
    exit 1
  fi
  printf 'Updated Cargo.toml to %s.\n' "$version"
else
  printf 'Cargo.toml is already %s.\n' "$version"
fi

printf '\nCommit and push from GitHub Desktop, then press Enter to tag v%s.\n' "$version"
read -r _

while true; do
  if ! git diff --quiet -- Cargo.toml || ! git diff --cached --quiet -- Cargo.toml; then
    printf 'The version edit is still uncommitted. Commit and push it from GitHub Desktop, then press Enter.\n'
    read -r _
    continue
  fi
  head_version=$(git show HEAD:Cargo.toml | sed -n 's/^version = "\([^"]*\)"/\1/p' | head -n 1)
  if [ "$head_version" != "$version" ]; then
    printf 'The latest commit is still %s. Commit %s from GitHub Desktop, then press Enter.\n' "$head_version" "$version"
    read -r _
    continue
  fi
  if ! git rev-parse --abbrev-ref --symbolic-full-name '@{u}' >/dev/null 2>&1; then
    printf 'This branch does not track a remote. Push it from GitHub Desktop, then press Enter.\n'
    read -r _
    continue
  fi
  if ! git merge-base --is-ancestor HEAD '@{u}'; then
    printf 'Push the commit from GitHub Desktop, then press Enter.\n'
    read -r _
    continue
  fi
  break
done

tag="v${version}"
if git rev-parse -q --verify "refs/tags/${tag}" >/dev/null; then
  if [ "$(git rev-parse "$tag")" != "$(git rev-parse HEAD)" ]; then
    printf '%s already points at a different commit.\n' "$tag" >&2
    exit 1
  fi
else
  git tag "$tag"
  printf 'Created %s.\n' "$tag"
fi

git push origin "$tag"
printf 'Pushed %s. The tag publishes the GitHub release and updates Homebrew.\n' "$tag"
