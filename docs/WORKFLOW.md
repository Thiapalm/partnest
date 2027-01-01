# Implemented workflows

## Overview

The TUI has five screens:

1. **Components**: catalog registration and editing.
2. **Stock**: balances, receipts, issues, and internal transfers.
3. **BOM**: boards, revisions, and BOM lines.
4. **Builds**: build orders and their statuses.
5. **Movement**: purchase lists, purchase arrivals, and stock movements.

The builds table does not contain a purchase table. The link appears in the
**List** column, and the row is shown in red when a purchase list was generated
for the build.

## Build workflow

### 1. Selection

The user chooses **Builds > New/Prepare**. The TUI lists the registered boards
and revisions, followed by the quantity field.

### 2. Availability check

`build prepare` compares the BOM demand, multiplied by the requested quantity,
with the available stock, including approved substitutes.

- If every component is available, the build is reserved.
- If any component is short, the build stays `planned` and one purchase list is
  created and linked through `purchase_lists.build_order_id`.

Starting a build does not create a purchase list by itself. There must be an
actual shortage.

### 3. Build statuses

- `planned`: waiting for components.
- `reserved`: the components are reserved.
- `in_progress`: execution has started.
- `completed`: the build is finished.
- `cancelled`: the build was cancelled.

The status is changed in **Builds > Status** through a selectable list. The
allowed transitions are `planned` → `reserved` → `in_progress` → `completed`,
and `reserved` may go directly to `completed`. Completing a build consumes the
remaining reservations once. A `planned`, `reserved`, or `in_progress` build
can be cancelled.

### 4. Deletion

A build that is `in_progress`, `completed`, or partially consumed cannot be
deleted. Deleting an eligible build releases its reservations and removes its
`waiting` purchase lists that have no receipts.

## Purchase workflow

### Purchase list

A list is created when `build prepare` detects a shortage. Lists can also be
generated from the BOM screen or created manually through the CLI. The list
view shows only lines still missing, with:

- component and company part number;
- approved substitutes;
- required, available, missing, and received quantities;
- reason.

The list status is `waiting` or `executed`. It is changed only manually, through
**Movement > Status**; receipts do not recalculate it. Legacy `open`,
`partial`, and `received` statuses are migrated to `waiting` or `executed`.

Lists that are `executed` or have receipts cannot be deleted.

### Purchase arrival

In **Movement > Add**, the user selects a purchase list or **Without purchase
order**, then enters the component, quantity, location, and optional lot and
unit cost.

- With a list, the quantity is recorded in `purchase_receipts`, the matching
  line's received quantity is increased, and the components are added to stock
  in the same transaction.
- Without a list, a regular stock receipt is recorded.

## Loss workflow

**Builds > Loss** opens a list of the components in the selected build's BOM.
The component is never typed freely.

The user picks the component and enters the quantity and reason. The domain
verifies that the component belongs to the build's BOM and applies the loss to
its reservations.

## Viewing

- **BOM > View**: opens the details of the selected board/revision.
- **Builds > BOM** (`V`): opens the BOM of the selected build.
- **Builds > Show list** (`v`): opens the linked purchase list.
- **Movement > View**: opens the lines of the selected purchase list.

Inside a purchase list, `V` shows the selected component and `Enter`/`E` edits
the line. `Esc` returns to the list with the same row selected.

## Builds table

```text
ID | Board | Revision | Status | Planned | Consumed | Installed | Lost | List | Cost
```

When `purchase_list` is not zero, the build row is shown in red.

## TUI navigation

- `1` Components
- `2` Stock
- `3` BOM
- `4` Builds
- `5` Movement
- `F1` help
- `q` quit

The actions of the current screen and their shortcuts are shown in the top
panel.

In the field editor, `↑`/`↓` selects a field, `Enter` edits it, and `Esc`
returns to the field list without closing the form.
