# AGENTS.md

Guide for coding agents working on PartNest: an offline-first manager for
electronic components, stock, BOMs, purchases, and builds. It is a single-binary
Rust application (edition 2024) with bundled SQLite and three interfaces (CLI,
TUI, and Web) over the same database.

## Commands

Run from the repository root:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked bom::tests          # filter by module or test name
cargo build --release --locked
```

Manual checks (use a temporary directory or a copy of the database):

```bash
cargo run -- --data-dir /tmp/partnest-dev init
cargo run -- --data-dir /tmp/partnest-dev tui
cargo run -- --data-dir /tmp/partnest-dev daemon --bind 127.0.0.1 --port 8080
curl --fail http://127.0.0.1:8080/health
```

- `unsafe` is forbidden; Clippy runs with `all` and `pedantic` set to `deny`.
- CI (`.github/workflows/build-platforms.yml`) only builds and packages for
  Windows and macOS. It runs no tests or lint, so validate locally.

## Code map

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Turns the result of `partnest::run` into an exit code |
| `src/lib.rs` | CLI parsing and dispatch, help, language, `AppError`, database opening, and migrations |
| `src/catalog.rs` | Parts, manufacturers, aliases, tags, parameters, references, search, and CSV import |
| `src/inventory.rs` | Locations, lots, balances, movements, costs, reversals, and stock import |
| `src/bom.rs` | Boards, revisions, BOMs (KiCad CSV/XML), substitutes, purchase lists, and receiving |
| `src/build.rs` | Build orders, reservations, consumption, losses, cancellation, and deletion |
| `src/transfer.rs` | JSON/CSV export, daily backup, and restore |
| `src/distributors.rs` | Lookup and enrichment through `digikey.rs`, `farnell.rs`, and `mouser.rs` |
| `src/tui.rs` | Ratatui/Crossterm TUI |
| `src/web.rs` | Axum server, HTML pages, JSON API, and OpenAPI |
| `web/app.css`, `web/app.js` | Assets embedded in the binary with `include_str!` |
| `installer/`, `wix/` | Linux, macOS, and Windows installers |
| `README.md` | Usage and behavior documentation |
| `docs/` | Workflows and use cases |
| `PLAN.md` | Initial plan; the `crates/` architecture it describes does not exist |

## Architecture

- Business rules live in the domain modules. CLI, TUI, and Web only gather
  input, build the input struct, call the domain function, and present the
  result.
- TUI wizards generate CLI tokens (`wizard_tokens` → `execute_tokens`). When a
  CLI flag changes, update the matching wizard.
- **Many domain functions return text** (`key=value` or tab-separated columns)
  that the TUI and Web parse. When adding, moving, or renaming a field or
  column, update every consumer. Example: `show_purchase_list` and
  `purchase_list_detail_rows`, where an unhandled field silently disappears
  from the screen.
- A new feature usually needs: the domain function, a command and help text in
  `lib.rs` (both languages), a TUI action, a Web form/route, OpenAPI (for API
  routes), and `README.md`.

## Domain rules

### Database and migrations

- `open_database` enables foreign keys and WAL.
- Schema changes require a new numbered version in `apply_migrations`,
  idempotent and implemented in the owning module. Never edit an applied
  migration. Update the test that counts migrations.
- Existing databases must keep working, including old BOM or purchase lines
  with a null `part_id`: preserve the fallback to the textual identifier.

### Parts

- `part_number` (internal code), `company_part_number`, and
  `manufacturer_part_number` (MPN) are distinct fields. Never use one as
  another.

### Stock

- Balances and movements are written in the same transaction. Reuse the
  existing transactional helpers (`stock_in_transaction`, `consume_lots`, etc.).
- Executed movements are never deleted. A reversal creates one compensating
  movement (`reversal_of`), only once; purchase receipts cannot be reversed
  individually.

### BOMs and boards

- BOM import is direct: the user provides the revision, the board name is
  inferred from the file name when omitted, and the board is created if
  missing. Do not require the board to be registered first.
- A revision used by a build is immutable (except for linking orphan lines to
  catalog parts). Versioning the BOM versions the board.
- Deletion is per revision; the board is removed only when no revision remains.

### Purchases

- Status (`waiting`/`executed`) changes only manually; receipts do not
  recalculate it.
- Views show only lines still missing, including approved substitutes.
- Stock can be received without a purchase order.
- Lists that are `executed` or have receipts cannot be deleted.

### Builds

- A purchase list is generated only when components are actually short.
- Planning, reservation, and consumption use the original part first, then the
  approved substitutes.
- Loss components are picked from a list of the build's BOM parts, never typed
  freely.

## Interfaces

### General

- All user-visible text exists in `en` and `pt-BR` and honors `Language`.
- Database, file, parsing, and validation failures go through
  `AppError`/`Result`; never hide errors behind a silent fallback.

### TUI

- Guided flows with selectable tables and visible shortcuts; do not require the
  user to memorize commands or IDs.
- `Esc` goes back one level and keeps the selected row.
- The terminal must be restored on every exit path.
- **Always verify the rendered TUI output**, not just domain or CLI output. Use
  tests with `ratatui::backend::TestBackend` and check the buffer contents, or
  run the TUI.

### Web

- The CSP forbids inline scripts and styles: use `web/app.js` and `web/app.css`.
- Keep the model of tables, action bar, per-row menu, and modals.
- Keep the origin check on `POST`, the optional token (`PARTNEST_WEB_TOKEN`),
  and the default bind to `127.0.0.1`.
- Do not introduce Node or bundlers.

## Offline and security

- Everything works without internet; distributor lookup is optional and only
  applies results with an exact MPN match.
- Never commit `.env`, API keys, OAuth tokens, or databases.
- `data/` holds the user's real data. Back it up before changing it and do not
  use it in tests.

## Testing and delivery

- Tests live in their own module (`mod tests`), use temporary SQLite, and
  assert user-visible messages or persisted state.
- Update documentation when behavior changes.
- Commit only when asked.
