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

In the web view, add a task with an ID and title, select a task, and choose
**Edit selected task** to change its title. The unfinished edit stays in that
window's form while the app pane resizes; **Save edit** writes one operation
and **Cancel edit** drops the draft without writing. Separate browser windows
keep their own selection and draft.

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
- `export_vtodo <uid-namespace> <YYYYMMDDTHHMMSSZ>`
- `sync <from> <to>`, `syncall`
- `conflicts`
- `quit`

`export_vtodo` returns a CRLF iCalendar snapshot for the selected list in the
current replica. An export displays the calendar text directly on the terminal and web; the next command returns to the checklist view. The caller supplies a globally unique UID namespace and an
explicit UTC `DTSTAMP`; reuse both on later exports so task UIDs and bytes stay
stable. UIDs combine the namespace, list and checklist item ID. The namespace
is not generated or persisted by the app. Dots separate components; a plus-delimited decimal byte escapes punctuation that would collide with a separator. The same item ID in a different list or namespace remains distinct.

The export includes every non-deleted item in the selected list, even when
`filter open` hides completed items on screen. It maps the current reconciled
completion value to `STATUS:COMPLETED` or `STATUS:NEEDS-ACTION` and never
fabricates a due date or completion timestamp. The snapshot intentionally
omits list ordering, unresolved conflict heads, writer identities and private
replica operations; conflicting fields use the same deterministic value the
checklist currently displays. The same command runs through the shared core
from both the stdio and web hosts.

## Host localization catalog

`locales/catalogue.json` pins the Fluent messages to the Checklist release.
English is the base catalog. `ar.example.ftl` is a demonstration Arabic overlay
that must be selected explicitly by a host; its missing empty-state string
illustrates the packaged fallback. The fixture uses a demonstration publisher,
not a signed community identity. Only display strings are translatable. Protocol
help stays protected, and item text, event IDs and action commands are not
translated.

The packaged browser player loads these files for an explicit English or
Arabic choice on the same Checklist release. The selected overlay is display-only;
missing messages fall back to English, while guest records and commands stay
language-neutral. The stdio host does not yet switch locale at runtime. Verify
the package via Fleet with `cargo test --locked -p id-core --test checklist_catalogue`
from `pkgs/id`.

To preview the same packaged messages in a terminal, open `pkgs/id` and run:

```sh
cargo run --locked -p id-core --example checklist_locale -- ar --demo-overlay
```

Omit `--demo-overlay` to see the packaged fallback, even when asking for Arabic.
The preview shows the source of each message, including the demonstration
publisher. It uses a fixed example list and does not open or edit your checklist.

To open the same preview as a standalone page, generate it and open the file
in a browser. No server or network connection is needed to view it:

    cargo run --locked -p id-core --example checklist_locale -- ar --demo-overlay --html > checklist-language.html

Each message carries its actual source language, including English fallbacks
inside the Arabic preview. This does not change the live checklist locale.

### Wearable shortcut policy (host model only)

A phone-side adapter can validate a device-local pin before opening the exact
selected item. The reusable display model keeps ambient and locked faces
generic, even when no pin exists. A disconnected, expired, removed, or
wrong-seat pin cannot open anything on its own. An available shortcut
requests a fresh phone-side authorization check, never a checklist edit.
This is not a Wear OS tile or watchOS complication. Both need native lifecycle,
accessibility and on-device verification under #22596.
