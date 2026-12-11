# steamcompat

Manage Steam `compatdata` (Proton prefixes) with real game names instead of numeric App IDs.

Running `steamcompat` only lists prefixes. `steamcompat link` is the step that creates named symlinks.

## Install

```sh
brew tap preciziei/tools
brew install steamcompat
```

`jq` is required for Steam Store API lookups. Manifest and cache lookups work without it.

## Usage

```sh
steamcompat                      # list prefixes with game names
steamcompat list --sizes         # same list, plus disk usage
steamcompat list --json          # JSON array of prefixes
steamcompat libraries            # prefix counts and compatdata paths
steamcompat link                 # named symlinks in steamapps/compatdata_named
steamcompat prune                # remove stale named symlinks
steamcompat find hades           # partial name or App ID
cd "$(steamcompat path hades)"   # one matching prefix path
steamcompat open 12345           # open it in the file manager
steamcompat size                 # largest prefixes first
steamcompat orphans              # prefixes whose game is not installed here
steamcompat backup hades ~/bk    # tar.gz of one prefix
steamcompat remove 424242        # delete one prefix (asks first)
steamcompat doctor               # paths, tools, and prefix counts
steamcompat doctor --json        # same checks as JSON
steamcompat cache clear          # drop cached API names
```

Options, including `--json`, can come before or after the command:

- `-d` / `--dir PATH` — compatdata directory
- `--offline` — do not contact the Steam Store API
- `-s` / `--sizes` — size column on `list` and `link`
- `--json` — JSON output for `list` and `doctor`
- `-y` / `--yes` — delete without typing the App ID
- `-h` / `--help`, `-V` / `--version`

With no `--dir` and no `STEAMCOMPAT_DIR`, every existing compatdata library is used together. `--dir` and `STEAMCOMPAT_DIR` pin one directory. An exact App ID always wins over a partial match.

`libraries` prints prefix counts and compatdata paths for every candidate, including a `libraryfolders.vdf` entry whose compatdata directory is not created yet.

`list`, `find`, and `orphans` print a path header per library when more than one library is selected. One library keeps a single table. `size` sorts across the selected libraries and includes the library path when there is more than one.

`path`, `open`, `backup`, and `remove` require one match. The same App ID in two libraries is ambiguous.

`orphans` ignores a prefix when `appmanifest_APPID.acf` exists in any discovered library, not only the library that holds the prefix. It still skips `0` and non-Steam shortcut ids.

`--json` works on `list` and `doctor` only. `list` is an array of objects with `appid`, `name`, `path`, and `library`. `--sizes` adds integer `kb`. `doctor` is one object with the version, tool checks, libraries, prefix counts, symlink counts, cache, and offline. A failing `doctor` still prints JSON and exits non-zero.

## Names

For each numeric prefix directory, the name comes from:

1. `appmanifest_APPID.acf` beside the prefix
2. The same manifest in another library
3. `AppName` from `steamapps/shortcuts.vdf` (this library, then others)
4. The cache at `${XDG_CACHE_HOME:-~/.cache}/steamcompat/names.tsv`
5. `https://store.steampowered.com/api/appdetails?appids=APPID` unless `--offline` is set

App ID `0` and ids above `2000000000` do not call the Store API. Only a successful API response is cached. If nothing matches:

- `0` is `Steam Shared Prefix`
- App IDs above `2000000000` with no shortcut name are `Non-Steam Shortcut`
- anything else is `Unknown App`

## Where compatdata is found

`--dir` wins, then `STEAMCOMPAT_DIR`. With neither set, every existing compatdata library is used together:

- `~/.steam/steam/steamapps/compatdata`
- `~/.steam/root/steamapps/compatdata`
- `~/.local/share/Steam/steamapps/compatdata`
- `~/.steam/debian-installation/steamapps/compatdata`
- Snap Steam under `~/snap/steam/common/`
- Flatpak Steam under `~/.var/app/com.valvesoftware.Steam/`
- macOS `~/Library/Application Support/Steam/steamapps/compatdata`
- Extra libraries listed as `"path"` in a sibling `libraryfolders.vdf`

`libraries` still lists a `libraryfolders.vdf` entry when that compatdata directory does not exist yet.

## Safety

`link` creates `compatdata_named` next to `compatdata`. It only replaces symlinks that point at a numeric prefix inside that compatdata directory. Regular files and any other symlinks are left in place. After creating links, `link` runs `prune`.

`prune` deletes managed symlinks in `compatdata_named` that do not point at a live prefix under the current sanitized name or `Name (APPID)`. It leaves regular files and other symlinks alone.

`remove` deletes one prefix, and only when the path is exactly that numeric directory (not a symlink, not the compatdata root). It asks you to type the App ID. A non-interactive run without `--yes` aborts. `backup` writes a `tar.gz` and does not delete the prefix.

## License

MIT
