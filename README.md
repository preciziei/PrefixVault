# PrefixVault

Linux desktop app for Steam Proton prefixes (`compatdata`). It shows the game name, Proton version, last played, and size, and it can open, back up, or delete a prefix. The same program is the command-line tool.

Version 2.0.0 replaced the shell script with this Rust application. Version 2.1.0 renames the command to `prefixvault`. With no command, `prefixvault` still lists prefixes. The app grid entry and `prefixvault gui` open the window. `prefixvault link` is the step that creates named symlinks.

Compiling on Aurora can be done in a Distrobox. That is a build workaround, not the install path. Install the Flatpak.

## Install

### Flatpak

For Aurora and other immutable desktops, install the Flatpak from the [release](https://github.com/preciziei/steamcompat/releases):

```sh
flatpak install --user prefixvault-2.1.0-x86_64.flatpak
```

Open PrefixVault from the app grid. The command line inside the sandbox:

```sh
flatpak run --command=prefixvault io.github.preciziei.PrefixVault -- list
```

This Flatpak id is new. It does not replace an installed `io.github.preciziei.Steamcompat`.

### Linux tarball

For a traditional desktop, unpack `prefixvault-2.1.0-x86_64-linux.tar.gz` from the same release and run `./install.sh`. It installs the binary, desktop file, and icon under `~/.local`. `~/.local/bin` must be on `PATH`. The host needs Qt 6 Widgets (`qt6-qtbase` on Fedora).

### From source

```sh
cargo build --release
cargo install --path .
```

Linux builds need a C++ compiler, pkg-config, and the Qt 6 Widgets development files.

```sh
# Fedora
sudo dnf install gcc-c++ pkgconf-pkg-config qt6-qtbase-devel
# Debian or Ubuntu
sudo apt-get install g++ pkg-config qt6-base-dev
```

### Homebrew

`brew tap preciziei/tools && brew install prefixvault` tracks release tags and builds this Cargo project. Name lookups, VDF parsing, and `.tar.gz` archives do not need `jq`, `curl`, or `tar`.

## Usage

```sh
prefixvault                      # name, Proton, last played; recent first
prefixvault list --sizes         # same list, plus disk usage
prefixvault list --json          # JSON array of prefixes
prefixvault libraries            # prefix counts and compatdata paths
prefixvault link                 # named symlinks in steamapps/compatdata_named
prefixvault prune                # remove stale named symlinks
prefixvault find hades           # partial name or App ID
cd "$(prefixvault path hades)"   # one matching prefix path
prefixvault open 12345           # open it in the file manager
prefixvault size                 # largest prefixes first
prefixvault saves hades          # game save folders in one prefix
prefixvault orphans              # prefixes whose game is not installed here
prefixvault backup hades ~/bk    # tar.gz of one prefix
prefixvault remove 424242        # delete one prefix (asks first)
prefixvault doctor               # paths, tools, and prefix counts
prefixvault doctor --json        # same checks as JSON
prefixvault cache clear          # drop cached API names
prefixvault gui                  # desktop window
```

Put this in your shell config if you want a `cd` helper. It is not part of the script:

```sh
scd() {
  cd "$(prefixvault path "$@")" || return
}
```

Options, including `--json`, can come before or after the command:

- `-d` / `--dir PATH` — compatdata directory
- `--offline` — do not contact the Steam Store API
- `-s` / `--sizes` — size column on `list` and `link`
- `--json` — JSON output for `list` and `doctor`
- `-y` / `--yes` — delete without typing the App ID
- `-h` / `--help`, `-V` / `--version`

With no `--dir` and no `PREFIXVAULT_DIR`, every existing compatdata library is used together. `--dir` and `PREFIXVAULT_DIR` pin one directory. `STEAMCOMPAT_DIR` is still read when `PREFIXVAULT_DIR` is unset. An exact App ID always wins over a partial match.

`libraries` prints prefix counts and compatdata paths for every candidate, including a `libraryfolders.vdf` entry whose compatdata directory is not created yet.

`list`, `find`, and `orphans` print a path header per library when more than one library is selected. One library keeps a single table: App ID, Proton, last played, and name. `--sizes` adds a size column on that table. `list` sorts each library by last played, recent first. Prefixes with no `LastPlayed` come after every dated row, then by App ID. `size` stays largest-first and keeps its own columns.

When stdout is a terminal, App IDs and directory paths are links. Ctrl+click opens that folder. `path` and `--json` stay plain. Set `PREFIXVAULT_HYPERLINKS=0` to turn the links off. `STEAMCOMPAT_HYPERLINKS` is still read when `PREFIXVAULT_HYPERLINKS` is unset.

`path`, `open`, `saves`, `backup`, and `remove` require one match. The same App ID in two libraries is ambiguous.

`orphans` ignores a prefix when `appmanifest_APPID.acf` exists in any discovered library, not only the library that holds the prefix. It still skips `0` and non-Steam shortcut ids.

`--json` works on `list` and `doctor` only. `list` is an array of objects with `appid`, `name`, `path`, `library`, `proton`, and `last_played`. `proton` is the `version` file text, or `""` when that file is missing. `last_played` is a unix time, or `null`. `--sizes` adds integer `kb`. The array follows the same recent-first order as the table. `doctor` is one object with the version, tool checks, libraries, prefix counts, symlink counts, cache, and offline. `jq`, `curl`, and `tar` stay in that object and are reported as built-in. A failing `doctor` still prints JSON and exits non-zero.

## Proton and last played

Proton is the first line of `compatdata/<appid>/version`, next to `pfx`. Last played is `LastPlayed` in `userdata/<id>/config/localconfig.vdf` under a discovered Steam install (the parent of `steamapps` when `userdata/` exists), including when `--dir` points at another library. If more than one Steam account has the app, the latest timestamp is shown, as `YYYY-MM-DD`. A missing value is `-` in the table.

## Saves

`saves QUERY` looks under `pfx/drive_c/users/steamuser` and prints the game folder, with its size:

- a child of `Documents` or `Saved Games` that holds a real file, or `My Games` under Documents
- a company/game folder under `AppData/Local`, `LocalLow`, or `Roaming`

Windows noise is skipped (`Microsoft`, `Temp`, caches, GPU folders, Steam, Proton). Log files such as `Player.log` do not count as a save. A folder named `Saved`, `Saves`, or `SaveGames` is preferred when it has a real file, so a Unity game that keeps `SettingsData.es3` next to `Player.log` is reported as `AppData/LocalLow/<company>/<game>`, not the whole AppData tree. `Documents` with only `desktop.ini` is ignored. An empty AppData directory is ignored. If nothing qualifies, it says so and exits 0. A query that does not resolve still exits 1.

## Names

For each numeric prefix directory, the name comes from:

1. `appmanifest_APPID.acf` beside the prefix
2. The same manifest in another library
3. `AppName` from `steamapps/shortcuts.vdf` (this library, then others)
4. The cache at `${XDG_CACHE_HOME:-~/.cache}/prefixvault/names.tsv`
5. One `https://store.steampowered.com/api/appdetails?appids=ID,ID,ID` request for the unknown ids in the selected libraries, unless `--offline` is set

If the PrefixVault cache file is missing, the first run copies `steamcompat/names.tsv` from the same cache root. Each cache row is `appid`, a unix timestamp, and the name, separated by tabs. A row from older builds is `appid` and the name only. Names older than 7 days are refreshed on the next online run. A legacy row is treated as expired online. `--offline` uses a cached name at any age, including a legacy row. A failed refresh leaves the old row in place. Only a successful API response is cached. App ID `0` and ids above `2000000000` do not call the Store API. After one online list, `list --offline` is the normal path. If nothing matches:

- `0` is `Steam Shared Prefix`
- App IDs above `2000000000` with no shortcut name are `Non-Steam Shortcut`
- anything else is `Unknown App`

## Where compatdata is found

`--dir` wins, then `PREFIXVAULT_DIR`, then `STEAMCOMPAT_DIR`. With none of them set, every existing compatdata library is used together:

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

`remove` deletes one prefix, and only when the path is exactly that numeric directory (not a symlink, not the compatdata root). It prints the save directories from `saves`, then asks you to type the App ID. `--yes` still prints those paths and does not ask. A non-interactive run without `--yes` prints them and aborts. `backup` writes a `tar.gz`, prints the same save paths on stderr, and does not delete the prefix.

## Desktop

`prefixvault gui` opens the window, and so does the installed desktop entry. With no command, the tool still lists prefixes. `prefixvault gui --offline` still skips the Store API. The window has no offline switch.

The ribbon has two tabs. Prefixes holds Refresh, Backup, and Delete. Tools holds Link Named Folder, Prune, and Doctor. Backup and Delete need a selected row. Under the ribbon, a filter button sits to the left of the search field. The filter can hide prefixes whose names start with Proton, and it picks one library or all of them. Search matches the game name or App ID.

Each row shows a games icon, the name, and View folder / View saves. Those buttons act on that row. Double-click opens the prefix folder. The table still shows App ID, Proton, last played, size, and whether the prefix is installed, an orphan, the shared prefix, or a non-Steam shortcut. Sizes are filled in after the window opens.

The status bar keeps the visible count, how many Proton prefixes are hidden, the total size, and the selected prefix. Delete lists the save folders and asks for the App ID. It refuses a symlink and any path that is not exactly that numeric prefix directory.

## License

MIT
