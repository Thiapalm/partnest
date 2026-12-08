# PartNest installer

The installer is offline-first: it does not download packages or contact a
server. It installs a previously built binary and initializes the local
SQLite database.

## Install from a release package

```bash
./installer/install.sh --binary ./partnest
```

By default, the executable is installed at `~/.local/bin/partnest` and data is
stored at `~/.local/share/partnest`.

## Install from the source tree

```bash
./installer/install.sh
```

The script uses `target/release/partnest`. If it is not present, it runs
`cargo build --release --locked`.

Custom locations are supported:

```bash
./installer/install.sh \
  --prefix "$HOME/.local" \
  --data-dir "$HOME/.local/share/partnest"
```

The installer also creates a desktop entry that starts the TUI. The web
interface remains available with:

```bash
partnest --data-dir "$HOME/.local/share/partnest" serve
```

## macOS

Extract the macOS artifact and run:

```bash
./install-macos.sh
```

The default data directory is
`~/Library/Application Support/PartNest`.

## Windows

Extract the Windows artifact and run PowerShell:

```powershell
.\install.ps1
```

The default data directory is `%LOCALAPPDATA%\PartNest\data`.

Release builds produced by GitHub Actions also include a native `.msi`
installer for Windows and a `.dmg` application image for macOS. The portable
ZIP/TAR artifacts remain available for environments where native installers
are not preferred.

## Uninstall

```bash
./installer/uninstall.sh
```

This removes the executable and desktop entry but preserves the database.
To remove the database and all application data explicitly:

```bash
./installer/uninstall.sh --purge-data
```
