# PartNest Use Cases

This document describes PartNest usage scenarios from the user's point of view,
based on the behavior currently implemented in the code (CLI, TUI, Web, and
local API). The goal is to allow review of correctness and completeness: each
case lists actor, preconditions, main flow, rules/limitations, expected result,
and the interfaces that expose it.

The final sections consolidate an availability matrix by interface and a list
of observed points of attention and gaps.

## Conventions

- **CLI**: commands run through `partnest [--data-dir DIR] [--lang LANG] ...`.
- **TUI**: terminal interface started by `partnest tui`. The action panel shows
  the screen shortcuts; `a` opens an interactive menu with the screen and global
  actions, `?`/`F1` displays contextual help, and the `:` palette runs equivalent
  CLI commands (except `tui`) inside the TUI. Keys `1..5` switch only between
  screens.
- **Web**: local HTTP interface served by `daemon` or `serve`. Each screen
  combines a selectable table with an action bar of buttons (forms open in
  dialogs/modals, with no free-form CLI command field), search, sorting by
  header, status bar, and light/dark theme; `?` displays the shortcuts (`/`
  search, `1`–`5` and `p`/`s`/`b`/`m` screens, `a` actions, `r` refresh, `d`
  dashboard, arrows/`Home`/`End`/`Enter` in the table).
- **API**: JSON endpoints under `/api/v1/*` of the same local server.
- **—**: operation not directly exposed in that interface. It may exist in the
  domain or in another interface.
- Quantities are positive decimal numbers; most flows use integer quantities in
  practice, but the domain validates only `> 0`.
- A component identifier can be `company_part_number`, `part_number`,
  `manufacturer_part_number`, or an alias, in that priority order, depending on
  the flow.

## Actors

- **Bench operator/engineer**: maintains the catalog, stock, boards, and BOMs and
  runs builds.
- **Buyer**: tracks purchase lists, receives items, and checks shortages.
- **Local administrator**: initializes the database, runs the server, exports,
  backs up and restores, and chooses the language/data directory.
- **Integrator/automation**: consumes the local API and/or CLI scripts.

## Operational flow overview

1. Initialize the local database (`init`) and open the TUI or Web interface.
2. Register/import components in the catalog.
3. Record or import stock entries by location and lot.
4. Create a board and import the KiCad BOM (CSV or XML) into a revision.
5. Check BOM availability and cost.
6. Prepare the build: if there is stock, reserve it; if anything is missing,
   create a `planned` order and a linked purchase list.
7. Receive the missing purchases into stock.
8. Consume the build components, record losses, and upon completion add the
   assembled board to stock (optional).
9. Check stock, BOM, build, and movement reports.
10. Export data and generate backups periodically.

---

## 1. Administration and local operation

### UC-ADM-01 — Initialize and diagnose the local database

- **Actor:** Local administrator.
- **Preconditions:** Access to the data directory filesystem.
- **Main flow:**
  1. Run `init` to create the directory, open the local SQLite database, and
     apply migrations.
  2. Run `doctor` to check that the database exists and how many migrations have
     been applied.
  3. Optionally check `version` or `--help`.
- **Rules and limitations:**
  - The default directory is `PARTNEST_DATA_DIR`, then
    `$XDG_DATA_HOME/partnest`, then `$HOME/.local/share/partnest`, and finally
    `./data`; `--data-dir` overrides the choice.
  - `doctor` requires an existing database and fails if it has not been
    initialized.
  - The database uses `PRAGMA foreign_keys = ON`.
- **Expected result:** Database initialized and intact; `doctor` reports
  `PartNest database OK` with the number of migrations.
- **Interfaces:** CLI (`init`, `doctor`, `version`, `--help`).

### UC-ADM-02 — Start interfaces and choose the language

- **Actor:** Local administrator / operator.
- **Preconditions:** Database initialized or permission for `serve`/`daemon` to
  initialize it.
- **Main flow:**
  1. Start the TUI with `tui`.
  2. Or start the local service with `daemon` or `serve`, optionally with
     `--bind` and `--port` (default `127.0.0.1:8080`).
  3. Access the Web interface and `/health`/`/api/v1/health`.
- **Rules and limitations:**
  - Accepted languages: `en`, `en-US`, `C`, `pt`, `pt-BR`, `pt_BR`; `--lang`
    overrides detection through the `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, and
    `LANG` variables.
  - `daemon` and `serve` initialize the database, if needed, before starting the
    server.
  - The TUI runs `:` palette commands against the same database and language and
    applies pending migrations when loading/refreshing data.
  - The Web server listens on `127.0.0.1` by default. For remote use, it must sit
    behind a TLS reverse proxy with `PARTNEST_WEB_TOKEN` set; the token is
    accepted as Bearer/Basic on the API and as Basic in the browser (any user
    name, password equal to the token) and protects all routes, including
    assets, `/health`, and the API. Without a token, it remains open for local
    use.
  - `POST` mutations reject an `Origin` from another host and
    `Sec-Fetch-Site: cross-site`; responses include a CSP without inline
    scripts/styles, `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`,
    and `Referrer-Policy: no-referrer`.
- **Expected result:** TUI or Web available in the chosen language, using the
  selected data directory; `/health` returns `ok`.
- **Interfaces:** CLI (`tui`, `daemon`, `serve`), TUI, Web, API (`/health`).

### UC-ADM-03 — Export data and tables

- **Actor:** Local administrator / integrator.
- **Preconditions:** Existing database; output path provided.
- **Main flow:**
  1. Run `export --format json --output file.json` to export all data as JSON.
  2. Run `export --format csv --output components.csv` to export the catalog as
     CSV.
  3. Run `export --format stock-csv --output stock.csv` to export balances as
     CSV.
- **Rules and limitations:**
  - JSON (`format: "partnest-json"`, `version: 2`) includes the catalog, aliases,
    parameters, tags, references, balances, lots, movements, boards/BOMs,
    substitutes, purchase lists/lines/receipts, orders, reservations, and build
    consumptions/losses.
  - The catalog CSV uses the columns `part_number`, `company_part_number`,
    `manufacturer`, `manufacturer_part_number`, `description`, `category`,
    `value`, `unit`, `footprint`, `symbol`, and `datasheet`.
  - The stock CSV uses `part_number`, `location`, `quantity_on_hand`,
    `quantity_reserved`, `quantity_available`, `company_part_number`,
    `manufacturer_part_number`, `value`, and `unit`.
  - In the Web interface, the Export data dialog in the top bar and the
    dashboard accept `json`, `csv` (components), and `stock-csv` (stock); the
    Components and Stock screens also expose the Export CSV button in the action
    bar. The API exposes `POST /api/v1/export` with the same formats. In the TUI,
    `x` exports components/stock CSV; the `a` menu → Export JSON opens the JSON
    export wizard, and the `:` palette accepts the full `export` command.
- **Expected result:** File written to the provided path and a confirmation
  message.
- **Interfaces:** CLI (`export`), TUI (`x` on the components/stock screens,
  `a` → Export JSON and `:`), Web (`/export`), API (`POST /api/v1/export`).

### UC-ADM-04 — Generate a backup and restore the database

- **Actor:** Local administrator.
- **Preconditions:** For backup, an existing database. For restore, a valid
  PartNest backup file.
- **Main flow:**
  1. Run `backup --output path.db` to copy the current database (with a WAL
     checkpoint before the copy).
  2. Run `restore --input path.db` to replace the local database with the
     backup; if a local database already exists, the system first creates an
     automatic backup `partnest.pre-restore-<timestamp>.db` in the data
     directory.
- **Rules and limitations:**
  - `restore` validates whether the file contains the `_partnest_migrations`
    table; files that are not PartNest databases are rejected.
  - Before replacing the database, `restore` performs a WAL checkpoint, copies
    the current database to the automatic backup, and removes the `-wal`/`-shm`
    sidecars; then it copies the chosen backup and reapplies migrations.
  - When opening/initializing/using the database, the system automatically
    creates a daily backup at `backups/partnest-YYYY-MM-DD.db` (once per day, in
    local time, with a WAL checkpoint before the copy); existing daily backups
    are not overwritten.
  - The `restore` message reports the path of the automatic backup generated;
    there is no automatic retention/cleanup policy for daily or pre-restore
    backups.
  - In the Web interface, backup/restore are in the dashboard and in the top
    bar buttons: you can restore by choosing a daily backup from the list or by
    providing another path (with confirmation), and the response returns the
    domain message; the API exposes `POST /api/v1/backup` and
    `POST /api/v1/restore` with the same rules. In the TUI, the `a` menu exposes
    Backup and Restore backup; when daily backups exist, Restore backup lists
    them for selection, confirms replacing the database, and offers "Enter
    another path..." for the manual wizard. The `:` palette also accepts the
    equivalent commands (`backup`/`restore`).
- **Expected result:** Backup created or database restored with the confirmation
  message and, when applicable, the path of the previous automatic backup.
- **Interfaces:** CLI (`backup`, `restore`), TUI (`a` → Backup/Restore backup
  and `:`), Web (`/backup`, `/restore`), API (`POST /api/v1/backup`,
  `POST /api/v1/restore`).

### UC-ADM-05 — Check the dashboard and indicators

- **Actor:** Operator / administrator.
- **Preconditions:** Database initialized.
- **Main flow:**
  1. In the Web interface, open `/` to see the module cards and counters:
     components, items with available stock, `waiting` purchase lists, and
     active build orders (`planned`, `reserved`, `in_progress`).
  2. In the TUI, press `d` to open the summary with counters and shortcuts.
- **Rules and limitations:** The dashboard is read-only; it does not replace the
  detailed stock, BOM, and build reports.
- **Expected result:** Quick view of the current database numbers.
- **Interfaces:** TUI (`d`), Web (`/`), API — (there are specific report
  endpoints).

### UC-ADM-06 — Consume the local API

- **Actor:** Integrator/automation.
- **Preconditions:** Local server running.
- **Main flow:**
  1. Check `GET /api/v1/health` and `GET /api/v1/openapi.json`.
  2. Query the catalog/stock with `GET /api/v1/parts?search=...&page=...&page_size=...`
     and `GET /api/v1/stock?search=...`, and the consolidated feed with
     `GET /api/v1/movements?search=...&type=...`, using the same pagination.
  3. Query reports with `GET /api/v1/reports/stock`,
     `GET /api/v1/boms/check?board=...&revision=...`, and
     `GET /api/v1/boms/report?board=...&revision=...`.
  4. Manage the catalog with `POST /api/v1/parts`, `/parts/update`,
     `/parts/delete`, `/parts/import`, `/parts/aliases`,
     `/parts/parameters`, `/parts/tags`, `/parts/references`, and the respective
     `/update` and `/delete` routes.
  5. Query distributors with `GET /api/v1/distributors/lookup?mpn=...` (without
     changing the catalog) and apply the reviewed data with
     `POST /api/v1/parts/enrich`.
  6. Manage stock with `POST /api/v1/stock/in`, `/stock/out`, `/stock/move`,
     `/stock/import`, `/stock/balance-delete`, `/stock/lot-delete`,
     `/stock/movement-delete`, plus `GET /api/v1/stock/reconcile`,
     `/stock/history?part=...`, and `/reports/stock`.
  7. Manage boards/BOMs with `POST /api/v1/boards`, `/boards/update`,
     `/boards/delete`, `/boms/import`, `/boms/import-xml`,
     `/boms/purchase-lists`, `/boms/lines/update`, `/boms/lines/delete`,
     `/boms/lines/link`, `/boms/substitutes`, and queries `GET /boards`,
     `/boms/contents`, `/boms/check`, and `/boms/report`.
  8. Manage purchases with `POST /api/v1/purchases/manual`, `/lines/update`,
     `/status`, `/receive`, `/delete`, and query `GET /purchases/show`.
  9. Manage builds with `GET /api/v1/builds/plan` and `POST /builds/prepare`,
     `/reserve`, `/consume`, `/loss`, `/cancel`, `/status`, `/delete`, plus
     `GET /api/v1/builds/report`.
  10. Export/back up/restore with `POST /api/v1/export`, `/backup`, and
      `/restore`.
- **Rules and limitations:**
  - The API covers registration, import, maintenance, distributor lookup,
    purchases, builds, and export/backup/restore; component and balance search
    uses the same broad catalog criteria, and `GET /api/v1/movements` exposes the
    consolidated feed with `search` and `type` filters.
  - Operation responses return JSON with `message`; reports return the domain
    text in `message`, `report`, or `plan`. Paginated listings
    `GET /api/v1/parts`, `/api/v1/stock`, and `/api/v1/movements` return
    `{"items": [...], "page": 1, "page_size": 25, "total": N, "total_pages": P}`.
  - `page` is 1-based and values below 1 become 1; values beyond the last page
    are capped at the last page. `page_size` defaults to 25 and is limited to the
    range 1..=100. Empty listings return `page=1`, `total=0`, and
    `total_pages=1`.
  - The OpenAPI document at `/api/v1/openapi.json` documents all API routes,
    methods, descriptions, query parameters (including `search`, `type`, `page`,
    and `page_size`), request and success/error response schemas, including the
    `symbol` field and paginated envelopes.
  - The API shares the server protection: it listens locally by default and,
    when `PARTNEST_WEB_TOKEN` is set, requires Bearer/Basic on all routes;
    mutations also reject cross-origin requests.
- **Expected result:** Data returned as JSON or operation applied with a success
  message.
- **Interfaces:** API.


### UC-ADM-07 — Operate the Web interface through tables and the action bar

- **Actor:** Operator / local or authenticated remote administrator.
- **Preconditions:** Web server running and database initialized.
- **Main flow:**
  1. Navigate through the dashboard (`/`), Components (`/parts`), Stock
     (`/stock`), Movements (`/movements`), Boards and BOMs (`/boards`), and
     Builds (`/builds`) through the sidebar or the top tabs.
  2. Select a table row with a click or arrows/`Home`/`End`; use `Enter` or
     double-click to open the item. Clicking the header sorts the table locally
     (action columns are not sortable).
  3. Open the row actions through the `⋯` dropdown menu (a single button per
     row): direct actions such as open/edit/delete/reverse/change status and
     buttons that open edit forms in a dialog/modal, keeping rows at a uniform
     height. Use the action bar buttons to open each screen form in a
     dialog/modal; all registration, maintenance, import/export, reconciliation,
     reporting, purchasing, build, backup, and restore actions are available in
     the row menus, in the buttons of the corresponding screens, or in the top
     bar (Export JSON, Backup, Restore).
  4. Focus the screen search with `/` (or through the search field), filter/page,
     and run the action; confirm destructive operations (deletions and restore)
     in the confirmation dialog. After the action, use Back to return to the
     screen's last URL in the session, preserving filters, page, and selection.
  5. Toggle the light/dark theme at the top and check shortcuts with `?` (or the
     Help button); `r` reloads the screen and `a` focuses the action bar.
- **Rules and limitations:**
  - The action bar displays buttons; there is no field for typing free-form CLI
    commands in the Web interface. Row actions are in `⋯` dropdown menus (closed
    with `Esc`, a click outside, or scrolling), positioned in the viewport so
    they are not clipped by horizontal/vertical table scrolling; without JS, the
    native `<details>` still opens the menu.
  - The selection and the screen's last URL are stored in the browser's
    `sessionStorage`; header sorting is local and does not change the persisted
    order.
  - Protection for remote access follows UC-ADM-02: use a token and TLS; without
    a token the server is intended for local use.
- **Expected result:** All operations accessible through buttons and row menus
  on table screens, with uniform rows and preserved filters, pagination,
  selection, and status feedback.
- **Interfaces:** Web.

---

## 2. Component catalog

### UC-CAT-01 — Register a component manually

- **Actor:** Operator.
- **Preconditions:** Database initialized.
- **Main flow:**
  1. Fill in the required fields: `part_number`, `company_part_number`,
     `manufacturer`, `manufacturer_part_number`, and `description`.
  2. Optionally provide `category`, `value`, `unit`, `footprint`, `symbol`,
     currency, alias, tag, parameter, and reference.
  3. Save the component.
- **Rules and limitations:**
  - `part_number` and `company_part_number` must be unique in the catalog.
  - The manufacturer is created automatically if it does not exist yet.
  - The `add-part` CLI accepts the main and optional fields; in the TUI/Web the
    registration also allows including an alias, tag, parameter, and reference
    in the same flow.
  - The default currency is `BRL` when omitted.
  - The `symbol` field is accepted in all registration/edit interfaces (CLI
    `add-part --symbol`/`part-update --symbol`, TUI, Web, and API), in CSV
    import, displayed in `list-parts`/`part-show` and in the Web tables/details,
    included in CSV and JSON exports, and covered by the broad search.
- **Expected result:** Component created and available for search and stock.
- **Interfaces:** CLI (`add-part`), TUI (`A` on the Components screen), Web
  (`/parts` → `/parts/add`), API (`POST /api/v1/parts`).

### UC-CAT-02 — Import components from CSV

- **Actor:** Operator / administrator.
- **Preconditions:** CSV file with a header and at least one row.
- **Main flow:**
  1. Run `part-import --file components.csv`, use `X` in the TUI (Components
     screen), the path/upload form at `/parts`, or
     `POST /api/v1/parts/import` with `{"file": "..."}`.
  2. The system validates each row and creates manufacturers and components in a
     transaction.
- **Rules and limitations:**
  - Required columns: `part_number`, `company_part_number`, `manufacturer`,
    `manufacturer_part_number`, and `description`.
  - Optional: `category`, `value`, `unit`, `footprint`, `symbol`, `datasheet`.
  - `datasheet` creates a reference of type `datasheet` with a URL.
  - Headers accept normalized variations (for example, `part` for
    `part_number`, `company_part`, and `mpn`).
  - If a row fails, the entire import is rolled back and the message reports the
    row and the error.
- **Expected result:** All valid components imported and a message with the
  count.
- **Interfaces:** CLI (`part-import`), TUI (`X` or `:`), Web
  (`/parts/import`, `/parts/import-upload`), API (`POST /api/v1/parts/import`).

### UC-CAT-03 — List, view, and search components

- **Actor:** Operator.
- **Preconditions:** Catalog with components (or an empty database, for an empty
  listing).
- **Main flow:**
  1. List with `list-parts` or through the Components screen of the TUI/Web.
  2. View details with `part-show --part IDENTIFIER` (`V`/Enter in the TUI or
     `Open` in the Web interface), including aliases, tags, parameters, and
     references.
  3. Search with `search` in the CLI, `/` in the TUI, the search field on
     `/parts` in the Web interface, or `GET /api/v1/parts?search=` in the API,
     filtering by text, number, company code, MPN, tag, or parameter
     (`NAME=VALUE`).
- **Rules and limitations:**
  - Text search covers component fields, manufacturer, description, category,
    value, unit, footprint, symbol, aliases, tags, and parameters; the result
    includes symbol and the datasheet/reference URL when present.
  - The `--parameter` search requires the `NAME=VALUE` format.
  - In the TUI, `/` on the Components screen runs the broad search
    (`search_parts`) and replaces the listing; on the other screens `/` only
    filters the already loaded rows locally (on the Stock screen this does not
    reach manufacturer, alias/tag/parameter).
  - The Web `/parts` screen has `search` and pagination with
    Previous/Next navigation preserving the filter; `/stock` and
    `GET /api/v1/stock?search=` reuse the same catalog search criteria used in
    `GET /api/v1/parts?search=` and `search_parts`; components without a balance
    do not appear on `/stock`.
  - The Web `/movements` screen offers search (`search`), type filter (`type`),
    and pagination preserving the filters. Web and API pagination uses `page`
    (1-based, capped at the last page when it goes past the end) and `page_size`
    (default 25, range 1..=100).
- **Expected result:** Filtered list or table and complete details of the
  selected component.
- **Interfaces:** CLI (`list-parts`, `part-show`, `search`), TUI (`1`, `/`, `V`),
  Web (`/parts`, `/parts/view`), API (`GET /api/v1/parts`).

### UC-CAT-04 — Edit the component's main data

- **Actor:** Operator.
- **Preconditions:** Existing component.
- **Main flow:**
  1. Select the component and open editing.
  2. Change the desired fields and save.
- **Rules and limitations:**
  - Unique identifiers continue to be validated.
  - In the CLI, `part-update` requires only the identifier
    (`--part`/`--identifier`); fields not provided are preserved, including the
    current currency. To clear an optional field (category, value, unit,
    footprint, symbol), provide it empty.
  - In the Web interface, editing updates the main data; aliases, parameters,
    tags, and references have their own add/update/delete forms, and the
    component detail offers deleting the component itself. In the API, omitted
    optional fields and currency are also preserved.
  - In the TUI, the editor allows navigating through fields, editing, and also
    managing linked actions (adding/editing/deleting aliases, parameters, tags,
    and references); when saving, it submits the current field values
    (including empty optional fields to clear them) and preserves the current
    currency.
- **Expected result:** Component updated and visible with the new data.
- **Interfaces:** CLI (`part-update`), TUI (`E`), Web (`/parts/view` and
  `/parts/update`), API (`POST /api/v1/parts/update`).

### UC-CAT-05 — Manage aliases, parameters, and tags

- **Actor:** Operator.
- **Preconditions:** Existing component.
- **Main flow:**
  1. Add or update an alias by providing value and type (`datasheet`, `other`,
     etc.; default `other`).
  2. Add or update a parameter with name, value, and optional unit and
     tolerance.
  3. Add or update a tag (replacing the old tag with the new one).
  4. Delete an alias/parameter by `id` or a tag by value, always linked to the
     provided component.
- **Rules and limitations:**
  - Aliases and tags are unique per component according to the database
    constraint.
  - An updated alias is located by `id` and must belong to the provided
    component.
  - An updated parameter also requires `id` and a link to the component.
  - Deletions are scoped to the component: `alias delete --id ID --part
    COMPONENT`, `parameter delete --id ID --part COMPONENT`, and `tag delete
    --part COMPONENT --tag TAG`; a missing record or a record from another
    component is rejected.
  - In the CLI there are `alias add/update/delete`, `parameter add/update/delete`,
    and `tag add/update/delete`; in the TUI there are guided actions (`l`, `g`,
    etc.), deletion options in the component editor (with confirmation), and the
    `:` palette; in the Web interface there are routes `/aliases/add`,
    `/parts/alias/update`, `/parts/alias/delete`, `/parameters/add`,
    `/parts/parameter/update`, `/parts/parameter/delete`, `/tags/add`,
    `/parts/tag/update`, and `/parts/tag/delete`. The API exposes
    `/api/v1/parts/aliases`, `/aliases/update`, `/aliases/delete`,
    `/parameters`, `/parameters/update`, `/parameters/delete`, `/tags`,
    `/tags/update`, and `/tags/delete`.
- **Expected result:** Metadata updated/deleted and displayed in `part-show` and
  search.
- **Interfaces:** CLI (`alias`, `parameter`, `tag`), TUI (actions/palette and
  component editor), Web (forms in the component detail), API
  (`POST /api/v1/parts/aliases|parameters|tags` and `/update`/`/delete`).

### UC-CAT-06 — Manage references

- **Actor:** Operator.
- **Preconditions:** Existing component.
- **Main flow:**
  1. Add a reference with type, title, and at least a URL or local path;
     description is optional.
  2. Update a reference by `id` linked to the component.
  3. Delete a reference by `id` linked to the component.
- **Rules and limitations:**
  - Every reference requires `url` or `local_path`.
  - Update and deletion require the reference to belong to the provided
    component (`reference delete --id ID --part COMPONENT`).
  - When deleting the link to the component, the record in
    `catalog_references` is only removed if it is no longer linked to another
    component.
  - The Web interface offers adding in the component detail, updating through
    `/parts/reference/update`, and deleting through `/parts/reference/delete`;
    the TUI offers the delete action in the component editor with confirmation.
- **Expected result:** Reference listed in the component detail and kept in
  exports while linked.
- **Interfaces:** CLI (`reference add/update/delete`), TUI (wizard/palette and
  component editor), Web (`/references/add`, `/parts/reference/update`,
  `/parts/reference/delete`), API (`POST /api/v1/parts/references`,
  `/references/update`, `/references/delete`).

### UC-CAT-07 — Enrich a component with distributor data

- **Actor:** Operator with configured credentials.
- **Preconditions:** MPN provided; credentials through environment variables for
  at least one distributor (`DIGIKEY_CLIENT_ID`/`DIGIKEY_CLIENT_SECRET`,
  `FARNELL_API_KEY`, or `MOUSER_API_KEY`). The integration is optional, and
  manual registration continues to work offline.
- **Main flow:**
  1. Query without changing the catalog:
     - CLI: `part-lookup --mpn MPN` displays the proposal or the reason for no
       match.
     - Web: in the component detail (`/parts/view`), the "Lookup distributors"
       form calls `/parts/lookup` and opens a review page with editable returned
       fields.
     - API: `GET /api/v1/distributors/lookup?mpn=MPN` returns `mpn`, `matched`,
       `proposal` (distributor, MPN, manufacturer, description, category,
       footprint, URLs, and parameters), and `attempts` with the result of each
       configured distributor.
     - TUI: when providing the MPN in the registration/edit wizard, the returned
       fields are filled in the form itself for review before saving.
  2. The query order is Digi-Key → Farnell → Mouser; unconfigured providers are
     skipped, and errors from one provider do not prevent trying the next ones.
  3. A result is only accepted when the returned MPN matches the searched one
     (`matches_mpn` rule: equality ignoring case or a supplier suffix after
     `-`/`,`); otherwise, the query proceeds to the next provider and records
     the reason.
  4. Apply explicitly after review:
     - CLI: `part-enrich --part IDENTIFIER` performs the query again for the
       component MPN and applies the matching proposal. It also accepts explicit
       reviewed fields to apply directly without a new query: `--mpn`,
       `--distributor`, `--manufacturer`, `--description`, `--category`,
       `--footprint`, `--datasheet-url`, `--product-url`,
       `--reference-description`, and `--parameter NAME=VALUE` (repeatable).
     - TUI: finish the wizard/save the component with the reviewed fields.
     - Web: review/edit the fields on the page opened by `/parts/lookup` and
       confirm in "Apply reviewed data" (`POST /parts/enrich`).
     - API: send the reviewed fields in `POST /api/v1/parts/enrich` (`part`,
       `mpn`, `distributor`, manufacturer, description, category, footprint,
       URLs, reference description, and `parameters`).
- **Rules and limitations:**
  - Variables: `DIGIKEY_CLIENT_ID`/`DIGIKEY_CLIENT_SECRET` (and optional
    `DIGIKEY_API_BASE_URL`), `FARNELL_API_KEY`/`FARNELL_STORE_ID`, and
    `MOUSER_API_KEY`; with no provider configured the query returns an explicit
    error.
  - Digi-Key OAuth tokens are saved locally in the data directory; do not commit
    credentials.
  - Without a match, the query returns `matched: false`/`proposal: null` (or a
    message with the attempted providers) and changes no data; if all configured
    providers fail, it returns an error with the collected messages.
    `part-enrich` and `/parts/enrich` also refuse to apply when there is no
    match.
  - When applying, manufacturer/description/category/footprint are only
    overwritten when the proposal/review provides a value; existing parameters
    with the same name (ignoring case) are updated while preserving unit and
    tolerance; the `datasheet` reference (or `product`, when no datasheet) is
    created or updated while preserving existing title, local path, and
    description when already filled. In the CLI, reviewed fields go through the
    same normalization/application path as the Web/API and do not require
    configured providers; `--parameter` requires `NAME=VALUE`.
- **Expected result:** Proposal returned for review without changing the
  catalog; after explicit application, the component fields, parameters, and
  reference are updated, with a message indicating the distributor and MPN
  applied.
- **Interfaces:** CLI (`part-lookup`, `part-enrich`), TUI (registration/edit
  wizard), Web (`/parts/lookup`, `/parts/enrich`), API
  (`GET /api/v1/distributors/lookup`, `POST /api/v1/parts/enrich`).

### UC-CAT-08 — Delete a component

- **Actor:** Operator.
- **Preconditions:** Existing component with no operational or historical links
  in stock, BOMs, purchases, or builds.
- **Main flow:**
  1. Run `part-delete --part IDENTIFIER`, use `D` on the TUI Components screen
     (with confirmation), or the Delete button in the Web component detail
     (`/parts/delete`).
  2. The system checks references in `stock_balances`, `stock_lots`,
     `stock_movements`, `bom_lines`, `bom_substitutes` (as a substitute),
     `purchase_lines`, `purchase_receipts`, `build_reservations`, and
     `build_consumptions`.
  3. If there are no links, it removes aliases, parameters, tags, reference
     links, and the component; catalog references with no remaining link are
     also removed.
- **Rules and limitations:**
  - Blocked if any row references the component in the tables above, including
    zeroed balances/consumed lots that still have a record; the message reports
    which entity references the component.
  - The component's own metadata (aliases, parameters, tags, and reference
    links) is removed with it; references shared with another component remain.
  - The API exposes the same validation and messages in
    `POST /api/v1/parts/delete`.
- **Expected result:** Component and its own metadata removed, with the message
  `Deleted part ...`; if there are references, deletion is refused without
  changes.
- **Interfaces:** CLI (`part-delete`), TUI (`D` on the Components screen +
  confirmation), Web (`/parts/delete`), API (`POST /api/v1/parts/delete`).

---

## 3. Stock

### UC-EST-01 — Record a manual stock entry

- **Actor:** Operator.
- **Preconditions:** Existing component.
- **Main flow:**
  1. Provide component, quantity, location, and optionally lot, unit cost, and
     source.
  2. Confirm the entry.
- **Rules and limitations:**
  - The location is created automatically if it does not exist.
  - The quantity must be finite and greater than zero.
  - The entry creates a stock lot, updates the component/location balance, and
    records a movement of type `receipt`.
  - The default source in the CLI is `manual`; in the Web interface it is `web`;
    in the API it is `api`.
  - In the TUI, the entry wizard collects component, quantity, location, lot,
    and optionally unit cost and source. In the Web interface, `/stock/in`
    collects component, quantity, location, lot, and optional unit cost, saving
    `source: "web"`. The CLI, TUI, Web, and API accept a unit cost; when
    provided, the value must be finite and non-negative.
- **Expected result:** `on_hand` balance increased at the provided location and
  movement recorded.
- **Interfaces:** CLI (`stock-in`), TUI (`A` on the Stock screen and wizard),
  Web (`/stock` → `/stock/in`), API (`POST /api/v1/stock/in`).

### UC-EST-02 — Import stock entries in bulk

- **Actor:** Operator / administrator.
- **Preconditions:** Valid `.csv` or `.xml` file with at least one row.
- **Main flow:**
  1. Run `stock-import --file file.csv` (or `.xml`), use `X` on the TUI Stock
     screen, the path/upload panel at `/stock`, or
     `POST /api/v1/stock/import` with `{"file": "..."}`.
  2. The system interprets each row/item as an independent entry.
- **Rules and limitations:**
  - The extension must be `.csv` or `.xml`.
  - Required columns/attributes: `part_number`, `quantity`, and `location`;
    optional: `lot`, `unit_cost`, and `source`.
  - Each row creates a separate lot and receipt movement.
  - Import is transactional: an error in one row prevents the entire import.
  - In the Web interface, `/stock/import-upload` writes a temporary file in the
    data directory and removes it after processing; without an extension, the
    upload is inferred as XML when the content starts with `<`, otherwise CSV.
- **Expected result:** All entries imported and a message with the number of
  entries.
- **Interfaces:** CLI (`stock-import`), TUI (`X`), Web (`/stock/import`,
  `/stock/import-upload`), API (`POST /api/v1/stock/import`).

### UC-EST-03 — Record a stock issue

- **Actor:** Operator.
- **Preconditions:** Enough available balance at the component/location.
- **Main flow:**
  1. Provide component, quantity, location, and reason (optional in the CLI,
     TUI, Web, and API).
  2. Confirm the withdrawal.
- **Rules and limitations:**
  - The quantity cannot exceed the available amount at the location.
  - Consumption follows the lots (FIFO by id) to calculate cost and reduce
    `stock_lots` and `stock_balances`.
  - Generates an `issue` movement with the reason.
  - In the TUI, the issue wizard accepts an optional reason and omits `--reason`
    when empty. In the Web interface, `/stock/out` collects an optional reason
    and uses `web` when empty; the CLI accepts optional `--reason` (default
    `manual`), and the API accepts optional `reason` (default `api`).
- **Expected result:** Balance reduced and movement recorded.
- **Interfaces:** CLI (`stock-out`), TUI (`O` on the Stock screen), Web
  (`/stock/out`), API (`POST /api/v1/stock/out`).

### UC-EST-04 — Transfer stock between locations

- **Actor:** Operator.
- **Preconditions:** Enough available balance at the source location; source and
  destination are different.
- **Main flow:**
  1. Provide component, quantity, source location, and destination location.
  2. Confirm the transfer.
- **Rules and limitations:**
  - Source and destination must differ.
  - The destination is created automatically if it does not exist.
  - Lots are transferred preserving cost/lot; source and destination balances
    are updated, and a `transfer` movement is recorded.
- **Expected result:** Balance reduced at the source and increased at the
  destination.
- **Interfaces:** CLI (`stock-move`), TUI (`M` on the Stock screen), Web
  (`/stock/move`), API (`POST /api/v1/stock/move`).

### UC-EST-05 — Check balances, history, and movements

- **Actor:** Operator.
- **Preconditions:** Database initialized.
- **Main flow:**
  1. Check balances by component/location with `stock` (optionally `--search`)
     or through the Stock screen of the TUI/Web.
  2. Check a component's history with `stock-history --part IDENTIFIER`; in the
     Web interface, the History button in the Stock screen action bar opens
     `/stock/history?part=...`.
  3. Check the consolidated movement feed in the TUI (Movements screen), in the
     Web interface (`/movements`, with search and type filter), or in the API
     (`GET /api/v1/movements?search=...&type=...`).
- **Rules and limitations:**
  - Balances display `on_hand`, `reserved`, and `available`.
  - The feed combines stock receipts/issues/transfers/consumptions and purchase
    lists, with the list status when applicable.
  - Balance search (`stock --search`, `/stock?search=`,
    `GET /api/v1/stock?search=`) uses the same catalog criteria: identifiers,
    manufacturer, description, category, value, unit, footprint, symbol,
    aliases, tags, and parameters.
  - In the TUI, `/` filters the balances feed/table locally (on the Stock screen
    this does not reach manufacturer, alias, tag, or parameter). In the Web
    interface, `/movements` accepts `search` (component and catalog fields,
    location, reason, source, and purchase data), `type` (`purchase`, `receipt`,
    `issue`, `transfer`, or `build-consumption`), and pagination
    (`page`/`page_size`) preserving filters during navigation, and offers
    actions for purchase rows (view, change status, delete only `waiting`) and
    for eligible stock movements (`issue`, `transfer`, and `receipt` that is not
    from a purchase); receipts originating from a purchase list appear without a
    delete action.
  - The `GET /api/v1/movements` API returns the same consolidated feed in the
    paginated envelope, accepting `search` and `type` filters and
    `page`/`page_size`; `GET /api/v1/stock?search=` and
    `GET /api/v1/parts?search=` use the broad catalog search and the same
    paginated envelope. The Web `/stock` and `/parts` screens also paginate
    preserving `search`, and `/stock/history?part=...` displays the history in a
    table.
- **Expected result:** Balance list, component history, or chronological
  movement table.
- **Interfaces:** CLI (`stock`, `stock-history`), TUI (Stock/Movements screens;
  `H` or alias `V`/`v` on the Stock screen for history), Web (`/stock`,
  `/stock/history`, `/movements`), API (`GET /api/v1/stock`,
  `GET /api/v1/stock/history?part=...`, `GET /api/v1/movements`).

### UC-EST-06 — Generate a stock report and reconcile balances

- **Actor:** Operator / administrator.
- **Preconditions:** Database with data (or empty, for an empty report).
- **Main flow:**
  1. Generate the report with `stock-report` or in the Web interface at
     `/reports/stock`.
  2. Run `stock-reconcile` or check in the Web interface at `/stock/reconcile`.
- **Rules and limitations:**
  - The report aggregates by component: on hand, reserved, available, and
    estimated value based on lots × unit cost; includes a `TOTAL` row.
  - Reconciliation compares `stock_balances` with the sum of `stock_lots` and
    checks `available = on_hand - reserved`; divergences are listed. It does not
    fix them automatically.
- **Expected result:** Report with totals or the message
  `Stock reconciliation OK` / list of discrepancies.
- **Interfaces:** CLI (`stock-report`, `stock-reconcile`), TUI (`J` report and
  `C` reconcile on the Stock screen, `a` menu, or `:`), Web
  (`/reports/stock`, `/stock/reconcile`), API (`GET /api/v1/reports/stock`,
  `GET /api/v1/stock/reconcile`).

### UC-EST-07 — Delete a balance, delete a lot, or reverse a movement

- **Actor:** Operator.
- **Preconditions:** Existing balance or lot that is zeroed (the balance also
  has no reservations and its lots sum to zero); for a movement, an existing
  record not originating from a purchase receipt.
- **Main flow:**
  1. Delete a zeroed balance with `stock-balance-delete --part COMPONENT
     --location LOCATION`, `D` on the TUI Stock screen (`Delete balance`), or
     `/stock/balance-delete` in the Web interface.
  2. Delete a zeroed lot with `stock-lot-delete --lot ID`, `L` on the TUI Stock
     screen (`Delete lot`), or `/stock/lot-delete` in the Web interface.
  3. Reverse a movement with `stock-movement-delete --movement ID`, `D` on the
     TUI Movements screen (with confirmation), or `/stock/movement-delete` in the
     Web interface.
- **Rules and limitations:**
  - `delete_stock_balance` requires `on_hand = 0`, `reserved = 0`, and the sum
    of the component/location lots equal to zero; it removes the zeroed lots and
    the balance.
  - `delete_stock_lot` only removes a lot with zero `quantity_on_hand`; a lot
    with a positive balance is refused.
  - `reverse_stock_movement` (exposed by the `stock-movement-delete`
    command/route) reverses in a transaction without deleting the original
    entry: `receipt` consumes lots/reduces the destination balance and creates a
    compensating issue; `issue` returns quantity/balance, recreates the lot with
    the original cost, and creates a compensating receipt; `transfer` moves the
    quantity back from destination to source and creates a compensating transfer
    in the opposite direction. Compensations keep the original quantity, cost,
    and reason, `source` `reversal:ID`, and a `reversal_of` link to the original
    entry. When reversing an `issue`, the recreated lot does not preserve the
    original `lot_code` because `stock_movements` does not record the consumed
    lots.
  - Each movement can be reversed at most once; the compensating movement cannot
    be reversed again (`already reversed`/`compensating entry`).
  - The original entry remains in history, JSON export, and the API
    (`reversal_of`/`reversed_by`); Web and TUI display the pair relationship
    (`Reversal of #ID`/`Reversed by #ID` and equivalents in Portuguese) and hide
    the reverse action for already reversed or compensating items.
  - Movements whose `source` starts with `purchase-list:` (purchase receipts)
    cannot be reversed individually; the message advises using the stock flow
    instead of direct reversal.
  - Because history is preserved, components with any recorded movement remain
    blocked from deletion in the catalog.
  - The API exposes the same rules and messages in
    `POST /api/v1/stock/balance-delete`, `/stock/lot-delete`, and
    `/stock/movement-delete`.
- **Expected result:** Zeroed balance/lot removed or original movement preserved
  with a linked compensating movement and a domain confirmation message.
- **Interfaces:** CLI (`stock-balance-delete`, `stock-lot-delete`,
  `stock-movement-delete`), TUI (`D` balance and `L` lot on the Stock screen; `D`
  movement on the Movements screen + confirmation), Web
  (`/stock/balance-delete`, `/stock/lot-delete`, `/stock/movement-delete`), API
  (`POST /api/v1/stock/balance-delete`, `/stock/lot-delete`,
  `/stock/movement-delete`).

---

## 4. Boards, revisions, and BOM

### UC-BOM-01 — Create a board and revision

- **Actor:** Operator.
- **Preconditions:** Database initialized.
- **Main flow:**
  1. Create a board with a name and optional description via `board create`, TUI
     (`3` → `A` → Create board), or Web (`/boards/add`).
  2. Optionally edit the board name/description and the revision name/source
     file via `board update --board NAME [--name NEW] [--revision REV]
     [--revision-name NEW] [--description DESC] [--source-file FILE]`, in the
     TUI, or in the Web interface.
  3. Import a BOM into a named revision; the revision is created if it does not
     exist.
- **Rules and limitations:**
  - The board name is used as a reference; import accepts an explicit board or
    infers it from the file name.
  - The CLI (`board update`), TUI (Edit action), Web (`/boards/update`), and API
    (`POST /api/v1/boards/update`) edit the board name/description and revision
    name/source file through `bom::update_board`, which validates uniqueness and
    revision immutability when the revision is already used by
    purchases/builds.
  - Revision/board deletion is covered in UC-BOM-06.
- **Expected result:** Board and/or revision available for BOM import and builds.
- **Interfaces:** CLI (`board create`, `board update`), TUI (`3` → `A` → Create
  board or `E` to edit), Web (`/boards/add`, `/boards/update`), API
  (`POST /api/v1/boards`, `/boards/update`).

### UC-BOM-02 — Import a KiCad CSV BOM

- **Actor:** Operator.
- **Preconditions:** BOM CSV file exported from KiCad; revision provided.
- **Main flow:**
  1. Run `bom import --file BOM.csv --revision A` (with optional `--board`) or
     use BOM import in the TUI/Web.
  2. If the board is not provided, infer it from the file name, removing `-bom`
     or `_bom` suffixes (for example, `nanolink-bom.csv` → `nanolink`).
  3. The system creates the board/revision if they do not exist, replaces the
     revision lines, and associates each line with a catalog component when
     possible.
- **Rules and limitations:**
  - Recognized headers include `Reference`/`References`, `Quantity`/`Qty`,
    `DNP`/`Do Not Populate`, `MPN`/`Manufacturer Part Number`,
    `Company Part Number`, `Part Number`, `Value`, `Description`/`Comment`.
  - Multiple references on the same line are separated by comma, semicolon,
    space, or newline; the quantity is divided among them when applicable, and
    the default is 1 per reference.
  - `DNP`/`DNP=1/true/yes/y` marks the line as not populated.
  - A component not found in the catalog leaves the line with a null `part_id`
    and a textual identifier; the BOM is still imported.
  - A revision already associated with a purchase list or build order is
    immutable for new imports and for editing/deleting BOM lines; only linking
    an orphan line to a component (`bom line-link`) remains allowed (see
    UC-BOM-04).
  - The Web interface accepts a CSV/XML file upload form with board and
    revision.
- **Expected result:** BOM lines saved and a message with the imported count.
- **Interfaces:** CLI (`bom import`), TUI (`3` → `A` → Include BOM CSV), Web
  (`/boards` → `/bom/import` or `/bom/import-upload`), API
  (`POST /api/v1/boms/import`).

### UC-BOM-03 — Import a KiCad XML BOM

- **Actor:** Operator.
- **Preconditions:** KiCad BOM XML file; revision provided.
- **Main flow:**
  1. Run `bom import-xml --file BOM.xml --revision A` (with optional `--board`)
     or use XML import in the TUI/Web.
  2. The system reads `<comp ref="...">` elements and internal fields, such as
     MPN, Value, and DNP, creates the board/revision, and saves the lines.
- **Rules and limitations:**
  - XML without components is rejected.
  - The same revision immutability rule after use applies.
  - The board is inferred from the file name when not provided.
- **Expected result:** BOM lines imported and a message with the total.
- **Interfaces:** CLI (`bom import-xml`), TUI (`3` → `A` → Include BOM XML),
  Web (`/bom/import-xml` or `/bom/import-xml-upload`), API
  (`POST /api/v1/boms/import-xml`).

### UC-BOM-04 — Check BOM contents, maintain lines, and add substitutes

- **Actor:** Operator.
- **Preconditions:** Board/revision with an imported BOM.
- **Main flow:**
  1. Check lines with `bom contents --board BOARD --revision REV` or through the
     Boards/BOMs screen in the TUI/Web.
  2. View components, references, quantity, DNP, expected loss, and approved
     substitutes.
  3. Edit a line with `bom line-update --line ID` and at least one option
     (`--identifier`, `--description`, `--quantity`, `--dnp`,
     `--expected-loss`), in the TUI (BOM detail, `E` key), or in the Web
     interface (`/bom/line-update`).
  4. Delete a line with `bom line-delete --line ID`, in the TUI (BOM detail, `D`
     key with confirmation), or in the Web interface (`/bom/line-delete`).
  5. Link a line without `part_id` to a catalog component with `bom line-link
     --line ID --part COMPONENT`, in the TUI (BOM detail, `L` key), or in the
     Web interface (`/bom/line-link`).
  6. Add a substitute to a line via `bom substitute-add --line ID --part
     COMPONENT` (optional note), in the TUI (BOM detail, `S` key), or in the Web
     interface (`/bom/substitute`).
- **Rules and limitations:**
  - The substitute must be a catalog component and is linked to the BOM line.
  - Substitutes appear in related purchase lines to guide purchasing.
  - Editing or deleting a line requires an editable revision (with no associated
    purchase lists or build orders); `line-update` requires at least one field,
    a quantity greater than zero, and a finite non-negative expected loss;
    changing the identifier attempts to relink `part_id` in the catalog
    automatically.
  - Deleting the line also removes its substitutes.
  - `line-link` requires an existing catalog component, updates the line's
    `part_id`, and propagates the link to `purchase_lines` with a null `part_id`
    and the same identifier in the revision's lists; unlike editing/deleting, it
    is allowed in an immutable revision to resolve orphan lines.
  - In the Web interface, the BOM detail table offers the edit, link, and delete
    forms per line; in the TUI, the detail uses `E`/`D`/`L`/`S`.
- **Expected result:** Content displayed, line updated/deleted/linked, and
  substitute associated according to the operation.
- **Interfaces:** CLI (`bom contents`, `bom line-update`, `bom line-delete`,
  `bom line-link`, `bom substitute-add`), TUI (`3`, `V`/detail; `E` edit, `D`
  delete line, `L` link, `S` substitute), Web (`/boards`, `/bom/line-update`,
  `/bom/line-delete`, `/bom/line-link`, `/bom/substitute`), API
  (`GET /api/v1/boms/contents`, `POST /api/v1/boms/lines/update`,
  `/boms/lines/delete`, `/boms/lines/link`, `/boms/substitutes`).

### UC-BOM-05 — Check availability and estimate BOM cost

- **Actor:** Operator / buyer.
- **Preconditions:** Imported BOM.
- **Main flow:**
  1. Run `bom check --board BOARD --revision REV` or open the check in the
     TUI/Web.
  2. Run `bom report --board BOARD --revision REV` or open the report in the
     TUI/Web.
- **Rules and limitations:**
  - `check` considers quantity + expected loss of non-DNP lines and calculates
    `missing` and `buildable` (rounded down); availability adds the balance of
    approved substitute components linked to the line.
  - Purchase list generation (`purchase-list`/`prepare`), planning
    (`build plan`), reservation (`build reserve`/`prepare`), and build
    consumption use the same availability view with approved substitutes.
    Allocation tries the original component first and then approved substitutes
    (in `part_id` order), without counting the same stock particle twice across
    lines.
  - Lines without a component linked in the catalog appear as missing.
  - `report` calculates estimated cost by identifier using the average cost of
    lots in stock; an empty BOM produces an error.
  - `bom purchase-list` generates a list for quantity 1; build preparation
    allows a larger quantity.
- **Expected result:** Lines with shortages and buildable quantity, or a cost
  report with total.
- **Interfaces:** CLI (`bom check`, `bom report`), TUI (`3` → `K` Check or `R`
  Report), Web (`/bom/check`, `/reports/bom`), API (`GET /api/v1/boms/check`,
  `GET /api/v1/boms/report`).

### UC-BOM-06 — Delete a board or revision

- **Actor:** Operator.
- **Preconditions:** Existing board/revision with no executions that prevent
  deletion.
- **Main flow:**
  1. Run `board delete --name BOARD --revision REV` or use the Delete action on
     the TUI Boards screen and confirm.
  2. The system validates the revision's build orders and purchase lists.
  3. If eligible, it removes unexecuted orders, `waiting` lists without receipts,
     the revision, and the board (if no revisions remain).
- **Rules and limitations:**
  - Blocked if there is an `in_progress` or `completed` order, or one with a
    consumed quantity.
  - Blocked if there is an executed purchase list or one with receipts.
  - If the board has other revisions, only the provided revision is removed; the
    board remains.
  - Deleting individual BOM lines is covered in UC-BOM-04 and is also blocked in
    immutable revisions.
  - The Web interface (`/boards/delete` and boards table) and API
    (`POST /api/v1/boards/delete`) expose the same deletion and domain messages,
    including removing the board when `revision: "-"` is provided.
- **Expected result:** Revision (and possibly the board) removed, with a
  confirmation message.
- **Interfaces:** CLI (`board delete`), TUI (`3` → `D` Delete + confirmation),
  Web (`/boards/delete`), API (`POST /api/v1/boards/delete`).

---

## 5. Purchases and receiving

### UC-COM-01 — Generate a purchase list from the BOM

- **Actor:** Operator / buyer.
- **Preconditions:** Board/revision with an imported BOM; stock may be short.
- **Main flow:**
  1. Run `bom purchase-list --board BOARD --revision REV` (quantity 1) or
     generate it through the TUI/Web/build preparation action.
  2. The system calculates demand and availability per non-DNP component.
  3. If there is a shortage, it creates a `waiting` list with component lines and
     required, available, missing, and received quantities.
- **Rules and limitations:**
  - If stock is sufficient for the requested quantity, no list is created
    (`No purchase list needed`).
  - Build preparation (`build prepare`) creates the list linked to the order
    only when a component is short.
  - Approved substitutes appear in the purchase line view.
- **Expected result:** `waiting` purchase list created or a message that there is
  no need.
- **Interfaces:** CLI (`bom purchase-list`), TUI (`L` on the Boards/BOM screen or
  wizard), Web (`/bom/purchase-list`), API
  (`POST /api/v1/boms/purchase-lists`).

### UC-COM-02 — Create a manual purchase list

- **Actor:** Buyer.
- **Preconditions:** Component existing in the catalog.
- **Main flow:**
  1. Provide component, quantity, and optional reason.
  2. Run `bom purchase-manual --part COMPONENT --quantity QTY` or use the
     equivalent action in the TUI/Web.
- **Rules and limitations:**
  - The list is created under an internal manual-purchasing board/revision,
    hidden from the normal boards listing.
  - The quantity must be greater than zero.
  - The default reason is `manual`.
- **Expected result:** Manual `waiting` list created with one line.
- **Interfaces:** CLI (`bom purchase-manual`), TUI (`A` → Manual purchase on the
  Movements screen, wizard, or `:`), Web (`/purchase/manual`), API
  (`POST /api/v1/purchases/manual`).

### UC-COM-03 — Check pending purchase lines

- **Actor:** Buyer / operator.
- **Preconditions:** Existing purchase list.
- **Main flow:**
  1. Run `bom purchase-show --list ID` or open the list on the Movements screen
     in the TUI or in the Web interface.
  2. View the status (`waiting`/`executed`) and lines with shortages
     (`received_quantity < missing_quantity`), including component, company
     code, substitute, quantities, and reason.
- **Rules and limitations:**
  - `purchase-show` lists only lines not yet fully received; when there are no
    shortages, it returns the list status and `No missing components`.
  - A missing list produces an error.
  - In the Web interface, the `/bom/purchase-list` page displays the status and
    controls to change the status and delete `waiting` lists; lines whose BOM
    has no registered component (`part_id` null) display a form to link the
    component (`POST /bom/purchase-line-link`) directly on the page, without
    depending on `/boards`.
  - When linking an orphan line, `part_id` is written in the purchase line and
    propagated to the other orphan lines of the same revision/identifier and to
    the corresponding orphan BOM lines; linking is allowed even in an immutable
    revision, just like `bom line-link`. Already linked lines then display the
    receiving form instead of the linking form.
- **Expected result:** Pending lines and current list status.
- **Interfaces:** CLI (`bom purchase-show`), TUI (Movements screen → `V`/detail;
  Builds screen → `v` for the order's linked list), Web
  (`/bom/purchase-list?list_id=...`), API
  (`GET /api/v1/purchases/show?list_id=...`).

### UC-COM-04 — Edit the purchase list quantity and status

- **Actor:** Buyer / operator.
- **Preconditions:** Existing list; line editing requires a `waiting` list.
- **Main flow:**
  1. Edit a line's required quantity via
     `bom purchase-line-update --list ID --line ID --quantity QTY`, in the TUI
     (line editing), or in the Web interface.
  2. Optionally change the list state between `waiting` and `executed` via
     `bom purchase-status --list ID --status STATUS`, in the TUI (Movements
     screen → Edit), or in the Web interface (`/bom/purchase-status`).
- **Rules and limitations:**
  - The required quantity cannot be less than the quantity already received.
  - After editing the line, `missing_quantity` is recalculated, but the list
    status is not changed automatically: `waiting` and `executed` remain a
    manual decision independent of receipts.
  - An `executed` list cannot have its lines edited.
  - Deleting `waiting` lists is covered in UC-COM-06.
  - In the TUI, changing the purchase list status is on the Movements screen (not
    Builds; there, `E` changes the build order status); in the Web interface, it
    is on `/movements` and also on the `/bom/purchase-list` page, which returns
    to the list itself after updating.
- **Expected result:** Line/state updated and displayed in queries.
- **Interfaces:** line editing: CLI (`bom purchase-line-update`), TUI, Web
  (`/bom/purchase-line/update`), API (`POST /api/v1/purchases/lines/update`);
  status: CLI (`bom purchase-status`), TUI, Web (`/bom/purchase-status`), API
  (`POST /api/v1/purchases/status`).

### UC-COM-05 — Receive a purchase into stock

- **Actor:** Buyer / operator.
- **Preconditions:** List with a pending line linked to a catalog component.
- **Main flow:**
  1. Provide list, component, quantity, location, and optionally lot and unit
     cost.
  2. Run `bom receive --list ID --part COMPONENT --quantity QTY
     --location LOCATION` (or use the TUI/Web).
  3. The system records the receipt, adds the entry to stock, and adds the
     received quantity to the line, without changing the list's manual status.
- **Rules and limitations:**
  - The quantity cannot exceed the line's missing amount
    (`missing - received`).
  - The line must have a component linked in the catalog.
  - Each receipt generates a stock lot and movement with source
    `purchase-list:ID` and a record in `purchase_receipts`.
  - The list status (`waiting`/`executed`) changes only through the manual
    status action; receiving all items does not mark the list as `executed`.
  - The Web interface displays the domain's detailed message with a return link
    to `/bom/purchase-list?list_id=...`.
- **Expected result:** Stock increased, line updated, and list manual status
  preserved.
- **Interfaces:** CLI (`bom receive`), TUI (`A` → Purchase arrival on Movements
  or `n` on Builds for the linked list), Web (`/bom/receive`), API
  (`POST /api/v1/purchases/receive`).

### UC-COM-06 — Delete a purchase list

- **Actor:** Buyer / operator.
- **Preconditions:** Existing list, `waiting` state, and no receipts.
- **Main flow:**
  1. Run `bom purchase-delete --list ID`; or on the TUI Movements screen, select
     the list and use Delete (`D`) and confirm; or in the Web interface, use the
     Delete button displayed for `waiting` lists on `/movements` or on the
     `/bom/purchase-list?list_id=...` page itself.
- **Rules and limitations:**
  - An `executed` list cannot be deleted.
  - A `waiting` list that already has any receipt also cannot be deleted.
  - The TUI asks for confirmation before deleting the list. In the Web
    interface, deleting from the list page returns to the movements screen after
    removing the list.
- **Expected result:** List and its lines removed.
- **Interfaces:** CLI (`bom purchase-delete`), TUI (Movements screen → `D`
  Delete + confirmation), Web (`/bom/purchase-delete`), API
  (`POST /api/v1/purchases/delete`).

---

## 6. Builds

### UC-MON-01 — Plan the buildable quantity

- **Actor:** Operator.
- **Preconditions:** Board/revision with an imported BOM.
- **Main flow:**
  1. Run `build plan --board BOARD --revision REV` or check availability in the
     TUI/Web.
- **Rules and limitations:**
  - Calculates, per non-DNP component, the demand
    `(installed + expected_loss) × quantity` and returns the largest integer
    number of buildable boards with the available stock, also considering
    approved substitutes linked to the BOM lines.
  - Availability is allocated greedily (original first, then approved substitutes
    in `part_id` order), avoiding counting the same balance for different
    requirements.
  - A BOM with no components or with no stock results in `buildable=0`.
- **Expected result:** Buildable quantity reported for the board/revision.
- **Interfaces:** CLI (`build plan`), TUI (`B` Plan on the Builds screen; wizard
  with board and revision), Web (`/build/plan` and the builds screen), API
  (`GET /api/v1/builds/plan?board=...&revision=...`).

### UC-MON-02 — Prepare a build (reserve or buy)

- **Actor:** Operator.
- **Preconditions:** Existing board/revision; quantity greater than zero.
- **Main flow:**
  1. Run `build prepare --board BOARD --revision REV --quantity QTY` or use the
     Prepare action in the TUI/Web.
  2. If available stock meets the quantity, the system creates a `reserved` order
     and reserves the components.
  3. Otherwise, it creates a `planned` order and a single linked purchase list
     (`build_order_id`) for the shortages.
- **Rules and limitations:**
  - Demand includes expected loss and ignores DNP lines.
  - Reservation considers the original component and the line's approved
    substitutes (original first, then substitutes in `part_id` order) and
    distributes stock across locations in `location_id` order, reducing
    `available` and increasing `reserved`.
  - A purchase list is only created when there is an actual shortage; it is not
    created merely by starting the build.
  - The Web preparation version displays the domain's detailed message on the
    return page from `/builds`.
- **Expected result:** `reserved` order with reservations or `planned` order with
  a linked purchase list.
- **Interfaces:** CLI (`build prepare`), TUI (`A` New/Prepare or `P` Prepare on
  the Builds screen), Web (`/build/prepare`), API
  (`POST /api/v1/builds/prepare`).

### UC-MON-03 — Reserve stock for a build

- **Actor:** Operator.
- **Preconditions:** Enough available stock for the whole BOM and expected loss
  at the requested quantity.
- **Main flow:**
  1. Run `build reserve --board BOARD --revision REV --quantity QTY` or use the
     Reserve action in the TUI/Web/API.
- **Rules and limitations:**
  - It differs from `prepare`: if stock is short, it fails with a message
    indicating the component, requested quantity, and available quantity; it
    does not create a `planned` order or a purchase list.
  - Creates a `reserved` order and reservations per component/location, and may
    reserve approved substitutes when the original component does not cover the
    demand.
- **Expected result:** Reservation confirmed and order created.
- **Interfaces:** CLI (`build reserve`), TUI (`R` Reserve on the Builds screen),
  Web (`/build/reserve`), API (`POST /api/v1/builds/reserve`).

### UC-MON-04 — Consume components and complete the build

- **Actor:** Operator.
- **Preconditions:** `reserved` or `in_progress` order with sufficient
  reservations.
- **Main flow:**
  1. Run `build consume --order ID --quantity QTY` or use the Consume action in
     the TUI/Web/API.
  2. Optionally provide a component and location for the assembled board to add
     it to stock upon consumption.
  3. The system consumes reservations for each component (including expected
     loss), using the original component and, if needed, approved substitutes,
     reduces lots/balances, records movements and consumptions for each
     component actually consumed, and updates the order state.
- **Rules and limitations:**
  - The consumed quantity cannot exceed the planned quantity.
  - Partial consumptions leave the order `in_progress`; upon reaching the planned
    quantity, the order becomes `completed`.
  - The assembled board component and output location must be provided together
    (both or neither).
  - The assembled board output creates a stock entry with source
    `build-order:ID`.
  - The CLI accepts `--output-part` and `--output-location`; the TUI wizard
    collects the order ID, quantity, assembled board, and board location (the
    last two optional). The Web interface (`/build/consume`) and API use the same
    `output_part`/`output_location` fields.
- **Expected result:** Consumptions recorded, stock reduced, order state updated,
  and assembled board added (when provided).
- **Interfaces:** CLI (`build consume --output-part --output-location`), TUI (`C`
  Consume on the Builds screen), Web (`/build/consume`), API
  (`POST /api/v1/builds/consume`).

### UC-MON-05 — Record a build loss

- **Actor:** Operator.
- **Preconditions:** Existing build order; component belonging to the order's
  BOM; available reservation.
- **Main flow:**
  1. Run `build loss --order ID --part COMPONENT --quantity QTY --reason REASON`
     or use the Loss action in the TUI/Web/API.
  2. The system validates that the component is in the BOM, consumes the
     corresponding reservation, and records the consumption as a loss with the
     reason.
- **Rules and limitations:**
  - A component outside the order's BOM (neither as original nor as an approved
    substitute with demand) is rejected.
  - The loss consumes the component's existing reservations; if there is not
    enough reservation, it fails.
  - The recorded loss reduces the order's remaining demand for manual
    completion purposes: already recorded losses are considered component
    consumption, so a loss without replenishing the reservation does not prevent
    manual completion if the remaining reservation covers the remaining need.
  - In the TUI, the allowed components list comes from the order's BOM; the
    reason is required.
- **Expected result:** Loss recorded in the build consumption history.
- **Interfaces:** CLI (`build loss`), TUI (`L` Loss on the Builds screen or the
  `loss` option in status), Web (`/build/loss`), API
  (`POST /api/v1/builds/loss`).

### UC-MON-06 — Change the build status manually

- **Actor:** Operator.
- **Preconditions:** Existing order.
- **Main flow:**
  1. Run `build status --order ID --status STATUS`; or on the TUI Builds screen,
     select the order and use Edit status; or in the Web interface, use the
     status selector in the builds table; or call
     `POST /api/v1/builds/status`.
  2. Choose a state: `planned`, `reserved`, `in_progress`, `completed`,
     `cancelled`, or, in the TUI, the special `loss` option (which opens the loss
     flow).
- **Rules and limitations:**
  - Accepted manual transitions: `planned` → `reserved` (validates stock and
    creates real reservations), `reserved` → `in_progress`, `reserved` →
    `completed`, and `in_progress` → `completed`; repeating the current state is
    idempotent. `completed` and `cancelled` are terminal, and jumps/regressions
    (for example `planned` → `in_progress`/`completed` or `reserved` →
    `planned`) are rejected.
  - When choosing `cancelled`, the system delegates to the cancellation flow
    (planned only changes status; reserved/in-progress release reservations;
    completed is rejected).
  - When changing to `completed`, the system calculates the remaining demand for
    each non-DNP component (original or approved substitute), deducting manual
    losses already recorded against the order, and requires pending reservations
    to cover exactly that demand, with no extra reservations; reserved
    balances/lots must be available. Reservations are consumed once, the
    remaining consumptions are recorded, and `quantity_consumed` becomes equal
    to `quantity_planned`. `planned` orders must go through `reserved` before
    consuming/completing.
  - Available in CLI, TUI, Web, and API with the same domain validations.
- **Expected result:** Order status updated and reservations/consumption adjusted
  when `completed`/`cancelled`.
- **Interfaces:** CLI (`build status`), TUI (`E` Edit status on the Builds
  screen), Web (`/build/status`), API (`POST /api/v1/builds/status`).

### UC-MON-07 — Cancel a build and release reservations

- **Actor:** Operator.
- **Preconditions:** `planned`, `reserved`, or `in_progress` order.
- **Main flow:**
  1. Run `build cancel --order ID` or use the Cancel action in the TUI/Web/API.
  2. The system marks the order as `cancelled` and, when there are remaining
     reservations, releases them back to available.
- **Rules and limitations:**
  - A `completed` order cannot be cancelled; a `cancelled` order is idempotent
    when called through the TUI status transition.
  - `build cancel` (CLI), `/build/cancel` (Web), and `/api/v1/builds/cancel` (API)
    accept `planned`, `reserved`, and `in_progress` orders; `planned` orders only
    have their status changed to `cancelled`.
  - Already consumed reservations are not returned.
- **Expected result:** `cancelled` order and remaining reservations released
  when present.
- **Interfaces:** CLI (`build cancel`), TUI (`X` Cancel with confirmation/`E` Edit
  status), Web (`/build/cancel`), API (`POST /api/v1/builds/cancel`).

### UC-MON-08 — Delete an unexecuted build

- **Actor:** Operator.
- **Preconditions:** Unexecuted order (`planned`, `reserved`, or `cancelled`) and
  no consumption.
- **Main flow:**
  1. Run `build delete --order ID` or use the Delete action on the TUI Builds
     screen.
  2. The system validates the state and linked lists, releases remaining
     reservations, removes eligible linked purchase lists, and deletes the order.
- **Rules and limitations:**
  - Blocks `in_progress`/`completed` orders or orders with
    `quantity_consumed > 0`.
  - Blocked if the order has a linked executed list or one with receipts.
  - `waiting` lists without receipts are removed together with the order.
  - The Web interface (`/build/delete` and builds table) and API
    (`POST /api/v1/builds/delete`) expose the same deletion and domain messages.
- **Expected result:** Order (and eligible linked list) removed; reservations
  released.
- **Interfaces:** CLI (`build delete`), TUI (`D` Delete with confirmation on the
  Builds screen), Web (`/build/delete`), API (`POST /api/v1/builds/delete`).

### UC-MON-09 — View and report builds

- **Actor:** Operator / administrator.
- **Preconditions:** Database with or without orders.
- **Main flow:**
  1. Run `build report` or open the build report in the TUI/Web.
  2. In the TUI, select an order and use View (`V`) to open the BOM of the
     corresponding board/revision.
- **Rules and limitations:**
  - The report lists ID, board, revision, status, planned, consumed, installed,
    lost, purchase list link, and estimated cost.
  - Cost uses consumption movements (`build-consumption`) and unit cost.
  - Viewing the BOM on the Builds screen only displays the BOM; BOM editing takes
    place on the Boards screen, respecting immutability.
  - The Web screen `/reports/build` renders all orders and all ten report
    columns, including the purchase list, without dropping the first row.
- **Expected result:** Order table/report and BOM view.
- **Interfaces:** CLI (`build report`), TUI (`T` Report and `V` View BOM on the
  Builds screen), Web (`/reports/build`, `/builds`, `/build/plan`), API
  (`GET /api/v1/builds/report`).

---

## 7. Consolidated views and reports

### UC-REL-01 — Track movements and purchase lists

- **Actor:** Operator / buyer.
- **Preconditions:** Database initialized.
- **Main flow:**
  1. In the TUI, open the Movements screen (`5`) to see the consolidated feed of
     purchases, receipts, issues, transfers, and consumptions.
  2. In the Web interface, open `/movements` for the same table view, filtering
     by search (`search`) and type (`type`), with actions to view a list, change
     status, and delete `waiting` lists. In the API, query
     `GET /api/v1/movements` with the same filters.
- **Rules and limitations:**
  - The feed marks purchase lists with `waiting`/`executed` state and source
    `purchase-list:ID` for receipts.
  - In the Web interface, `search` covers component fields (same catalog
    criteria, including symbol), source/destination location, reason,
    source/`source`, type, and purchase list data (board, revision, status, and
    ID); `type` accepts `purchase`, `receipt`, `issue`, `transfer`, and
    `build-consumption`. Web and API paginate with `page`/`page_size` (default
    25, range 1..=100), preserving filters in the Web interface and returning
    the `{items, page, page_size, total, total_pages}` envelope in the API.
  - In the TUI, the selected row allows View list, Edit status (purchases only),
    and Delete (`waiting` purchase lists with confirmation; `receipt`/`issue`/
    `transfer` stock movements with confirmation, except receipts linked to a
    purchase list, which are blocked).
  - The Builds screen also displays the linked list column; there, `n` receives
    and `v` views the list linked to the selected order (with a clear message
    when the order has no list).
- **Expected result:** Single chronological view of the flow of materials and
  purchases.
- **Interfaces:** CLI — (there are specific `stock-history`,
  `bom purchase-show` commands), TUI (`5`), Web (`/movements`), API
  (`GET /api/v1/movements`).

### UC-REL-02 — Obtain reports and exports for reconciliation

- **Actor:** Operator / administrator.
- **Preconditions:** Existing database data for the desired reports.
- **Main flow:**
  1. Check the stock report, BOM report, and build report.
  2. Export full JSON, components CSV, or stock CSV as in UC-ADM-03.
- **Rules and limitations:**
  - Reports are text/tables generated on demand; there is no report
    persistence.
  - JSON export is the only full data load into a single file; for database
    recovery, use backup/restore.
- **Expected result:** Consistent data for auditing and reconciliation.
- **Interfaces:** CLI (`stock-report`, `bom report`, `build report`, `export`),
  TUI (shortcuts and `:`), Web (`/reports/stock`, `/reports/bom`,
  `/reports/build`, `/export`), API (`GET /api/v1/reports/stock`, `/boms/report`,
  `/builds/report`; `POST /api/v1/export`, `/backup`, `/restore`).

---

## 8. Availability matrix by interface

Legend: ✅ available; ⚠️ partial/conditional; — not available directly.
In the TUI, `:` allows running CLI commands (except `tui`), expanding coverage
of operations that have a CLI command.

| Capability | CLI | TUI | Web | API |
|---|---:|---:|---:|---:|
| Initialize/diagnose database | ✅ `init`/`doctor` | — | ⚠️ `daemon`/`serve` initialize it | — |
| Start TUI/server/language | ✅ | — | — | — |
| Operate the Web UI (tables, buttons, shortcuts, theme, modals) | — | — | ✅ all screens; actions in buttons | — |
| Create/edit component | ✅ | ✅ | ✅ | ✅ |
| Import/export catalog CSV | ✅ | ✅ | ✅ | ✅ |
| Search/list/view component | ✅ | ✅ | ✅ paginated `/parts?search=` and detail | ✅ `GET /api/v1/parts?search=&page=&page_size=` with broad criteria |
| Aliases/tags/parameters/references (add/edit/delete) | ✅ | ✅ | ✅ | ✅ |
| Online distributor lookup | ✅ `part-lookup`, `part-enrich` | ✅ | ✅ `/parts/lookup` + `/parts/enrich` review | ✅ `GET /api/v1/distributors/lookup`, `POST /api/v1/parts/enrich` |
| Delete component | ✅ `part-delete` | ✅ `D` + confirmation | ✅ `/parts/delete` | ✅ `/api/v1/parts/delete` |
| Stock receipt/issue/transfer | ✅ | ✅ | ✅ optional cost/reason | ✅ |
| Import stock CSV/XML | ✅ | ✅ | ✅ `/stock/import*` | ✅ `/api/v1/stock/import` |
| Check balances/history/movements | ✅ | ✅ | ✅ search on `/stock` and filters/pagination on `/movements` | ✅ paginated `stock?search=` and `movements?search=&type=`, `stock/history` |
| Stock report | ✅ | ✅ | ✅ | ✅ |
| Stock reconciliation | ✅ | ✅ | ✅ | ✅ |
| Delete stock/reverse movement | ✅ `stock-balance-delete`, `stock-lot-delete`, `stock-movement-delete` | ✅ `D` balance/`L` lot on Stock and `D` on Movements | ✅ `/stock/balance-delete`, `/stock/lot-delete`, `/stock/movement-delete` | ✅ |
| Create board/revision | ✅ | ✅ | ✅ | ✅ |
| Edit board/revision | ✅ `board update` | ✅ via `bom::update_board` | ✅ `/boards/update` | ✅ `/api/v1/boards/update` |
| Import BOM CSV/XML | ✅ | ✅ | ✅ | ✅ |
| Delete board/revision | ✅ | ✅ | ✅ `/boards/delete` | ✅ `/api/v1/boards/delete` |
| Edit/delete BOM line | ✅ `bom line-update`, `bom line-delete` | ✅ `E`/`D` in BOM detail | ✅ `/bom/line-update`, `/bom/line-delete` | ✅ |
| Link BOM line to component | ✅ `bom line-link` | ✅ `L` in BOM detail | ✅ `/bom/line-link` | ✅ |
| Check BOM/substitutes | ✅ | ✅ | ✅ | ✅ |
| Check/report BOM | ✅ | ✅ | ✅ | ✅ |
| Generate purchase list (BOM) | ✅ | ✅ | ✅ | ✅ |
| Create manual list | ✅ | ✅ | ✅ | ✅ |
| Check list lines | ✅ | ✅ | ✅ | ✅ |
| Edit list line | ✅ | ✅ | ✅ | ✅ |
| Change list status | ✅ `bom purchase-status` | ✅ | ✅ | ✅ |
| Receive purchase into stock | ✅ | ✅ | ✅ | ✅ |
| Delete `waiting` list without receipts | ✅ `bom purchase-delete` | ✅ | ✅ | ✅ |
| Plan build | ✅ | ✅ | ✅ | ✅ |
| Prepare build (reserve/buy) | ✅ | ✅ | ✅ | ✅ |
| Reserve stock | ✅ | ✅ | ✅ | ✅ |
| Consume/complete build | ✅ | ✅ | ✅ | ✅ |
| Assembled board into stock on consumption | ✅ | ✅ | ✅ | ✅ |
| Record loss | ✅ | ✅ | ✅ | ✅ |
| Change build status | ✅ `build status` | ✅ | ✅ `/build/status` | ✅ `/api/v1/builds/status` |
| Cancel build | ✅ includes `planned` | ✅ includes `planned` status | ✅ `/build/cancel` includes `planned` | ✅ `/api/v1/builds/cancel` includes `planned` |
| Delete unexecuted build | ✅ | ✅ | ✅ `/build/delete` | ✅ `/api/v1/builds/delete` |
| Build report | ✅ | ✅ | ✅ | ✅ |
| Export JSON | ✅ | ✅ via `a` menu/`:` | ✅ top bar/dashboard | ✅ |
| Export components/stock CSV | ✅ | ✅ | ✅ action bar/top bar | ✅ |
| Backup/restore | ✅ | ✅ via `a` menu/`:` | ✅ top bar/dashboard + daily backups | ✅ |
| Dashboard/indicators | — | ✅ `d` | ✅ `/` | ⚠️ specific endpoints |

## 9. Points of attention and observed gaps

### 9.1 Missing features

There are no open functional gaps in this scope: `/parts`, `/stock`, and
`/movements` have Web pagination, `GET /api/v1/parts`, `/api/v1/stock`, and
`/api/v1/movements` return paginated envelopes, and the OpenAPI document at
`/api/v1/openapi.json` documents all routes with schemas and parameters.

### 9.2 Misalignments between TUI, CLI, and Web/API

The Web interface was redesigned to operate like the TUI: table screens with row
selection (click, arrows, `Home`/`End`, `Enter`/double-click), local sorting by
header (except action columns), search bar, action bar with buttons that open
forms in modals (no free-form CLI command field), row actions in `⋯` dropdown
menus (with edit forms in a dialog to keep rows uniform), status bar,
light/dark theme, and shortcuts (`/`, `1`–`5`, `p`/`s`/`b`/`m`, `a`, `r`, `d`,
`?`, `Esc`). All CLI/TUI/API actions now have a Web button/form, including
component/stock CSV export, stock history, additional component metadata, BOM
import by path, and BOM view/check/report/purchase list, build planning and
reservation, and list lookup by ID on Movements. The CSS/JS assets are external
(`/assets/app.css`, `/assets/app.js`), inline CSS was consolidated, and the Back
link after actions preserves the screen's last URL/filters/selection through
`sessionStorage`. The server received security headers/CSP, origin validation on
mutations, and optional authentication through `PARTNEST_WEB_TOKEN`
(Bearer/Basic) for remote use behind TLS.

The TUI-specific misalignments were fixed: the action panel, `a` menu,
`?`/`F1` help, keyboard, and mouse click derive from the same action registry;
the `n`/`v` shortcuts on Builds operate the list linked to the selected order;
previously unreachable operations (`build plan`, `build reserve`, `build cancel`,
`bom purchase-show`, JSON export, backup, and restore) are exposed through
shortcuts or the `a` menu; component, metadata, stock, and BOM line maintenance
actions were exposed through actions/shortcuts and wizards; and the
`build consume` CLI covers the corresponding optional fields. In Web/API, the old
routes now return the detailed domain message in a maintenance page/JSON, the
Web interface gained board/revision and build import/export and maintenance, and
the API was expanded with registration, import, maintenance, purchases, builds,
export, and backup/restore. In the CLI, `bom purchase-status`,
`bom purchase-delete`, `build status`, `board update`, cancellation of `planned`
orders, partial updates in `part-update`, and the announcement of `stock-csv` in
the export help/errors were added. Distributor lookup was also extended to the
CLI (`part-lookup`/`part-enrich`), Web (`/parts/lookup` with editable review and
`/parts/enrich`), and API (`GET /api/v1/distributors/lookup` and
`POST /api/v1/parts/enrich`), reusing the same fallback and MPN matching rule as
the TUI. The following were also aligned: board/revision editing in the TUI now
uses `bom::update_board`; the Web interface now accepts optional unit cost on
stock receipts and an optional reason on stock issues; the Web build report
displays all orders and columns; and build status transitions now validate
state, reservations, and stock availability. Component/balance search (`/parts`,
`/stock`, `stock --search`, `GET /api/v1/parts`, `GET /api/v1/stock`) now reuses
the same catalog predicate (`catalog::PART_SEARCH_PREDICATE`), and `/movements`
and `GET /api/v1/movements` received `search` and `type` filters. The Web page
`/bom/purchase-list` now displays status/delete controls and a linking form for
orphan lines, with propagation to the BOM and other orphan lists of the same
revision. The `symbol` field was aligned across CLI, TUI, Web, API, CSV/JSON
import/export, search, listings, and details.
### 9.3 Implemented rules that deserve product validation

1. **Revision immutability:** block a new BOM import when there is any purchase
   list or build order for the revision, even if they are
   `waiting`/`planned`/`cancelled`. Deleting the board/revision is only possible
   if those entities are removable. In the CLI/Web/API, `bom::update_board` also
   applies immutability to editing the name/source file of an already used
   revision.
2. **TUI editing:** board/revision editing in the TUI now uses
   `bom::update_board`, sharing with CLI/Web/API the empty/duplicate name
   validations and the immutability of the name/source file of a revision
   already used by purchases/builds. Renaming the board or changing its
   description remains allowed even with a revision in use; validate whether
   this distinction and blocking revision renaming while in use meet the
   workflow.
3. **Manual build status transition:** `update_status` (CLI/TUI/Web/API) allows
   only `planned` → `reserved`, `reserved` → `in_progress`/`completed`,
   `in_progress` → `completed`, and repeating the current state;
   `completed`/`cancelled` are terminal. Reserving requires and creates real
   reservations. For manual completion, already recorded losses are deducted
   from the remaining demand, so a loss without replenishment does not block
   completion if the remaining reservations cover the need; missing, extra, or
   unavailable-balance reservations still block. Implemented decision; validate
   in use whether this loss handling meets the flow.
4. **Purchase list status:** the status is a manual decision between `waiting`
   and `executed` (CLI/TUI/Web/API), independent of receipts and line edits.
   Receiving items does not change the state; a list manually marked `executed`
   is blocked from editing/deletion. Implemented decision with a regression test
   for receiving and line editing.
5. **`purchase-show`** shows only lines with shortages; after full receipt, the
   list appears with no lines and with `No missing components`. Implemented
   decision.
6. **Stock cost and reason:** `/stock/in` and the other channels collect optional
   unit cost, and `/stock/out` collects an optional reason (defaults `web`,
   `manual`/`api`); CLI, TUI, and API accept the same fields, and a provided
   cost must be finite and non-negative. The issue reason is not required in any
   interface; implemented decision (in the TUI, the issue wizard omits
   `--reason` when the field is empty). Omitting cost remains allowed without an
   additional accounting policy.
7. **BOMs with unregistered components:** the line is preserved with a textual
   `identifier` and a null `part_id`; `check` treats it as missing, and receiving
   in a purchase list requires `part_id`. The resolution flow can be done through
   `bom line-link`/TUI `L`/Web `/bom/line-link`/API
   `POST /api/v1/boms/lines/link`, which links the catalog component and
   propagates `part_id` to orphan `purchase_lines` of the same
   revision/identifier; linking is allowed even in an immutable revision
   (unlike editing/deleting the line). Implemented decision.
8. **Substitute availability:** `bom check`, purchase list generation,
   `build plan`, `build reserve`/`prepare`, and `build consume` consider the
   line's approved substitutes; allocation tries the original component first
   and then substitutes in `part_id` order, actually consuming each component's
   reserved stock. Implemented decision; validate whether the
   original-before-substitute preference order is the desired one.
9. **Online lookups:** results are only applied when the returned MPN matches
   the searched one (`matches_mpn`); without a match or credential, registration
   is not changed. TUI, Web, and API allow reviewing/editing fields before
   applying; in the CLI, `part-lookup` only queries, `part-enrich --part` repeats
   the lookup to apply the matching proposal, and `part-enrich` with explicit
   reviewed fields applies that data directly without a new lookup. The
   two-step flow is kept for now.
10. **Restricted maintenance deletions and auditable reversal:**
    a component can only be deleted if there is no row in
    stock/BOM/purchases/builds (including zeroed balances or consumed lots still
    recorded); balances/lots are only deleted when zeroed and without
    reservations. Movement reversal preserves the original entry and records an
    inverse compensating movement linked by `reversal_of` (with `reversed_by`
    derived in the query), keeping both in history/API/export and with a net sum
    of zero; each movement can only be reversed once, and compensations cannot
    be reversed. Purchase receipts (`source` `purchase-list:*`) remain blocked
    from individual reversal. Reversing an issue recreates the lot with quantity
    and cost, but without the original `lot_code`. The same rules are exposed in
    CLI/TUI/Web/API. Implemented auditing decision (compensating movement
    option).
11. **Backups:** in addition to the automatic pre-restore backup
    (`partnest.pre-restore-<nanos>.db`), each database use creates at most one
    daily backup at `backups/partnest-YYYY-MM-DD.db`, with a WAL checkpoint
    before the copy; Web and TUI list these backups for restore. There is still
    no automatic retention/cleanup policy for daily or pre-restore backups.

### 9.4 Existing test coverage

The current suite has 172 automated tests covering catalog, stock, BOM,
purchases, builds, export/backup/restore, TUI, and Web/API routes. Among them
are tests for the TUI action/shortcut registry, the `a` menu and help, the linked
list on Builds, deletion confirmation, wizard metadata, optional
stock/consumption fields, component and metadata maintenance/deletion, stock
deletion/reversal, BOM line editing/deletion/linking, board/revision update with
immutability (including TUI editing), the build state machine with real
reservations, partial/manual completion and rejection of missing reservations or
insufficient balance, manual purchase status independent of receipts/edits,
reversing movements with a compensating entry preserving the original (including
transfers, blocking duplicate/compensation reversal, schema migration (including
automatically applied when refreshing the TUI) and the pair displayed in
TUI/Web/API), single daily backup per day and listing/selection of backups in the
TUI, automatic `restore` backup, assembled board output via `build consume` in
the CLI, TUI maintenance flows, and Web/API integration tests that start the
local server and cover OpenAPI, catalog/stock (including optional unit cost and
reason on the Web), boards/BOMs, purchases, builds, the complete Web build
report, JSON/CSV/stock export, backup/restore, CSV/XML uploads, detailed
maintenance messages, distributor lookup with simulated providers (CLI,
TUI/Web/API, fallback, error, no match, and reviewed application preserving
parameters/references), and CLI parity commands (`bom purchase-status`,
`bom purchase-delete`, `build status`, `build cancel` for `planned`,
`board update`, partial `part-update`, and export formats), plus consistent
search by alias/tag/parameter/manufacturer on `/parts`, `/stock`,
`/api/v1/parts`, and `/api/v1/stock`, and `search`/`type` filters on `/movements`
and `/api/v1/movements`, plus linking orphan purchase lines (with propagation to
the BOM and sibling lists), status and delete controls on the Web purchase list
page, Web/API pagination (metadata, limits, page beyond the end, filter
preservation, and envelope), the `symbol` field in
CLI/TUI/Web/API/CSV/JSON/search, the CLI `part-enrich` with explicit reviewed
fields without network, OpenAPI completeness (all routes, schemas, references,
parameters, and pagination), the use of approved substitutes in build
planning/reservation/consumption, and manual completion after a loss without
replenishing reservations, plus Web tests for token/origin protection, security
headers, external assets, and the presence of action forms/buttons on all
screens. For functional review, the scenarios in this document can be used as a
complementary manual script, especially for the TUI/Web flows and the gaps
listed above.
