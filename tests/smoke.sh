#!/usr/bin/env bash
# Smoke test for prefixvault. Compatible with bash 3.2 (macOS /bin/bash).
# No associative arrays, mapfile, or ${var,,}.

set -eu
set -o pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
if [ -z "${PREFIXVAULT_BIN:-}" ]; then
  if [ -x "$ROOT/target/debug/prefixvault" ]; then
    PREFIXVAULT_BIN="$ROOT/target/debug/prefixvault"
  else
    printf 'PREFIXVAULT_BIN is not set\n' >&2
    exit 1
  fi
fi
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

TMP=$(mktemp -d "${TMPDIR:-/tmp}/prefixvault-smoke.XXXXXX") || fail "mktemp failed"
TMP=$(cd "$TMP" && pwd -P)
API_PID=""
cleanup() {
  if [ -n "${API_PID:-}" ]; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

HOME="$TMP/home"
XDG_CACHE_HOME="$TMP/xdg-cache"
export HOME XDG_CACHE_HOME
unset PREFIXVAULT_DIR || true
unset STEAMCOMPAT_DIR || true
unset PREFIXVAULT_HYPERLINKS || true
unset STEAMCOMPAT_HYPERLINKS || true
unset PREFIXVAULT_API_URL || true
unset STEAMCOMPAT_API_URL || true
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
  LAST_CMD="$(printf '%q' "$PREFIXVAULT_BIN") --offline"
  local arg
  for arg in "$@"; do
    LAST_CMD="$LAST_CMD $(printf '%q' "$arg")"
  done
  set +e
  "$PREFIXVAULT_BIN" --offline "$@" >"$OUT" 2>"$ERR"
  EC=$?
  set -e
}

invoke_online() {
  LAST_CMD="$(printf '%q' "$PREFIXVAULT_BIN")"
  local arg
  for arg in "$@"; do
    LAST_CMD="$LAST_CMD $(printf '%q' "$arg")"
  done
  set +e
  "$PREFIXVAULT_BIN" "$@" >"$OUT" 2>"$ERR"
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

# Column n is 1-based after splitting a row on " | ".
assert_field() {
  local id="$1" n="$2" want="$3" label="$4"
  if ! awk -v id="$id" -v n="$n" -v want="$want" '
    BEGIN { found = 0 }
    {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      if (match(line, /^[0-9]+/)) {
        num = substr(line, RSTART, RLENGTH)
        rest = substr(line, RSTART + RLENGTH, 1)
        if ((rest == "" || rest !~ /[0-9]/) && num == id) {
          found = 1
          split($0, f, / \| /)
          gsub(/^[[:space:]]+|[[:space:]]+$/, "", f[n])
          if (f[n] != want) exit 1
          exit 0
        }
      }
    }
    END { if (!found) exit 1 }
  ' "$OUT"
  then
    fail "$label"
  fi
}

# --- fake Steam tree -------------------------------------------------------

STEAM="$HOME/.local/share/Steam"
MAIN_COMPAT="$STEAM/steamapps/compatdata"
EXTRA="$TMP/extra-library"
EXTRA_COMPAT="$EXTRA/steamapps/compatdata"

mkdir -p "$MAIN_COMPAT/12345/pfx"
printf 'save\n' >"$MAIN_COMPAT/12345/pfx/file.txt"
printf 'GE-Proton10-1\n' >"$MAIN_COMPAT/12345/version"
mkdir -p "$MAIN_COMPAT/12345/pfx/drive_c/users/steamuser/Documents"
mkdir -p "$MAIN_COMPAT/12345/pfx/drive_c/users/steamuser/AppData"
printf 'note\n' >"$MAIN_COMPAT/12345/pfx/drive_c/users/steamuser/Documents/note.txt"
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

# 1000 has the newer LastPlayed for 12345. 2000 is older, so a last-write
# parser would show the wrong day when userdata is scanned in lexical order.
mkdir -p "$STEAM/userdata/1000/config" "$STEAM/userdata/2000/config"
cat >"$STEAM/userdata/1000/config/localconfig.vdf" <<'EOF'
"UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"12345"
					{
						"LastPlayed"		"1700000000"
					}
					"424242"
					{
						"LastPlayed"		"1800000000"
					}
				}
			}
		}
	}
}
EOF
cat >"$STEAM/userdata/2000/config/localconfig.vdf" <<'EOF'
"UserLocalConfigStore"
{
	"apps"
	{
		"12345"
		{
			"LastPlayed"		"1600000000"
		}
	}
}
EOF

played_12345=$(date -d @1700000000 +%Y-%m-%d 2>/dev/null || date -r 1700000000 +%Y-%m-%d)
played_424242=$(date -d @1800000000 +%Y-%m-%d 2>/dev/null || date -r 1800000000 +%Y-%m-%d)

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

header=$(grep -m1 '^APP ID' "$OUT" || true)
case "$header" in
  *PROTON*) ;;
  *) fail "assertion 1: list header missing PROTON" ;;
esac
case "$header" in
  *"LAST PLAYED"*) ;;
  *) fail "assertion 1: list header missing LAST PLAYED" ;;
esac
case "$header" in
  *SIZE*) fail "assertion 1: default list has a SIZE column" ;;
esac
assert_field "12345" 2 "GE-Proton10-1" "assertion 1: proton column for 12345"
assert_field "12345" 3 "$played_12345" "assertion 1: last played for 12345"
assert_field "424242" 2 "-" "assertion 1: missing version file should print -"
assert_field "424242" 3 "$played_424242" "assertion 1: last played for 424242"
assert_field "0" 2 "-" "assertion 1: App ID 0 proton column"
assert_field "0" 3 "-" "assertion 1: App ID 0 has no last played"
awk -v root="$MAIN_COMPAT" -v extra="$EXTRA_COMPAT" '
  index($0, root) { inlib = 1; next }
  inlib && index($0, extra) { exit }
  inlib {
    line = $0
    sub(/^[[:space:]]+/, "", line)
    if (match(line, /^[0-9]+/)) {
      print substr(line, RSTART, RLENGTH)
    }
  }
' "$OUT" >"$TMP/order-got"
printf '%s\n' 424242 12345 0 77 2200000001 >"$TMP/order-want"
if ! cmp -s "$TMP/order-want" "$TMP/order-got"; then
  fail "assertion 1: main library is not sorted recent first"
fi

expect_ok "assertion 1: list --sizes" list --sizes
header=$(grep -m1 '^APP ID' "$OUT" || true)
case "$header" in
  *SIZE*) ;;
  *) fail "assertion 1: list --sizes header missing SIZE" ;;
esac
case "$header" in
  *PROTON*) ;;
  *) fail "assertion 1: list --sizes header missing PROTON" ;;
esac
case "$header" in
  *"LAST PLAYED"*) ;;
  *) fail "assertion 1: list --sizes header missing LAST PLAYED" ;;
esac
assert_row "12345" "Test Game" "assertion 1: list --sizes row 12345 missing Test Game"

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

ids = [obj.get("appid") for obj in data if isinstance(obj, dict)]
if ids.index("424242") > ids.index("12345"):
    sys.exit("424242 should sort before 12345")
found = False
for obj in data:
    if not isinstance(obj, dict):
        continue
    if obj.get("appid") == "12345" and obj.get("name") == "Test Game":
        path = obj.get("path")
        if not (isinstance(path, str) and path.endswith("/12345")):
            sys.exit("path does not end with /12345: %r" % (path,))
        if obj.get("proton") != "GE-Proton10-1":
            sys.exit("proton is not GE-Proton10-1: %r" % (obj.get("proton"),))
        if obj.get("last_played") != 1700000000:
            sys.exit("last_played is not 1700000000: %r" % (obj.get("last_played"),))
        found = True
    if obj.get("appid") == "0":
        if obj.get("proton") != "":
            sys.exit("app 0 proton is not empty: %r" % (obj.get("proton"),))
        if obj.get("last_played") is not None:
            sys.exit("app 0 last_played is not null: %r" % (obj.get("last_played"),))
if not found:
    sys.exit("no object with appid 12345 and name Test Game")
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
        if obj.get("proton") != "GE-Proton10-1":
            sys.exit("proton is not GE-Proton10-1: %r" % (obj.get("proton"),))
        if obj.get("last_played") != 1700000000:
            sys.exit("last_played is not 1700000000: %r" % (obj.get("last_played"),))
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
  expected_version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)
  if [ -z "$expected_version" ]; then
    fail "assertion 9: version is missing from Cargo.toml"
  fi
  set +e
  python3 -c '
import json, sys
with open(sys.argv[1], "r") as fh:
    data = json.load(fh)
if not isinstance(data, dict):
    sys.exit("top-level JSON is not an object")
expected = sys.argv[2]
if data.get("version") != expected:
    sys.exit("version is not %r: %r" % (expected, data.get("version")))
if data.get("offline") is not True:
    sys.exit("offline is not true: %r" % (data.get("offline"),))
if not isinstance(data.get("libraries"), list):
    sys.exit("libraries is not an array: %r" % (data.get("libraries"),))
' "$OUT" "$expected_version" >"$TMP/py.out" 2>"$TMP/py.err"
  py_ec=$?
  set -e
  if [ "$py_ec" -ne 0 ]; then
    msg=$(cat "$TMP/py.err" "$TMP/py.out")
    fail "assertion 9: doctor --json: $msg"
  fi
fi

# --- 10. --json on an unsupported command ----------------------------------

expect_fail "assertion 10: path --json should exit non-zero" path --json 12345
expect_fail "assertion 10: saves --json should exit non-zero" saves --json 12345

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
headers=$(grep -c '^APP ID' "$OUT" || true)
if [ "$headers" -ne 1 ]; then
  fail "single-library list printed ${headers:-0} tables"
fi

expect_ok "saves" saves 12345
if ! grep -F -q 'drive_c/users/steamuser/Documents' "$OUT"; then
  fail "saves did not print Documents"
fi
if grep -F -q 'drive_c/users/steamuser/AppData' "$OUT"; then
  fail "saves printed empty AppData"
fi
if grep -F -q 'Saved Games' "$OUT"; then
  fail "saves printed a missing Saved Games directory"
fi
expect_ok "saves with no save directories" --dir "$SINGLE/compatdata" saves 12345
if ! grep -F -q 'No game save folders were found.' "$OUT"; then
  fail "saves did not report a prefix with no save directories"
fi
expect_fail "saves with no match" saves 'no-such-game-xyz'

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
if ! grep -F -q 'drive_c/users/steamuser/Documents' "$ERR"; then
  fail "assertion 5: backup stderr did not mention Documents"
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
LAST_CMD="$(printf '%q' "$PREFIXVAULT_BIN") --offline --dir $(printf '%q' "$NOYES/compatdata") remove 321 </dev/null"
set +e
"$PREFIXVAULT_BIN" --offline --dir "$NOYES/compatdata" remove 321 </dev/null >"$OUT" 2>"$ERR"
EC=$?
set -e
if [ "$EC" -eq 0 ]; then
  fail "assertion 6: remove without --yes exited 0"
fi
if [ ! -d "$NOYES/compatdata/321" ]; then
  fail "assertion 6: remove without --yes deleted the prefix"
fi
if ! grep -F -q 'No game save folders were found.' "$ERR"; then
  fail "assertion 6: remove without --yes did not mention save directories"
fi

# remove --yes deletes the prefix and its managed symlink.
YES_LIB="$TMP/remove-yes/steamapps"
mkdir -p "$YES_LIB/compatdata/321/pfx/drive_c/users/steamuser/Documents" "$YES_LIB/compatdata_named"
printf 'gone\n' >"$YES_LIB/compatdata/321/pfx/drive_c/users/steamuser/Documents/slot.txt"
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
if ! grep -F -q 'drive_c/users/steamuser/Documents' "$ERR"; then
  fail "assertion 6: remove --yes did not mention Documents"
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

# --- Store batch and cache age ---------------------------------------------

BIN="$TMP/bin"
mkdir -p "$BIN"
CURL_LOG="$TMP/curl.log"
CURL_BODY="$TMP/curl.body"
export CURL_LOG CURL_BODY
cat >"$BIN/curl" <<'EOF'
#!/bin/bash
url="${@: -1}"
printf '%s\n' "$url" >> "${CURL_LOG:?}"
cat "${CURL_BODY:?}"
EOF
chmod +x "$BIN/curl"
: >"$CURL_LOG"
STALE="$TMP/stale-lib/steamapps"
mkdir -p "$STALE/compatdata/424242" "$XDG_CACHE_HOME/prefixvault"

if [ "$HAVE_PYTHON3" -eq 0 ]; then
  printf 'skip: python3 not found; not testing the Store batch or cache refresh\n' >&2
else
  cat >"$TMP/api_server.py" <<'PY'
import os
from http.server import BaseHTTPRequestHandler, HTTPServer

class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        with open(os.environ["CURL_LOG"], "a", encoding="utf-8") as handle:
            handle.write(self.path + "\n")
        with open(os.environ["CURL_BODY"], "r", encoding="utf-8") as handle:
            body = handle.read().encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, fmt, *args):
        return

server = HTTPServer(("127.0.0.1", 0), Handler)
print(server.server_address[1], flush=True)
server.serve_forever()
PY
  python3 "$TMP/api_server.py" >"$TMP/api.port" &
  API_PID=$!
  ready=0
  i=0
  while [ "$i" -lt 50 ]; do
    if [ -s "$TMP/api.port" ]; then
      ready=1
      break
    fi
    i=$((i + 1))
    sleep 0.1
  done
  if [ "$ready" -ne 1 ]; then
    fail "api stub did not start"
  fi
  PORT=$(tr -d '[:space:]' <"$TMP/api.port")
  export PREFIXVAULT_API_URL="http://127.0.0.1:${PORT}/api/appdetails?appids="
  API="$TMP/api-lib/steamapps"
  mkdir -p "$API/compatdata/100" "$API/compatdata/200" "$API/compatdata/300"
  cat >"$CURL_BODY" <<'EOF'
{"100":{"success":true,"data":{"name":"Alpha"}},"200":{"success":true,"data":{"name":"Beta"}},"300":{"success":false}}
EOF
  : >"$CURL_LOG"
  rm -f "$XDG_CACHE_HOME/prefixvault/names.tsv"
  PATH="$BIN:$PATH" invoke_online --dir "$API/compatdata" list
  if [ "$EC" -ne 0 ]; then
    fail "batch list (exit $EC)"
  fi
  calls=$(wc -l <"$CURL_LOG" | tr -d ' ')
  if [ "$calls" -ne 1 ]; then
    fail "batch list called curl ${calls:-0} times"
  fi
  if ! grep -F -q 'appids=100,200,300' "$CURL_LOG"; then
    fail "batch list URL was not one appids=100,200,300 request"
  fi
  assert_row "100" "Alpha" "batch list missing Alpha"
  assert_row "200" "Beta" "batch list missing Beta"
  assert_row "300" "Unknown App" "batch list cached a failed Store response"

  now=$(date +%s)
  old=$((now - 604800 - 30))
  fresh=$((now - 3600))
  printf '424242\t%s\tStale Name\n' "$old" >"$XDG_CACHE_HOME/prefixvault/names.tsv"
  cat >"$CURL_BODY" <<'EOF'
{"424242":{"success":true,"data":{"name":"Refreshed Name"}}}
EOF
  : >"$CURL_LOG"
  PATH="$BIN:$PATH" invoke_online --dir "$STALE/compatdata" list
  if [ "$EC" -ne 0 ]; then
    fail "stale cache refresh (exit $EC)"
  fi
  calls=$(wc -l <"$CURL_LOG" | tr -d ' ')
  if [ "$calls" -ne 1 ]; then
    fail "stale cache refresh called curl ${calls:-0} times"
  fi
  assert_row "424242" "Refreshed Name" "stale cache was not refreshed"
  if grep -F -q 'Stale Name' "$OUT"; then
    fail "stale cache refresh still printed Stale Name"
  fi
  cached_ts=$(awk -F '\t' '$1 == "424242" { print $2; exit }' "$XDG_CACHE_HOME/prefixvault/names.tsv")
  case "${cached_ts:-}" in
    ''|*[!0-9]*) fail "refreshed cache row has no timestamp" ;;
  esac
  if [ $((now - cached_ts)) -gt 120 ]; then
    fail "refreshed cache timestamp is not recent"
  fi

  printf '424242\t%s\tKept Name\n' "$fresh" >"$XDG_CACHE_HOME/prefixvault/names.tsv"
  : >"$CURL_LOG"
  PATH="$BIN:$PATH" invoke_online --dir "$STALE/compatdata" list
  if [ "$EC" -ne 0 ]; then
    fail "fresh cache list (exit $EC)"
  fi
  if [ -s "$CURL_LOG" ]; then
    fail "fresh cache list contacted the Store API"
  fi
  assert_row "424242" "Kept Name" "fresh cache name was not used"
fi

printf '424242\t%s\tOffline Name\n' "$(($(date +%s) - 604800 - 30))" >"$XDG_CACHE_HOME/prefixvault/names.tsv"
: >"$CURL_LOG"
PATH="$BIN:$PATH" invoke --dir "$STALE/compatdata" list
if ! grep -F -q 'Offline Name' "$OUT"; then
  fail "offline list ignored a stale cached name"
fi
if [ -s "$CURL_LOG" ]; then
  fail "offline list contacted the Store API"
fi
printf '424242\tLegacy Name\n' >"$XDG_CACHE_HOME/prefixvault/names.tsv"
PATH="$BIN:$PATH" invoke --dir "$STALE/compatdata" list
assert_row "424242" "Legacy Name" "offline list ignored a legacy cache row"

# --- hyperlinks ------------------------------------------------------------

file_uri_of() {
  printf '%s' "$1" | LC_ALL=C awk '
    BEGIN {
      safe = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._~/-"
      for (i = 1; i < 256; i++) ORD[sprintf("%c", i)] = i
      ORS = ""
      printf "file://"
    }
    {
      s = $0
      for (i = 1; i <= length(s); i++) {
        c = substr(s, i, 1)
        if (index(safe, c) > 0) printf "%s", c
        else printf "%%%02X", ORD[c]
      }
    }
  '
}

assert_no_osc() {
  if grep -q $'\033' "$1"; then
    fail "$2"
  fi
}

assert_osc_link() {
  local text="$1" path="$2" label="$3" uri needle
  uri=$(file_uri_of "$path")
  needle=$(printf '\033]8;;%s\033\\%s\033]8;;\033\\' "$uri" "$text")
  if ! grep -F -q -- "$needle" "$OUT"; then
    fail "$label"
  fi
}

HYPER="$TMP/space lib/steamapps"
mkdir -p "$HYPER/compatdata/12345"
write_name "$HYPER/appmanifest_12345.acf" "Space Game"
hyper_compat=$(cd "$HYPER/compatdata" && pwd -P)
hyper_prefix="${hyper_compat}/12345"
hyper_named="$(dirname "$hyper_compat")/compatdata_named"
case "$hyper_named" in
  *" "*) ;;
  *) fail "hyperlinks: fixture path has no space" ;;
esac

expect_ok "hyperlinks off when stdout is not a terminal" --dir "$hyper_compat" list
assert_no_osc "$OUT" "piped list included a hyperlink"

export PREFIXVAULT_HYPERLINKS=1
expect_ok "hyperlinks: link" --dir "$hyper_compat" link
assert_osc_link "$(printf '%-12s' "12345")" "$hyper_prefix" \
  "hyperlinks: App ID 12345 is not a link to its prefix"
assert_osc_link "$hyper_named" "$hyper_named" \
  "hyperlinks: compatdata_named is not a link"
if ! grep -F -q 'space%20lib' "$OUT"; then
  fail "hyperlinks: space in the path was not percent-encoded"
fi

expect_ok "hyperlinks: path stays plain" --dir "$hyper_compat" path 12345
assert_no_osc "$OUT" "path output included a hyperlink"
if [ "$(cat "$OUT")" != "$hyper_prefix" ]; then
  fail "hyperlinks: path output was not the prefix directory"
fi

expect_ok "hyperlinks: json stays plain" --dir "$hyper_compat" list --json
assert_no_osc "$OUT" "list --json included a hyperlink"
if [ "$(json_first "$OUT")" != "[" ]; then
  fail "hyperlinks: list --json was not a JSON array"
fi
unset PREFIXVAULT_HYPERLINKS

printf 'ok\n'
