# Checklist (checklist)

Offline shared checklists for `roc-world`, `roc-web-wasm` and `roc-stdio`, and the first app of the everyday utility gap suite (#21554).

## Features

- Every change is an operation in an append-only log. Each writer keeps a replica and works offline, and `sync` merges replicas by set union, so any order of syncs reaches the same lists.
- Operations are ordered by a Lamport clock, then writer, then the writer's own sequence number.
- An item's text, its done mark and its place in the list are separate multi-value registers. Two writers who tick and untick, or reword, the same item without seeing each other leave two heads: the list shows the later one, marks the item as in conflict and lists it under `conflicts`. The next edit by anyone who has seen both heads settles it.
- New items go to the bottom. `move` gives the item a rank between its new neighbours, and equal ranks fall back to the item id, so every replica shows the same order.
- A delete wins over concurrent edits of the same item. `clear` deletes the done items of the open list.
- Several named lists share one log. `filter open` hides done items without changing the list.
- Pure and deterministic (`purity = "pure"`, no permissions). Snapshot and restore carry every replica's log.

## Limits of this slice

All replicas live in one app instance, and `sync` stands in for the network. There are no per-list permissions: everyone who syncs a list can edit it.

## Commands

- `as <writer>` (switch to, or create, that writer's replica)
- `list <name>`, `lists`
- `add <id> <text>`
- `edit <id> <text>`
- `check <id>`, `uncheck <id>`
- `move <id> top|bottom|after <id>`
- `delete <id>`, `clear`
- `filter all|open`
- `sync <from> <to>`, `syncall`
- `conflicts`
- `quit`
