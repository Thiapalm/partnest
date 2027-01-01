# PartNest

Offline-first manager for electronic components, stock, boards,
purchase lists, and builds. The project is a single-binary Rust application
that uses local SQLite and offers CLI, TUI, and Web interfaces.

## Requirements

- Rust stable
- SQLite is not required on the system: the project uses the SQLite library
  bundled by `rusqlite`

## Building

```bash
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --all -- --check
```

To generate an optimized build:

```bash
cargo build --release --locked
```

## Quick start

Initialize a data directory and open the TUI:

```bash
cargo run -- --data-dir ./data init
cargo run -- --data-dir ./data tui
```

The data directory contains the `partnest.db` database, backups, and the local
Digi-Key authentication tokens. Use `--data-dir` to keep separate databases.

Verify the installation:

```bash
cargo run -- --data-dir ./data doctor
```

## Interfaces

### CLI

```bash
cargo run -- --help
cargo run -- --data-dir ./data list-parts
cargo run -- --data-dir ./data part-show --part PART-001
cargo run -- --data-dir ./data stock
```

Import stock entries in bulk:

```bash
cargo run -- --data-dir ./data stock-import --file ./stock.csv
cargo run -- --data-dir ./data stock-import --file ./stock.xml
```

The CSV uses the `part_number`, `quantity`, and `location` columns; `lot`,
`unit_cost`, and `source` are optional. The XML uses items with equivalent
attributes, for example:

```xml
<stock>
  <item part_number="PART-001" quantity="10" location="Gaveta A1"
        lot="LOT-1" unit_cost="0.25" />
</stock>
```

`part_number`, `company_part_number`, and `manufacturer_part_number` can be
used as identifiers. Each row creates a separate stock entry.

Export all components to CSV, using the same columns as the main TUI table
plus the `symbol` column:

```bash
cargo run -- --data-dir ./data export \
  --format csv --output ./components.csv
```

Import components from that CSV:

```bash
cargo run -- --data-dir ./data part-import --file ./components.csv
```

The required columns are `part_number`, `company_part_number`,
`manufacturer`, `manufacturer_part_number`, and `description`. `category`,
`value`, `unit`, `footprint`, `symbol`, and `datasheet` are optional.

### TUI

```bash
cargo run -- --data-dir ./data tui
```

On the Parts tab, use `/` to search, `A` to add, `E` to edit, `V` to view,
`X` to import CSV, `l` to add an alias, `g` to add a tag, and `x` to export the
table to CSV. The TUI offers guided flows for the catalog, stock, BOMs,
purchases, and builds. On the Stock tab, use `X` to import CSV/XML and `x` to
export the table to CSV.

### Web

Start the local service:

```bash
cargo run -- --data-dir ./data daemon --bind 127.0.0.1 --port 8080
```

Then go to <http://127.0.0.1:8080>. The service stays local by default and
uses the same database as the TUI. Search on `/parts`, `/stock`, and
`/movements` (and on the `GET /api/v1/parts?search=`,
`/api/v1/stock?search=`, and `/api/v1/movements?search=&type=` APIs) uses the
same criteria as the catalog: identifiers, manufacturer, description,
category, value/unit/footprint, symbol, aliases, tags, and parameters; on
`/movements` the search also covers location, reason, source, and purchase
data, and `type` filters by `purchase`, `receipt`, `issue`, `transfer`, or
`build-consumption`.

The Web interface follows the TUI screen model: each screen combines a
selectable table with an action bar made of buttons (action forms open in
dialogs/modals, with no free-form CLI command field). Each row's actions are in
a dropdown menu (`⋯`) at the end of the row, with simple actions and access to
edit forms in a dialog, keeping row heights uniform and avoiding inline forms
in the tables. The actions cover component creation/import/export, component
metadata, all stock operations (including history, reconciliation, report,
balance/lot deletion, and transfer), boards/BOMs (view, check, report,
generate purchase list, and import CSV/XML by path or upload), builds (plan,
prepare, reserve, consume, loss, cancel, status, delete, and report),
movements (filter, list query, status, and reversal), JSON/CSV/stock export,
backup, and restore.

In the Web interface, `/` focuses the screen search, `1`–`5` switch between
Parts, Stock, Boards and BOMs, Builds, and Movements (`p`, `s`, `b`, and `m`
are direct shortcuts), `a` focuses the action bar, `r` refreshes, `d` returns
to the dashboard, `?` opens help, `Esc` closes menus/dialogs, and the
arrows/`Home`/`End` select rows (`Enter` or double-click opens the item).
Tables can be sorted by their headers (action columns are not sortable); the
light/dark theme is at the top; the status bar shows the current state. After
an action, the Back link reuses the screen's last URL in the browser session,
preserving filters, page, and selection.

The `/parts`, `/stock`, and `/movements` Web listings are paginated with
Previous/Next navigation that preserves the filters, and the
`GET /api/v1/parts`, `/api/v1/stock`, and `/api/v1/movements` APIs return the
envelope
`{"items": [...], "page": 1, "page_size": 25, "total": 0, "total_pages": 1}`.
`page` is 1-based and is capped at the last page when it goes past the end;
`page_size` defaults to 25 and is limited to the range 1..=100. The OpenAPI
document at `/api/v1/openapi.json` documents all routes, request/response
schemas, filter and pagination parameters, and success/error responses.

By default, the server listens only on `127.0.0.1`. For remote access, run it
behind a reverse proxy with HTTPS and set `PARTNEST_WEB_TOKEN`; the token is
accepted as Bearer/Basic on the API and as Basic in the browser (any user name,
password equal to the token) and then protects all routes, including assets,
`/health`, and the API. Example:

```bash
PARTNEST_WEB_TOKEN='troque-este-token' \
  cargo run -- --data-dir ./data daemon --bind 127.0.0.1 --port 8080
```

`POST` mutations reject an `Origin` from another host and
`Sec-Fetch-Site: cross-site` (origin-based CSRF protection), and responses send
a CSP without inline scripts/styles, `X-Frame-Options: DENY`,
`X-Content-Type-Options: nosniff`, and `Referrer-Policy: no-referrer`. Without
a token, the interface remains open for local use; do not expose the server
directly on a network without a token and TLS.

## BOMs and builds

Import KiCad BOMs and check availability:

```bash
cargo run -- --data-dir ./data bom import \
  --revision A --file ./nanolink-bom.csv

cargo run -- --data-dir ./data bom check \
  --board nanolink --revision A
```

The import is direct: the revision is provided by the user and the board name
is inferred from the file name (`nanolink-bom.csv` produces `nanolink`). If the
board does not exist yet, it is created automatically. A new revision keeps the
previous revisions; a revision that has already been used cannot be changed.

The build workflow lets you plan, reserve, consume stock, record losses, and
cancel orders. When components are short, PartNest can generate a purchase
list. Planning, reservation, and consumption take into account the approved
substitutes of the BOM lines, consuming the original component first and then
the substitutes. Manual status changes follow `planned` → `reserved` →
`in_progress`/`completed` (with `reserved` able to go straight to `completed`);
reserving validates the available stock, and completing requires and consumes
the remaining reservations, deducting already recorded losses from the
remaining demand, and rejecting missing/extra reservations, skips/regressions,
and terminal states.

Stock receipts accept an optional unit cost and stock issues accept an optional
reason in the CLI, TUI, Web, and API; when omitted in the Web interface, `web`
is recorded as the source/reason. The status of purchase lists
(`waiting`/`executed`) is changed only manually and is not recalculated by
receipts or line edits; `bom purchase-show` lists only lines that are still
missing. On the purchase list page (`/bom/purchase-list`), you can change the
status, delete `waiting` lists, and link orphan lines to a catalog component
directly, with propagation to the BOM and the other orphan lines of the
revision (even in immutable revisions).

Reversing stock movements (`stock-movement-delete`, the Reverse action in the
Web interface and `D` on Movements in the TUI) preserves the original entry and
records an inverse compensating movement linked by `reversal_of`, visible in
the history, the JSON export, and the API along with `reversed_by`. Each
movement can be reversed once; the compensation cannot be reversed, and
purchase receipts remain blocked from individual reversal. When reversing an
issue, the recreated lot keeps the quantity and cost, but not the original lot
code.

## Distributor lookup

Online lookups are optional. Manual entry keeps working without internet or
credentials.

### Digi-Key

Configure:

```bash
export DIGIKEY_CLIENT_ID='...'
export DIGIKEY_CLIENT_SECRET='...'
```

The OAuth flow saves the tokens locally in the data directory. The production
API is used by default; `DIGIKEY_API_BASE_URL` can change the endpoint.

### Farnell

Configure:

```bash
export FARNELL_API_KEY='...'
export FARNELL_STORE_ID='pt.farnell.com'
```

### Mouser Electronics

Configure:

```bash
export MOUSER_API_KEY='...'
```

The lookup order is Digi-Key, Farnell, and Mouser; unconfigured providers are
skipped. Results are only considered when the returned MPN matches the one
searched. Imported data may include manufacturer, description, category,
footprint, parameters, and URL references.

Lookup is available in all interfaces:

- **TUI:** when adding/editing a component, it fills in the form fields for
  review before saving.
- **CLI:** `part-lookup --mpn MPN` shows the proposal without changing the
  catalog; `part-enrich --part IDENTIFIER` queries the configured distributors
  and applies the exact proposal, or accepts explicit reviewed fields (`--mpn`,
  `--distributor`, `--manufacturer`, `--description`, `--category`,
  `--footprint`, `--datasheet-url`, `--product-url`, `--reference-description`,
  and the repeatable `--parameter NAME=VALUE`) to apply without a new lookup.
- **Web:** the component detail page (`/parts/view`) lets you look up via
  `/parts/lookup`, review/edit the fields, and apply at `/parts/enrich`.
- **API:** `GET /api/v1/distributors/lookup?mpn=MPN` returns the proposal as
  JSON without changing the catalog; `POST /api/v1/parts/enrich` applies the
  reviewed fields.

Without an exact match nothing is changed; if all configured providers fail,
the lookup returns an error with the reasons.

Never commit API keys, OAuth tokens, or credential files to version control.

## Database and backups

Create a backup with the application command:

```bash
cargo run -- --data-dir ./data backup --output ./backup.db
```

Each time the database is used, PartNest creates at most one daily backup at
`backups/partnest-YYYY-MM-DD.db` (in local time, with a WAL checkpoint before
the copy). You can also restore a backup using the `restore` command: in the
Web interface, the Restore dialog in the top bar and the dashboard let you
choose a daily backup or provide another path; in the TUI, `a` → Restore backup
lists the daily backups or offers to provide another path. Before replacing the
database, `restore` writes an automatic
`partnest.pre-restore-<timestamp>.db` backup; there is no automatic cleanup of
these files yet. Make copies before maintenance operations and confirm the
database integrity after restoring.

## Architecture

- `src/catalog.rs`: components, manufacturers, aliases, tags, parameters, and
  references
- `src/inventory.rs`: stock, lots, locations, movements, and costs
- `src/bom.rs`: boards, revisions, BOMs, purchases, and receiving
- `src/build.rs`: planning, reservations, consumption, and losses
- `src/transfer.rs`: export, backup, and restore
- `src/tui.rs`: terminal interface
- `src/web.rs`: Web server, API, and local presentation
- `src/digikey.rs`, `src/farnell.rs`, `src/mouser.rs`: lookup integrations

Business rules are shared between CLI, TUI, and Web and remain centered in the
domain modules.

## License

MIT OR Apache-2.0
