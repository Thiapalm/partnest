# PartNest Copilot Instructions

## Build, test, and lint

This is a single Rust crate using the stable toolchain and a bundled SQLite
library. Run commands from the repository root:

```bash
cargo build --locked
cargo build --release --locked
cargo test --locked
cargo test --locked tests::initializes_database_idempotently
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --all -- --check
```

The test filter accepts a module or test name, for example:

```bash
cargo test --locked inventory::tests::receives_and_issues_stock
```

Useful local runtime checks:

```bash
cargo run -- --help
cargo run -- --data-dir ./data init
cargo run -- --data-dir ./data daemon --bind 127.0.0.1 --port 8080
curl --fail http://127.0.0.1:8080/health
cargo run -- --data-dir ./data tui
```

The daemon is a long-running local Web service. The Web interface and TUI
operate on the same SQLite data directory and can be used concurrently. The
legacy `serve` command remains supported. `installer/install.sh --service`
installs the Linux `systemd --user` unit.

The TUI has five primary views: components (`1`), stock (`2`), BOM (`3`),
builds (`4`), and movement (`5`, purchase lists and stock movements). Its
guided actions include component details and master data editing,
aliases/tags, BOM contents and substitutes, purchase-list display and
receiving, build planning/reservation/consumption/loss/cancellation, reports,
and data transfer operations. Views use selectable Ratatui tables; `Up`/`Down`
moves the selection, `Enter` opens the contextual detail, `/` searches, and
`Left`/`Right` move across columns. Each view declares its actions and
shortcuts in the `*_ACTIONS` tables of `src/tui.rs`. See `docs/WORKFLOW.md`
for the build and purchase workflows.

## Architecture

PartNest is an offline-first, single-binary Rust application. `src/main.rs`
only converts the result of `partnest::run` into a process exit code;
`src/lib.rs` owns command-line parsing, command dispatch, language selection,
database initialization, migrations, and shared error handling.

The domain is split into private modules under `src/`:

- `catalog.rs`: parts, manufacturers, aliases, tags, parameters, and
  references, plus component detail and master-data update operations.
- `inventory.rs`: locations, lots, balances, movement history, transfers,
  costs, and reconciliation.
- `bom.rs`: boards, revisions, BOM lines, KiCad CSV/XML import, substitutes,
  purchase lists, manual purchasing, BOM contents, and receiving.
- `build.rs`: planned/reserved/executed builds, reservations, consumption,
  losses, and cancellation.
- `transfer.rs`: JSON/CSV export, backup, and restore.
- `distributors.rs`: optional lookup and enrichment through the Digi-Key,
  Farnell, and Mouser clients.

These modules contain the database-facing use cases. They receive a
`rusqlite::Connection` (or transaction) and return the crate-level `Result`,
so CLI, Web, and TUI reuse the same operations rather than implementing
separate business rules.

`src/web.rs` contains the Axum server, local HTML handlers, JSON API, OpenAPI
description, and presentation helpers. It opens the configured SQLite
database for operations and embeds `web/app.css` and `web/app.js` into the
binary with `include_str!`; do not add a Node/Webpack runtime unless the
architecture is intentionally changed.

`src/tui.rs` contains the Ratatui/Crossterm application. It uses guided
wizard flows, selectable tables, and keyboard shortcuts, refreshes the same
database used by the Web and CLI, and restores terminal state when exiting.
New operations need a clear TUI flow as well as a Web flow.

Database bootstrap is centralized in `src/lib.rs`. `open_database` enables
foreign keys and SQLite WAL mode. `apply_migrations` creates the migration
table and applies numbered migrations by delegating schema creation to the
owning domain module. New schema changes must be idempotent and added as a
new migration version; do not edit an already-applied migration in place.

## Repository-specific conventions

- Keep the application offline by default: SQLite is local and bundled, Web
  binds to `127.0.0.1` by default, and frontend assets must remain local.
- Route all catalog, inventory, BOM, purchase, and build behavior through the
  domain module functions. Handlers and TUI code should gather input,
  translate it into an input struct, call the domain operation, and present
  the result.
- Keep Web workflows that combine domain operations available through shared
  CLI commands when they are also needed by the TUI; currently `build prepare`
  reserves available stock or creates a purchase-backed planned order, and
  `bom purchase-line-update` updates a purchase line transactionally.
- Inventory writes must preserve the audit model: update persisted balances
  and append the corresponding movement in the same SQLite transaction.
  Reservations, consumption, losses, and transfers must use the existing
  transactional helpers.
- Treat board revisions as immutable once they have been used by a build.
  Preserve the existing checks in `bom.rs` when adding BOM editing behavior.
- Keep `part_number`, `company_part_number`, and
  `manufacturer_part_number` distinct. Do not silently use one identifier as
  another.
- Use the existing `AppError`/`Result` path and surface database, filesystem,
  parsing, and validation failures. Avoid silent fallbacks for failed
  operations.
- Preserve both supported languages (`en` and `pt-BR`). User-visible CLI,
  Web, and TUI text should provide both variants and honor `Language`; the
  environment variables `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, and `LANG` may
  select the initial CLI/TUI language.
- The Web UI is table-oriented: preserve complete list/table views, explicit
  row actions, responsive horizontal scrolling, and modal forms for related
  edits. Keep the existing local CSS/JavaScript assets in sync with generated
  HTML.
- The TUI is intentionally guided: display available shortcuts and keep
  actions discoverable without requiring long command strings. Preserve
  terminal cleanup on every exit path.
- Add focused unit tests beside the module they cover. Existing tests use
  temporary SQLite directories/connections and assert user-visible messages
  or persisted state, not implementation details.
- Keep migrations and domain operations compatible with existing databases.
  Validate changes with `cargo test --locked`, `cargo clippy --locked
  --all-targets -- -D warnings`, and formatting before handoff.
- Release packaging is driven by `.github/workflows/build-platforms.yml`;
  release builds use `cargo build --release --locked` and platform-specific
  targets. Installer changes should preserve the offline installation flow
  and the existing data-directory options.
