#!/usr/bin/env bash
# Smoke test for steamcompat. Compatible with bash 3.2 (macOS /bin/bash).
# No associative arrays, mapfile, or ${var,,}.

set -eu
set -o pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=""
ERR=""
EC=0
LAST_CMD=""
HAVE_PYTHON3=0

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  if [ -n "${LAST_CMD:-}" ]; then
    printf 'command: %s\n' "$LAST_CMD" >&2
  fi
  if [ -n "${OUT:-}" ] && [ -f "$OUT" ]; then
    printf '%s\n' '--- stdout (tail) ---' >&2
    tail -n 60 "$OUT" >&2 || true
  fi
  if [ -n "${ERR:-}" ] && [ -f "$ERR" ]; then
    printf '%s\n' '--- stderr (tail) ---' >&2
    tail -n 60 "$ERR" >&2 || true
  fi
  exit 1
}

if command -v python3 >/dev/null 2>&1; then
  HAVE_PYTHON3=1
fi

TMP=$(mktemp -d "${TMPDIR:-/tmp}/steamcompat-smoke.XXXXXX") || fail "mktemp failed"
TMP=$(cd "$TMP" && pwd -P)
trap 'rm -rf "$TMP"' EXIT

HOME="$TMP/home"
XDG_CACHE_HOME="$TMP/xdg-cache"
export HOME XDG_CACHE_HOME
unset STEAMCOMPAT_DIR || true
unset CDPATH || true
mkdir -p "$HOME" "$XDG_CACHE_HOME"

OUT="$TMP/stdout"
ERR="$TMP/stderr"
: >"$OUT"
: >"$ERR"

write_name() {
  printf '"name" "%s"\n' "$2" >"$1"
}

invoke() {
  LAST_CMD="bash $(printf '%q' "$ROOT/steamcompat") --offline"
  local arg
  for arg in "$@"; do
    LAST_CMD="$LAST_CMD $(printf '%q' "$arg")"
  done
  set +e
  bash "$ROOT/steamcompat" --offline "$@" >"$OUT" 2>"$ERR"
  EC=$?
  set -e
}

expect_ok() {
  local desc="$1"
  shift
  invoke "$@"
  if [ "$EC" -ne 0 ]; then
    fail "$desc (exit $EC)"
  fi
}

expect_fail() {
  local desc="$1"
  shift
  invoke "$@"
  if [ "$EC" -eq 0 ]; then
    fail "$desc (expected non-zero exit)"
  fi
}

json_first() {
  awk '
    {
      s = $0
      gsub(/[[:space:]]/, "", s)
      if (length(s) > 0) {
        printf "%s", substr(s, 1, 1)
        exit
      }
    }
  ' "$1"
}

# A library path header is a non-row line that contains the library root
# (libraryfolders "path", or the compatdata directory under it).
assert_library_header() {
  local root="$1"
  local label="$2"
  if ! awk -v root="$root" '
    BEGIN { found = 0 }
    {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      if (line ~ /^[0-9]+([^0-9]|$)/) next
      if (index($0, root) > 0) found = 1
    }
    END { exit found ? 0 : 1 }
  ' "$OUT"
  then
    fail "assertion 1: list missing library path header for $label"
  fi
}

assert_row() {
  local id="$1"
  local text="$2"
  local label="$3"
  if ! awk -v id="$id" -v text="$text" '
    BEGIN { found = 0 }
    {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      if (match(line, /^[0-9]+/)) {
        num = substr(line, RSTART, RLENGTH)
        rest = substr(line, RSTART + RLENGTH, 1)
        if ((rest == "" || rest !~ /[0-9]/) && num == id && index($0, text) > 0)
          found = 1
      }
    }
    END { exit found ? 0 : 1 }
  ' "$OUT"
  then
    fail "$label"
  fi
}

row_has_id() {
  awk -v id="$1" '
    BEGIN { found = 0 }
    {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      if (match(line, /^[0-9]+/)) {
        num = substr(line, RSTART, RLENGTH)
        rest = substr(line, RSTART + RLENGTH, 1)
        if ((rest == "" || rest !~ /[0-9]/) && num == id) found = 1
      }
    }
    END { exit found ? 0 : 1 }
  ' "$OUT"
}

# --- fake Steam tree -------------------------------------------------------

STEAM="$HOME/.local/share/Steam"
MAIN_COMPAT="$STEAM/steamapps/compatdata"
EXTRA="$TMP/extra-library"
EXTRA_COMPAT="$EXTRA/steamapps/compatdata"

mkdir -p "$MAIN_COMPAT/12345/pfx"
printf 'save\n' >"$MAIN_COMPAT/12345/pfx/file.txt"
mkdir -p "$MAIN_COMPAT/0"
mkdir -p "$MAIN_COMPAT/2200000001"
mkdir -p "$MAIN_COMPAT/424242"
mkdir -p "$MAIN_COMPAT/77"

write_name "$STEAM/steamapps/appmanifest_12345.acf" "Test Game"
write_name "$STEAM/steamapps/appmanifest_55.acf" "Lives Elsewhere"

# Unsigned 2200000001 as signed int32 is -2094967295.
# Little-endian bytes 0x01 0x56 0x21 0x83.
# Layout: object "shortcuts" / object "0" / int "appid" / string "AppName" / end / end.
printf '\000shortcuts\000\0000\000\002appid\000\001\126\041\203\001AppName\000Shortcut Game\000\010\010' \
  >"$STEAM/steamapps/shortcuts.vdf"

mkdir -p "$EXTRA_COMPAT/55"
mkdir -p "$EXTRA_COMPAT/77"
mkdir -p "$EXTRA_COMPAT/88"
write_name "$EXTRA/steamapps/appmanifest_88.acf" "Extra Game"

cat >"$STEAM/steamapps/libraryfolders.vdf" <<EOF
"libraryfolders"
{
  "0"
  {
    "path" "$STEAM"
  }
  "1"
  {
    "path" "$EXTRA"
  }
}
EOF

if [ ! -s "$STEAM/steamapps/shortcuts.vdf" ]; then
  fail "fixture: shortcuts.vdf is empty"
fi
if ! tr -d '\000' <"$STEAM/steamapps/shortcuts.vdf" | grep -F -q 'Shortcut Game'; then
  fail "fixture: shortcuts.vdf missing AppName"
fi

# --- 1. list ----------------------------------------------------------------

expect_ok "assertion 1: list" list
assert_library_header "$STEAM" "main library"
assert_library_header "$EXTRA" "extra library"
assert_row "12345" "Test Game" "assertion 1: list row 12345 missing Test Game"
assert_row "0" "Steam Shared Prefix" "assertion 1: App ID 0 row missing Steam Shared Prefix"
assert_row "2200000001" "Shortcut Game" "assertion 1: list row 2200000001 missing Shortcut Game"
assert_row "424242" "Unknown App" "assertion 1: list row 424242 missing Unknown App"
assert_row "88" "Extra Game" "assertion 1: list row 88 missing Extra Game"
if grep -F "Non-Steam Shortcut" "$OUT" >/dev/null; then
  fail "assertion 1: list used fallback Non-Steam Shortcut instead of Shortcut Game"
fi

# --- 2. orphans -------------------------------------------------------------

expect_ok "assertion 2: orphans" orphans
if row_has_id "55"; then
  fail "assertion 2: orphans listed 55"
fi
if row_has_id "12345"; then
  fail "assertion 2: orphans listed 12345"
fi
if row_has_id "0"; then
  fail "assertion 2: orphans listed 0"
fi
if row_has_id "2200000001"; then
  fail "assertion 2: orphans listed 2200000001"
fi
if ! row_has_id "424242"; then
  fail "assertion 2: orphans did not list 424242"
fi

# --- 3. path ----------------------------------------------------------------

expect_ok "assertion 3: path 12345" path 12345
want=$(cd "$MAIN_COMPAT" && pwd -P)/12345
printf '%s\n' "$want" >"$TMP/path-expected"
if ! cmp -s "$TMP/path-expected" "$OUT"; then
  fail "assertion 3: path 12345 was not exactly $want"
fi

expect_fail "assertion 3: path 77 should be ambiguous" path 77
if ! grep -F "ambiguous query" "$ERR" >/dev/null; then
  fail "assertion 3: path 77 stderr missing \"ambiguous query\""
fi
main77=$(cd "$MAIN_COMPAT/77" && pwd -P)
extra77=$(cd "$EXTRA_COMPAT/77" && pwd -P)
if ! grep -F "$main77" "$ERR" >/dev/null; then
  fail "assertion 3: path 77 stderr missing main prefix $main77"
fi
if ! grep -F "$extra77" "$ERR" >/dev/null; then
  fail "assertion 3: path 77 stderr missing extra prefix $extra77"
fi

# --- 8. list --json ---------------------------------------------------------

expect_ok "assertion 8: list --json" list --json
first=$(json_first "$OUT")
if [ "$first" != "[" ]; then
  fail "assertion 8: list --json did not start with [ (got ${first:-empty})"
fi
if [ "$HAVE_PYTHON3" -eq 0 ]; then
  printf 'skip: python3 not found; not parsing list --json\n' >&2
else
  set +e
  python3 -c '
import json, sys
with open(sys.argv[1], "r") as fh:
    data = json.load(fh)
if not isinstance(data, list):
    sys.exit("top-level JSON is not an array")

def walk(node):
    if isinstance(node, dict):
        yield node
        for value in node.values():
            for item in walk(value):
                yield item
    elif isinstance(node, list):
        for value in node:
            for item in walk(value):
                yield item

for obj in walk(data):
    path = obj.get("path")
    if (obj.get("appid") == "12345" and obj.get("name") == "Test Game"
            and isinstance(path, str) and path.endswith("/12345")):
        sys.exit(0)
sys.exit("no object with appid \"12345\", name \"Test Game\", and path ending in /12345")
' "$OUT" >"$TMP/py.out" 2>"$TMP/py.err"
  py_ec=$?
  set -e
  if [ "$py_ec" -ne 0 ]; then
    msg=$(cat "$TMP/py.err" "$TMP/py.out")
    fail "assertion 8: list --json: $msg"
  fi
fi

expect_ok "assertion 8: list --sizes --json" list --sizes --json
first=$(json_first "$OUT")
if [ "$first" != "[" ]; then
  fail "assertion 8: list --sizes --json did not start with [ (got ${first:-empty})"
fi
if [ "$HAVE_PYTHON3" -eq 0 ]; then
  printf 'skip: python3 not found; not parsing list --sizes --json\n' >&2
else
  set +e
  python3 -c '
import json, sys
with open(sys.argv[1], "r") as fh:
    data = json.load(fh)
if not isinstance(data, list):
    sys.exit("top-level JSON is not an array")

def walk(node):
    if isinstance(node, dict):
        yield node
        for value in node.values():
            for item in walk(value):
                yield item
    elif isinstance(node, list):
        for value in node:
            for item in walk(value):
                yield item

for obj in walk(data):
    path = obj.get("path")
    if (obj.get("appid") == "12345" and obj.get("name") == "Test Game"
            and isinstance(path, str) and path.endswith("/12345")):
        kb = obj.get("kb")
        if isinstance(kb, bool) or not isinstance(kb, int):
            sys.exit("kb is not an integer: %r" % (kb,))
        sys.exit(0)
sys.exit("no object with appid \"12345\", name \"Test Game\", and path ending in /12345")
' "$OUT" >"$TMP/py.out" 2>"$TMP/py.err"
  py_ec=$?
  set -e
  if [ "$py_ec" -ne 0 ]; then
    msg=$(cat "$TMP/py.err" "$TMP/py.out")
    fail "assertion 8: list --sizes --json: $msg"
  fi
fi

# --- 9. doctor --json -------------------------------------------------------

invoke doctor --json
first=$(json_first "$OUT")
if [ "$first" != "{" ]; then
  fail "assertion 9: doctor --json did not start with { (got ${first:-empty}, exit $EC)"
fi
if [ "$HAVE_PYTHON3" -eq 0 ]; then
  printf 'skip: python3 not found; not parsing doctor --json\n' >&2
else
  set +e
  python3 -c '
import json, sys
with open(sys.argv[1], "r") as fh:
    data = json.load(fh)
if not isinstance(data, dict):
    sys.exit("top-level JSON is not an object")
if data.get("version") != "1.0.1":
    sys.exit("version is not \"1.0.1\": %r" % (data.get("version"),))
if data.get("offline") is not True:
    sys.exit("offline is not true: %r" % (data.get("offline"),))
if not isinstance(data.get("libraries"), list):
    sys.exit("libraries is not an array: %r" % (data.get("libraries"),))
' "$OUT" >"$TMP/py.out" 2>"$TMP/py.err"
  py_ec=$?
  set -e
  if [ "$py_ec" -ne 0 ]; then
    msg=$(cat "$TMP/py.err" "$TMP/py.out")
    fail "assertion 9: doctor --json: $msg"
  fi
fi

# --- 10. --json on an unsupported command ----------------------------------

expect_fail "assertion 10: path --json should exit non-zero" path --json 12345

# --- single-library list ----------------------------------------------------

SINGLE="$TMP/single-library/steamapps"
mkdir -p "$SINGLE/compatdata/12345"
write_name "$SINGLE/appmanifest_12345.acf" "Test Game"
expect_ok "single-library list" --dir "$SINGLE/compatdata" list
if ! grep -q '^APP ID' "$OUT"; then
  fail "single-library list missing a header line starting with APP ID"
fi
if ! grep -F -q 'Test Game' "$OUT"; then
  fail "single-library list missing Test Game"
fi

# --- 4. link ----------------------------------------------------------------

expect_ok "assertion 4: link" link
link_test="$STEAM/steamapps/compatdata_named/Test Game"
if [ ! -L "$link_test" ]; then
  fail "assertion 4: compatdata_named/Test Game is not a symlink"
fi
got=$(cd "$link_test" && pwd -P) || fail "assertion 4: cannot resolve Test Game symlink"
want=$(cd "$MAIN_COMPAT/12345" && pwd -P)
if [ "$got" != "$want" ]; then
  fail "assertion 4: Test Game symlink points at $got, expected $want"
fi

# Regular file occupying the sanitized name is left in place.
FILE_LIB="$TMP/link-file/steamapps"
mkdir -p "$FILE_LIB/compatdata/12345" "$FILE_LIB/compatdata_named"
write_name "$FILE_LIB/appmanifest_12345.acf" "Test Game"
printf 'regular-file-kept\n' >"$FILE_LIB/compatdata_named/Test Game"
expect_ok "assertion 4: link leaves a regular file" --dir "$FILE_LIB/compatdata" link
if [ -L "$FILE_LIB/compatdata_named/Test Game" ] || [ ! -f "$FILE_LIB/compatdata_named/Test Game" ]; then
  fail "assertion 4: regular file at the sanitized name was not left in place"
fi
if ! grep -F -q 'regular-file-kept' "$FILE_LIB/compatdata_named/Test Game"; then
  fail "assertion 4: regular file contents changed"
fi

# Symlink that points outside compatdata is left in place.
OUT_LIB="$TMP/link-outside/steamapps"
OUTSIDE="$TMP/outside-target"
mkdir -p "$OUT_LIB/compatdata/12345" "$OUT_LIB/compatdata_named" "$OUTSIDE"
write_name "$OUT_LIB/appmanifest_12345.acf" "Test Game"
ln -s "$OUTSIDE" "$OUT_LIB/compatdata_named/Test Game"
expect_ok "assertion 4: link leaves an outside symlink" --dir "$OUT_LIB/compatdata" link
if [ ! -L "$OUT_LIB/compatdata_named/Test Game" ]; then
  fail "assertion 4: outside symlink was removed"
fi
outside_target=$(readlink "$OUT_LIB/compatdata_named/Test Game") || fail "assertion 4: outside symlink is unreadable"
if [ "$outside_target" != "$OUTSIDE" ]; then
  fail "assertion 4: outside symlink was replaced (now $outside_target)"
fi

# Managed symlink pointing at a numeric prefix inside compatdata is replaced.
MAN_LIB="$TMP/link-managed/steamapps"
mkdir -p "$MAN_LIB/compatdata/12345" "$MAN_LIB/compatdata/999" "$MAN_LIB/compatdata_named"
write_name "$MAN_LIB/appmanifest_12345.acf" "Test Game"
man_compat=$(cd "$MAN_LIB/compatdata" && pwd -P)
ln -s "$man_compat/999" "$MAN_LIB/compatdata_named/Test Game"
expect_ok "assertion 4: link replaces a managed symlink" --dir "$man_compat" link
if [ ! -L "$MAN_LIB/compatdata_named/Test Game" ]; then
  fail "assertion 4: managed symlink was not replaced with a symlink"
fi
got=$(cd "$MAN_LIB/compatdata_named/Test Game" && pwd -P) || fail "assertion 4: cannot resolve replaced symlink"
want=$(cd "$man_compat/12345" && pwd -P)
if [ "$got" != "$want" ]; then
  fail "assertion 4: managed symlink points at $got, expected $want"
fi

# --- 5. backup --------------------------------------------------------------

mkdir -p "$TMP/backups"
expect_ok "assertion 5: backup" backup 12345 "$TMP/backups"
archive=$(cat "$OUT")
case "$archive" in
  *.tar.gz) ;;
  *) fail "assertion 5: backup stdout is not a .tar.gz path" ;;
esac
if [ ! -f "$archive" ]; then
  fail "assertion 5: backup did not create $archive"
fi
if ! tar -tzf "$archive" | grep -q '^12345'; then
  tar -tzf "$archive" >"$OUT" || true
  fail "assertion 5: backup listing has no path starting with 12345"
fi

expect_fail "assertion 5: backup inside the prefix should fail" backup 12345 "$MAIN_COMPAT/12345/inside.tar.gz"
if ! grep -F "inside the prefix" "$ERR" >/dev/null; then
  fail "assertion 5: backup stderr missing \"inside the prefix\""
fi

# --- 6. remove --------------------------------------------------------------

# Prefix directory that is itself a symlink: refuse, and do not delete the target.
SYM_TARGET="$TMP/remove-symlink-target"
SYM_LIB="$TMP/remove-symlink/steamapps"
mkdir -p "$SYM_TARGET" "$SYM_LIB/compatdata"
printf 'keep-target\n' >"$SYM_TARGET/marker"
ln -s "$SYM_TARGET" "$SYM_LIB/compatdata/321"
expect_fail "assertion 6: remove of a symlinked prefix should fail" --dir "$SYM_LIB/compatdata" --yes remove 321
if ! grep -F "symlink" "$ERR" >/dev/null; then
  fail "assertion 6: remove symlink stderr missing \"symlink\""
fi
if [ ! -f "$SYM_TARGET/marker" ]; then
  fail "assertion 6: remove deleted the symlink target"
fi
if [ ! -L "$SYM_LIB/compatdata/321" ]; then
  fail "assertion 6: remove deleted the prefix symlink"
fi

# Non-interactive remove without --yes exits non-zero and keeps the prefix.
NOYES="$TMP/remove-noyes/steamapps"
mkdir -p "$NOYES/compatdata/321/pfx"
printf 'still-here\n' >"$NOYES/compatdata/321/pfx/file.txt"
LAST_CMD="bash $(printf '%q' "$ROOT/steamcompat") --offline --dir $(printf '%q' "$NOYES/compatdata") remove 321 </dev/null"
set +e
bash "$ROOT/steamcompat" --offline --dir "$NOYES/compatdata" remove 321 </dev/null >"$OUT" 2>"$ERR"
EC=$?
set -e
if [ "$EC" -eq 0 ]; then
  fail "assertion 6: remove without --yes exited 0"
fi
if [ ! -d "$NOYES/compatdata/321" ]; then
  fail "assertion 6: remove without --yes deleted the prefix"
fi

# remove --yes deletes the prefix and its managed symlink.
YES_LIB="$TMP/remove-yes/steamapps"
mkdir -p "$YES_LIB/compatdata/321/pfx" "$YES_LIB/compatdata_named"
printf 'gone\n' >"$YES_LIB/compatdata/321/pfx/file.txt"
write_name "$YES_LIB/appmanifest_321.acf" "Test Game"
yes_compat=$(cd "$YES_LIB/compatdata" && pwd -P)
ln -s "$yes_compat/321" "$YES_LIB/compatdata_named/Test Game"
expect_ok "assertion 6: remove --yes" --dir "$yes_compat" --yes remove 321
if [ -e "$YES_LIB/compatdata/321" ] || [ -L "$YES_LIB/compatdata/321" ]; then
  fail "assertion 6: remove --yes left the prefix in place"
fi
if [ -e "$YES_LIB/compatdata_named/Test Game" ] || [ -L "$YES_LIB/compatdata_named/Test Game" ]; then
  fail "assertion 6: remove --yes left the managed symlink in place"
fi

# --- 7. prune ---------------------------------------------------------------

PRUNE_LIB="$TMP/prune/steamapps"
mkdir -p "$PRUNE_LIB/compatdata/12345" "$PRUNE_LIB/compatdata_named"
write_name "$PRUNE_LIB/appmanifest_12345.acf" "Test Game"
prune_compat=$(cd "$PRUNE_LIB/compatdata" && pwd -P)
ln -s "$prune_compat/12345" "$PRUNE_LIB/compatdata_named/Test Game"
ln -s "$prune_compat/99999" "$PRUNE_LIB/compatdata_named/Stale"
printf 'keep-plain\n' >"$PRUNE_LIB/compatdata_named/plain.txt"
stale="$PRUNE_LIB/compatdata_named/Stale"
expect_ok "assertion 7: prune" --dir "$prune_compat" prune
if ! grep -F "$stale" "$OUT" >/dev/null; then
  fail "assertion 7: prune did not print the removed symlink path"
fi
if [ -L "$stale" ] || [ -e "$stale" ]; then
  fail "assertion 7: stale managed symlink still exists"
fi
if [ ! -L "$PRUNE_LIB/compatdata_named/Test Game" ]; then
  fail "assertion 7: prune removed the live sanitized symlink"
fi
got=$(cd "$PRUNE_LIB/compatdata_named/Test Game" && pwd -P) || fail "assertion 7: cannot resolve kept symlink"
want=$(cd "$prune_compat/12345" && pwd -P)
if [ "$got" != "$want" ]; then
  fail "assertion 7: kept symlink points at $got, expected $want"
fi
if [ ! -f "$PRUNE_LIB/compatdata_named/plain.txt" ] || [ -L "$PRUNE_LIB/compatdata_named/plain.txt" ]; then
  fail "assertion 7: prune did not keep the regular file"
fi
if ! grep -F -q 'keep-plain' "$PRUNE_LIB/compatdata_named/plain.txt"; then
  fail "assertion 7: regular file contents changed"
fi

printf 'ok\n'
