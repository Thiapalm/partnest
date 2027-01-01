# PartNest

Local, offline-first system to manage electronic components, BOMs, and
boards, with a local web interface and a TUI.

## Initial goal

Deliver a Rust executable that uses local SQLite, works without internet, and
allows you to:

- register components, manufacturers, MPNs, and footprints;
- track quantities by lot and physical location;
- import BOMs exported by KiCad;
- version boards and their BOMs;
- calculate missing components and the number of buildable boards;
- record receipts, issues, transfers, reservations, and consumption;
- operate through the local browser or the terminal;
- offer an interface in Portuguese and English;
- export data in open formats and make backups.

## Principles

1. Offline by default; online integrations will be optional.
2. Single binary, without requiring Docker, Node.js, or an external database.
3. Auditable stock history; do not change a balance without recording a
   movement.
4. Board BOMs are versioned and immutable after being used in a build.
5. Web, TUI, and CLI reuse the same domain and the same use cases.
6. Data exportable to CSV, JSON, and SQLite.
7. The web server listens on `127.0.0.1` by default.

## Planned architecture

```text
partnest/
├── crates/
│   ├── domain/       # entities and pure business rules
│   ├── database/     # SQLite, migrations, and repositories
│   ├── application/  # use cases
│   ├── api/          # local HTTP API
│   ├── web/          # HTML handlers and templates
│   ├── tui/          # terminal interface
│   └── importers/    # KiCad, CSV, JSON, and suppliers
├── migrations/
├── fixtures/
├── tests/
└── Cargo.toml
```

Initial stack:

- stable Rust;
- SQLite with WAL;
- `rusqlite` or `sqlx`;
- `axum`;
- `ratatui`;
- `askama` or `maud`;
- HTMX, if needed for incremental interactions;
- `serde`, `csv`, `clap`, `thiserror`, and `tracing`.

## Localization

The initially supported languages will be:

- `pt-BR`: default language;
- `en`: English.

Rules:

1. No visible text should be scattered through the business rules.
2. Web, TUI, and CLI should use the same translation keys whenever possible.
3. The language must be selectable in the interface and in the user
   configuration.
4. `LANG`/`LC_ALL` may suggest the initial language of the CLI and TUI.
5. If a translation does not exist, use English as the fallback.
6. Dates, numbers, and messages must respect the active language, without
   changing the values stored in the database.
7. Error messages must have specific, actionable translations.

Planned structure:

```text
locales/
├── en/
│   └── messages.ftl
└── pt-BR/
    └── messages.ftl
```

The database will store stable language codes, such as `en` and `pt-BR`, and
not translated text. Names of components, categories, locations, and notes are
user data and will remain in the language in which they were entered.

## Initial data model

Main entities:

- `part`: logical component, system `part_number`, category, value, and unit;
- `manufacturer`: manufacturer;
- `manufacturer_part_number`: manufacturer MPN, manufacturer, and datasheet;
- `company_part_number`: the company's internal code, unique per company and
  usable on labels, purchases, and reports;
- `part_alias`: alternative identifiers, old codes, common names, and
  references from other systems;
- `external_reference`: identifier at a supplier, manufacturer, KiCad,
  Octopart, Digi-Key, Mouser, LCSC, or another source;
- `part_parameter`: typed technical parameter, such as resistance, capacitance,
  voltage, current, tolerance, power, or temperature;
- `part_relationship`: equivalent, substitute, compatible, incompatible,
  obsolete component, or successor;
- `reference`: resource associated with an entity, such as a datasheet, manual,
  web page, technical drawing, certificate, image, or local file;
- `footprint`: KiCad name and library;
- `cad_asset`: symbol, footprint, 3D model, and other CAD files;
- `supplier`: supplier;
- `location`: cabinet, box, drawer, or workbench;
- `stock_lot`: physical lot, cost, quantity, and location;
- `stock_balance`: persisted balance per component and location, with physical,
  reserved, and available quantities;
- `stock_movement`: receipt, issue, transfer, adjustment, reservation, or
  consumption;
- `board`: board/project;
- `board_revision`: versioned revision of the board;
- `bom_line`: reference designator, component, quantity, DNP, expected loss,
  and notes;
- `bom_substitute`: substitute approved for a specific BOM line;
- `build_order`: planned or executed build;
- `build_consumption`: planned consumption, actual consumption, loss, and
  reason;
- `loss_reason`: standardized loss reason, such as assembly, damage, testing,
  scrap, misplacement, or inventory adjustment;
- `purchase_list`: purchase list generated from a BOM;
- `purchase_line`: component, missing quantity, suggested supplier, and notes;
- `purchase_receipt`: partial or full receipt of a purchase list, linked to the
  generated lots and movements;
- `attachment`: local file stored in the database or in the data directory.

`part_number`, `manufacturer_part_number`, and `company_part_number` will be
distinct fields. The MPN identifies the item according to the manufacturer; the
company part number identifies the item according to the company; and the
`part_number` identifies the canonical record within PartNest. None of these
fields should be implicitly used as a substitute for another.

The database will store the current balance in `stock_balance`, including the
quantity available for use. Movements will remain the auditable history and
will make it possible to rebuild and verify that balance. Every change must
update the balance and the movement in the same transaction.

For each component/location, the following will be distinguished:

- `quantity_on_hand`: recorded physical quantity;
- `quantity_reserved`: quantity reserved for builds;
- `quantity_available`: quantity available for new reservations, persisted for
  fast queries and equal to `quantity_on_hand - quantity_reserved`.

A reconciliation routine must detect discrepancies between the movements and
the persisted balance, without silently correcting them.

## Visual identity

PartNest will have a clean, modern, and functional identity, suitable both for
quick lookups at the workbench and for prolonged use in the browser.

### Visual direction

- light interface, with little noise and a focus on search, balance, and
  actions;
- compact tables, but with enough spacing for reading;
- strong visual hierarchy to differentiate catalog, stock, BOM, and build;
- icons always accompanied by text or a tooltip;
- stock states visible through text, color, and symbol;
- no dependency on external images or remote fonts.

### Shared tokens

Web and TUI must use a common definition of tokens:

- primary, neutral, success, warning, error, and information colors;
- component spacing and density;
- title, text, code, and number styles;
- `normal`, `selected`, `disabled`, `success`, `warning`, and `error` states;
- consistent names and meanings for actions.

Proposed initial palette:

| Token | Use | Initial value |
|---|---|---|
| `primary` | main actions and selection | petroleum blue |
| `accent` | link and focus highlighting | teal |
| `success` | available stock and completed operation | green |
| `warning` | low stock or attention needed | amber |
| `danger` | error, shortage, or destructive action | red |
| `surface` | cards, panels, and work areas | very light gray |
| `background` | main background | bluish white |
| `text` | main text | graphite |

The exact values will be defined in theme files, not scattered across the
components. A dark theme can be added without changing the business rules.

### Web

- responsive layout with side or top navigation;
- global search accessible by keyboard shortcut;
- dashboard with low stock, recent movements, and quick actions;
- tables with sorting, filters, pagination, and configurable columns;
- forms with validation close to the field;
- explicit confirmation for issue, consumption, and deletion;
- support for keyboard, screen readers, visible focus, and adequate contrast;
- light/dark theme preference stored locally.

### TUI

- keyboard navigation with consistent shortcuts;
- top bar for context and database state;
- main panel, detail panel, and action bar;
- tables with selection, filters, and sorting;
- optional colors: information must remain understandable on a monochrome
  terminal;
- support for small terminals, resizing, and optional Unicode;
- error and success messages in a fixed area, without polluting the history;
- shortcuts displayed on screen and documented in the help.

### Technical organization

The theme tokens will live in a shared module of the presentation domain,
separate from the business rules. The web layer will convert them to CSS and
the TUI to `ratatui` styles. Snapshot tests may validate critical visual
components and ensure that the themes remain consistent.

## Parity between web and TUI

Web and TUI will be equivalent interfaces, not products with different
features. Every operation available to the user must have an accessible flow in
both interfaces:

- catalog, identifiers, aliases, and references;
- stock lookup and movement;
- manual entry and purchase receiving;
- reservations, losses, and adjustments;
- boards, revisions, and BOM import;
- shortage analysis and purchase list generation;
- build planning, consumption, and closure;
- reports, export, backup, and language configuration.

Both interfaces will call the same use cases of the application layer. No
business rule will be implemented directly in a web handler or TUI screen. CLI
commands may share these use cases, but will not be mandatory to execute the
main flows.

Each new feature must include:

1. a web screen or flow;
2. a TUI screen or flow;
3. messages translated into `pt-BR` and `en`;
4. consistent validation and equivalent errors;
5. an interface-independent test of the use case;
6. at least one web integration test and one TUI interaction test.

## Cataloging and cross-references

Each component must be findable by more than one key:

- internal identifiers: `part_number` and `company_part_number`;
- manufacturer identifiers: manufacturer and `manufacturer_part_number`;
- supplier and distributor codes;
- old codes and aliases;
- nominal value and technical parameters;
- category, tags, and description;
- footprint, symbol, and 3D model;
- datasheet, mechanical drawing, photo, and other documents;
- relationships with equivalents, substitutes, successors, and incompatible
  items.

### Scope of the first version

The MVP will implement:

1. the three main identifiers;
2. aliases and generic external references;
3. manufacturer and supplier;
4. category, tags, and description;
5. technical parameters with name, value, unit, and optional tolerance;
6. KiCad footprint and symbol reference;
7. references to datasheets, web pages, manuals, drawings, certificates, and
   local files;
8. substitution relationships with a note and confidence level;
9. combined search by any identifier, text, tag, or parameter.

A `reference` must contain, at a minimum:

- related entity and resource type;
- title and description;
- URL, local path, or attached file;
- source and access date;
- user note;
- state, such as available, broken, or archived.

A reference may be associated with any relevant entity, including component,
manufacturer, MPN, supplier, board, revision, BOM, or build order. The
association will be modeled separately from the resource, allowing the same
datasheet or document to be reused by several components without duplication.

External references must not be stored only as a loose URL. The model must
allow adding later a checksum, document version, publication date, offline
cache, metadata, and multiple URLs for the same resource. Documents and
attached files must be included in the backup.

Parameters will not be limited to fixed columns per component type. Each
category may declare its own parameters, preserving value, unit, precision, and
source. This way, resistors, connectors, ICs, and mechanical components can
share the same catalog without creating migrations for each new attribute.

### Prepared future extensions

These will be planned for, but will not be required for the MVP:

- distributor IDs and pricing APIs;
- lifecycle: active, NRND, obsolete, and successor;
- RoHS, REACH, temperature, automotive grade, and other certifications;
- conditional electrical parameters, such as voltage versus temperature;
- loss rates per component, process, machine, or build order;
- variants and equivalents with compatibility rules;
- symbols, footprints, and 3D models stored locally;
- change history and origin of each piece of data;
- local cache of pages and documents for offline reference;
- document versioning and checksums;
- synchronization with external libraries;
- multiple companies or workspaces with independent internal codes.

To enable these extensions, external references, aliases, parameters, and
relationships will be their own tables, with `source`, `source_id`, update
date, and note. The domain will not depend on specific supplier names.
Essential fields will remain normalized; variable attributes will be stored in
a typed and validated structure, not in text without semantics.

## Implementation stages

Each stage below must produce an executable version. A stage only ends when its
manual validation and automated tests pass. No stage should require features
from later stages.

### Stage 1 — Executable bootstrap

**Scope:** Cargo workspace, `partnest` binary, log configuration, error
handling, basic commands, and code quality.

**Deliverable:** `partnest --help` and `partnest version` work.

**Validation:**

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo run -- --help
cargo run -- version
```

**Done when:** the project compiles on a clean machine and the commands above
pass without a database or network connection.

### Stage 2 — Configuration, localization, and database

**Scope:** directory configuration, language selection (`pt-BR` and `en`),
fallback to English, SQLite, migrations, WAL, and `partnest init`.

**Deliverable:** the user initializes an empty local database with one command.

**Validation:**

```bash
partnest init --data-dir ./data
partnest doctor --data-dir ./data
partnest --lang pt-BR --help
partnest --lang en --help
cargo test -p partnest-config -p partnest-database
```

**Mandatory tests:** idempotent creation, incomplete migration, unknown
language, fallback, and opening without internet.

### Stage 3 — Component catalog

**Scope:** components, manufacturers, identifiers, aliases, external
references, document references, categories, tags, technical parameters,
footprints, attachments, and substitution relationships, in addition to the
create, edit, query, and safe delete operations.

**Deliverable:** persistent catalog searchable through the CLI.

**Validation:**

```bash
partnest add-part \
  --part-number PART-0001 \
  --company-part-number CMP-0001 \
  --manufacturer "Texas Instruments" \
  --manufacturer-part-number LM7805 \
  --description "Regulador linear 5 V"
partnest list-parts
partnest search --mpn LM7805
partnest search --company-part-number "CMP-0001"
partnest search --manufacturer-part-number LM7805
partnest search --tag "regulator"
partnest search --parameter "output_voltage=5 V"
partnest reference add --part PART-0001 --type datasheet \
  --url "https://example.com/lm7805.pdf"
cargo test -p partnest-domain -p partnest-application
```

**Mandatory tests:** duplicate `part_number`, duplicate MPN for the same
manufacturer, duplicate `company_part_number`, required fields, partial search
by each identifier, aliases and external references, unit conversion, invalid
parameters, reference without a target, invalid URL, missing file, incompatible
relationships, rolled-back transaction, and data preservation after restart.

### Stage 4 — Stock and movements

**Scope:** locations, lots, manual receipts, purchase receipts, issues,
transfers, adjustments, losses, loss reasons, minimum stock, persisted
available quantity, and auditable history.

**Deliverable:** the current balance and the available quantity are persisted,
updated atomically with each movement, and queryable by component and location.
Stock can increase through manual entry or through the full/partial receipt of
a purchase list.

**Validation:**

```bash
partnest stock-move --mpn LM7805 --quantity 2 --from "Gaveta A1" --to "Bancada"
partnest stock-out --mpn LM7805 --quantity 1 --location "Bancada"
partnest stock-in --mpn LM7805 --quantity 10 --location "Gaveta A1" \
  --source manual
partnest purchase receive --list PURCHASE-0001 --line 1 --quantity 10 \
  --location "Gaveta A1"
partnest stock --search LM7805
partnest stock-history --mpn LM7805
cargo test -p partnest-inventory
```

**Mandatory tests:** insufficient balance, negative quantity, atomic transfer,
concurrency, rounding, `quantity_available` update, loss recorded with a
reason, manual entry, partial and full receipt, received quantity above the
requested one, rebuilding the balance from history, and discrepancy detection.

### Stage 5 — Local web interface

**Scope:** HTTP server on `127.0.0.1`, dashboard, catalog, stock, history,
purchases, receipts, BOMs, build, forms, visual identity, messages in
Portuguese/English, and no-internet mode.

**Deliverable:** all operations implemented up to the previous stage can be
performed through the browser, without depending on the CLI.

**Validation:**

```bash
partnest serve --data-dir ./data
curl http://127.0.0.1:8080/health
cargo test -p partnest-api -p partnest-web
```

**Mandatory tests:** main routes, form validation, error responses, language
switching, contrast and focus, basic responsiveness, no external access, and
operations equivalent to those of the CLI.

### Stage 6 — TUI and interface parity

**Scope:** `partnest tui`, keyboard navigation, search, catalog, stock,
purchases, receipts, BOMs, build, reports, language configuration, shared
theme, and operation on a monochrome terminal. The TUI must call the same use
cases as the web.

**Deliverable:** all flows available on the web are also operable without a
browser.

**Validation:**

```bash
partnest tui --data-dir ./data --lang pt-BR
partnest tui --data-dir ./data --lang en
cargo test -p partnest-tui
```

**Mandatory tests:** shared domain commands, confirmation of destructive
actions, snapshots of the main states, monochrome terminal, small terminal,
resizing, and no network dependency.

### Stage 7 — Boards and BOMs

**Scope:** boards, revisions, versioned BOM, KiCad CSV/XML import, component
resolution, expected losses, and calculation of shortages/substitutes.

**Deliverable:** a real KiCad BOM can be imported, reviewed, and queried. When
selecting a revision to build, the system reports missing components and
generates a purchase list with quantities.

**Validation:**

```bash
partnest board create controller
partnest bom import --board controller --file fixtures/kicad-bom.csv
partnest bom check --board controller
partnest bom purchase-list --board controller --revision A
cargo test -p partnest-kicad -p partnest-bom
```

**Mandatory tests:** valid BOM, unknown columns, DNP references, quantities,
expected loss, unregistered MPN, immutable revision, purchase list based on the
available quantity, and malformed file.

### Stage 8 — Build and traceability

**Scope:** reservations, build orders, stock consumption, build losses,
buildable quantity, cost, reports, and QR/barcode labels.

**Deliverable:** the system reports whether a revision can be built considering
expected losses and records separately the used consumption, the lost
components, and the reason for the loss.

For each BOM line, planning must distinguish:

- quantity installed on the board;
- additional quantity expected as loss;
- reserved quantity;
- quantity actually consumed;
- quantity lost, with reason and note.

The availability calculation will use the quantity needed for production plus
the expected loss, with rounding appropriate to the component's unit. An actual
loss will never be silently discarded: it will create a stock movement and a
consumption record for the build order.

When confirming the consumption of a build, the system must, in the same
transaction:

1. decrease the physical stock quantity;
2. decrease the available quantity;
3. release or consume the corresponding reservation;
4. record the actual consumption;
5. record losses separately, when they exist;
6. prevent consumption if the available quantity is insufficient.

**Validation:**

```bash
partnest build plan --board controller --revision A
partnest build reserve --board controller --revision A --quantity 2
partnest build consume --board controller --revision A --quantity 1
partnest build loss --board controller --revision A --quantity 1 \
  --reason "assembly-damage"
partnest report stock
cargo test -p partnest-build -p partnest-reports
```

**Mandatory tests:** concurrent reservation, cancellation, partial consumption,
expected loss, actual loss, consumption greater than planned, insufficient
stock, substitutes, cost calculation, decrease of the available quantity, and
balance after the build.

### Stage 9 — Export, backup, and integrations

**Scope:** CSV/JSON, backup and restore, OpenAPI API, HTTP integration with
KiCad, and optional supplier importers.

**Deliverable:** data can be moved to another installation and the project can
be integrated with external tools.

**Validation:**

```bash
partnest export --format json --output export.json
partnest backup --output partnest-backup.zip
partnest restore --input partnest-backup.zip --data-dir ./restored
partnest api-spec --output openapi.json
cargo test --workspace
```

**Mandatory tests:** restore into an empty directory, data round-trip, invalid
files, API compatibility, and offline operation when external providers are
disabled.

## MVP acceptance criteria

- A new user can initialize the database with a single command.
- The system works without an internet connection.
- It is possible to register a component and store it in more than one
  location.
- Every stock change creates an auditable movement.
- The database persists physical, reserved, and available quantities.
- The persisted balance matches the recorded movements or is flagged by the
  reconciliation routine.
- A KiCad BOM can be imported and associated with a board.
- The system reports missing components and the buildable quantity, and
  generates a purchase list.
- The build atomically decreases the used and available quantities.
- Web, TUI, and CLI produce the same result for the same operation.
- Backup and restore work on a clean machine.
- The web interface, the TUI, and the CLI can operate in Portuguese and
  English.
- Switching language does not change stored data or business rules.
- Stock can be increased manually or by receiving a purchase list.
- `cargo fmt --check`, `cargo clippy -- -D warnings`, and the tests pass.

## First integrated milestone

Stages 1 to 4 form the first functional milestone: local database, catalog, and
stock operable through the CLI, with localization and tests.

The milestone will be considered complete when it is possible to run:

```bash
partnest init --data-dir ./data
partnest add-part \
  --part-number PART-0001 \
  --company-part-number CMP-0001 \
  --manufacturer "Texas Instruments" \
  --manufacturer-part-number LM7805 \
  --description "Regulador linear 5 V"
partnest stock-in --mpn LM7805 --quantity 10 --location "Gaveta A1"
partnest stock --search LM7805
cargo test --workspace
```
