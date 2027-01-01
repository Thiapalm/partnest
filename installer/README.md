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

When installing from the source tree, the script always runs
`cargo build --release --locked` so an older `target/release/partnest` cannot
silently overwrite the installed application. For a prebuilt release binary,
pass it explicitly with `--binary`.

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

To run PartNest as a persistent local service, install the optional systemd
user unit:

```bash
./installer/install.sh --service
systemctl --user status partnest.service
```

The service exposes the web interface at `http://127.0.0.1:8080`. The TUI can
be started in another terminal and uses the same SQLite data directory:

```bash
partnest --data-dir "$HOME/.local/share/partnest" tui
```

The `daemon` command is also available directly and is suitable for other
service managers:

```bash
partnest --data-dir "$HOME/.local/share/partnest" daemon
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

## Optional release signing

The GitHub Actions workflow supports signing without storing credentials in
the repository. Configure these repository secrets only in GitHub:

- Windows: `WINDOWS_CERT_BASE64` and `WINDOWS_CERT_PASSWORD`;
- macOS signing: `MACOS_CERTIFICATE_BASE64`, `MACOS_CERTIFICATE_PASSWORD` and
  `MACOS_SIGNING_IDENTITY`;
- macOS notarization: `MACOS_NOTARY_APPLE_ID`, `MACOS_NOTARY_TEAM_ID` and
  `MACOS_NOTARY_PASSWORD`.

When the secrets are absent, unsigned artifacts are still produced.

## Uninstall

```bash
./installer/uninstall.sh
```

This removes the executable and desktop entry but preserves the database.
Pass `--service` to also stop and remove the systemd user unit.
To remove the database and all application data explicitly:

```bash
./installer/uninstall.sh --purge-data
```
