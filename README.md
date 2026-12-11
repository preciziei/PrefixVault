# steamcompat

Manage Steam `compatdata` (Proton prefixes) with real game names instead of numeric App IDs.

Running `steamcompat` only lists prefixes. `steamcompat link` is the step that creates named symlinks.

## Install

```sh
brew tap YOUR_USER/tools
brew install steamcompat
```

`jq` is required for Steam Store API lookups. Manifest and cache lookups work without it.

## Usage

```sh
steamcompat                      # list prefixes with game names
steamcompat list --sizes         # same list, plus disk usage
steamcompat link                 # named symlinks in steamapps/compatdata_named
steamcompat find hades           # partial name or App ID
cd "$(steamcompat path hades)"   # one matching prefix path
steamcompat open 12345           # open it in the file manager
steamcompat size                 # largest prefixes first
steamcompat orphans              # prefixes whose game is not installed here
steamcompat backup hades ~/bk    # tar.gz of one prefix
steamcompat remove 424242        # delete one prefix (asks first)
steamcompat doctor               # paths, tools, and prefix counts
steamcompat cache clear          # drop cached API names
```

Options can come before or after the command:

- `-d` / `--dir PATH` — compatdata directory
- `--offline` — do not contact the Steam Store API
- `-s` / `--sizes` — size column on `list` and `link`
- `-y` / `--yes` — delete without typing the App ID
- `-h` / `--help`, `-V` / `--version`

`STEAMCOMPAT_DIR` is used when `--dir` is not passed. An exact App ID always wins over a partial match. `path`, `open`, `backup`, and `remove` refuse a query that matches more than one prefix.

## Names

For each numeric prefix directory, the name comes from:

1. `../appmanifest_APPID.acf` (offline, immediate)
2. The cache at `${XDG_CACHE_HOME:-~/.cache}/steamcompat/names.tsv`
3. `https://store.steampowered.com/api/appdetails?appids=APPID` unless `--offline` is set

Only a successful API lookup is cached. If nothing matches:

- `0` is `Steam Shared Prefix`
- App IDs above `2000000000` are `Non-Steam Shortcut`
- anything else is `Unknown App`

## Where compatdata is found

`--dir` wins, then `STEAMCOMPAT_DIR`, then the candidate that exists and holds the most numeric prefixes:

- `~/.steam/steam/steamapps/compatdata`
- `~/.steam/root/steamapps/compatdata`
- `~/.local/share/Steam/steamapps/compatdata`
- `~/.steam/debian-installation/steamapps/compatdata`
- Snap Steam under `~/snap/steam/common/`
- Flatpak Steam under `~/.var/app/com.valvesoftware.Steam/`
- macOS `~/Library/Application Support/Steam/steamapps/compatdata`
- Extra libraries listed as `"path"` in a sibling `libraryfolders.vdf`

Manifests are read from the parent of the chosen compatdata directory.

## Safety

`link` creates `compatdata_named` next to `compatdata`. It only replaces symlinks that point at a numeric prefix inside that compatdata directory. Regular files and any other symlinks are left in place.

`remove` deletes one prefix, and only when the path is exactly that numeric directory (not a symlink, not the compatdata root). It asks you to type the App ID. A non-interactive run without `--yes` aborts. `backup` writes a `tar.gz` and does not delete the prefix.

## Before you publish

- Replace `YOUR_USER` in this README with your GitHub username.
- In the `homebrew-tools` tap, replace `YOUR_USER` in `README.md` and in `Formula/steamcompat.rb` (`homepage` and `url`).
- Replace `REPLACE_WITH_SHA256` in `Formula/steamcompat.rb` with the sha256 of the `v1.0.0` source tarball.

## License

MIT
