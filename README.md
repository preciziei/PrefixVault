# PrefixVault

PrefixVault manages your Steam Proton prefixes on Linux.

A prefix is the folder Steam creates for each Windows game so it can run under Proton. Over time those folders pile up: old games, leftover saves, and directories named only by App ID. PrefixVault puts a real game name on each one and lets you open, back up, or delete them.

It is both a desktop app and a command-line tool.

## What you can do

- See every prefix, with the game name, Proton version, when you last played, and how much space it uses
- Search by game name or App ID
- Open a prefix or its save folders in your file manager
- Back up a prefix, or delete one after you confirm
- Spot prefixes for games that are no longer installed
- Add readable folder names next to the numbered ones

## Install

**Flatpak** (Aurora and other immutable desktops). Grab the file from the [latest release](https://github.com/preciziei/steamcompat/releases):

```sh
flatpak install --user prefixvault-2.1.0-x86_64.flatpak
```

Open PrefixVault from the app grid. From a terminal:

```sh
flatpak run --command=prefixvault io.github.preciziei.PrefixVault -- list
```

**Linux tarball.** Unpack `prefixvault-2.1.0-x86_64-linux.tar.gz` from the same release and run `./install.sh`. That puts the app, desktop entry, and icon in your home folder. `~/.local/bin` needs to be on your `PATH`. You also need Qt 6 (`qt6-qtbase` on Fedora).

**Homebrew:**

```sh
brew tap preciziei/tools && brew install prefixvault
```

**From source:**

```sh
cargo build --release
cargo install --path .
```

A Linux build needs a C++ compiler, pkg-config, and the Qt 6 development files.

```sh
# Fedora
sudo dnf install gcc-c++ pkgconf-pkg-config qt6-qtbase-devel
# Debian or Ubuntu
sudo apt-get install g++ pkg-config qt6-base-dev
```

## Usage

Running `prefixvault` with no arguments lists your prefixes, most recently played first. `prefixvault gui` opens the window (so does the app menu entry).

```sh
prefixvault                      # list prefixes
prefixvault list --sizes         # include disk usage
prefixvault find hades           # search by name or App ID
prefixvault open hades           # open the folder
prefixvault saves hades          # where that game keeps its saves
prefixvault backup hades ~/bk    # save a copy as a tar.gz
prefixvault remove hades         # delete it (asks you to confirm)
prefixvault orphans              # prefixes for games that are not installed
prefixvault link                 # readable names beside the numbered folders
prefixvault doctor               # quick check that things look set up
```

PrefixVault finds Steam’s prefix folders on its own, including extra Steam libraries. To look at one folder only, pass `--dir PATH` or set `PREFIXVAULT_DIR`. `--offline` skips looking up names from the Steam store and uses what is already cached.

Run `prefixvault --help` for the full list of commands and options.

## License

[MIT](LICENSE)
