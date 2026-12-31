# Checklist (checklist)

Offline shared checklists for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, and the first app of the everyday utility gap suite (#21554).

## Features

- Every change is an operation in an append-only log. Each writer keeps a replica and works offline, and `sync` merges replicas by set union, so any order of syncs reaches the same lists.
- Operations are ordered by a Lamport clock, then writer, then the writer's own sequence number.
- An item's text, its done mark and its place in the list are separate multi-value registers. Two writers who tick and untick, or reword, the same item without seeing each other leave two heads: the list shows the later one, marks the item as in conflict and lists it under `conflicts`. The next edit by anyone who has seen both heads settles it.
- New items go to the bottom. `move` gives the item a rank between its new neighbours, and equal ranks fall back to the item id, so every replica shows the same order.
- A delete wins over concurrent edits of the same item. `clear` deletes the done items of the open list.
- Several named lists share one log. `filter open` hides done items without changing the list.
- Arcade challenge mode: `challenge` starts 5 escalating rounds of seeded checklist-counting questions (done/open totals across lists, `clear`, deletes and checks), answered with `answer <n>` or a bare number. It is presenter state only and writes no operations.
- Pure and deterministic (`purity = "pure"`, `permissions = ["graph", "graph.read"]`). Snapshot and restore carry every replica's log.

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
- `graph`, `graph export`
- `sync <from> <to>`, `syncall`
- `conflicts`
- `challenge`, `answer <n>` (or a bare number), `hint`, `next`
- `quit`

### Arcade challenge

`challenge` starts a set of 5 escalating rounds. Each round describes a seeded checklist scenario in the question text (for example, a list's total and done counts, several lists at once, or the effect of `clear`, deletes, checks and unchecks), and the answer is computed from those numbers in code. Answer with `answer <n>` or a bare number; you get 3 tries per round, scoring 100/60/30 points by try plus a streak bonus of 10 per consecutive correct round already in the streak. `hint` costs 25 points (once per round) and gives a range plus a first step, not the answer. The last try of a round raises a DANGER warning. Reach the 300-point goal by the end of round 5 to WIN (otherwise LOSE), with a grade from S to D. `next` banks a finished set's score and starts a harder set. The view shows a `[Challenge] [Hint] [Next] [Help]` button row and a HUD with goal, score, banked total, round, tries and streak. Challenge state is presenter state only: it writes no operation, so lists and replicas are untouched, and snapshots carry it in a `challenge` object only once a challenge has started — snapshots with no challenge started are byte-identical to the legacy form, and legacy snapshots restore with the challenge inactive.

`graph` returns summary counts (`GRAPH items=<n> lists=<m>`). `graph export` emits newline-delimited `id.checklist/v1` triples (`subject<TAB>predicate<TAB>json_object`) under subject `id.checklist/v1:<encoded_list>:item:<encoded_id>` (percent-encoding bytes outside `[A-Za-z0-9._-]`) with predicates `type`, `list`, `id`, `text`, `done`, and `author` for every live non-deleted item across lists in the current replica (returning `GRAPH_EXPORT empty` when empty). Both the terminal and web views display the exported triples directly until the next command. `records(model)` includes the same triple format under the non-breaking `"graph_records"` JSON field, scoped to the live items of the open list to match `tasks` and `items`.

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

This packages the inputs for both presenters; the packaged Explorer browser
player also loads these files for an explicit English or Arabic choice on the
same Checklist release, falling back to English for missing messages while
keeping guest records and commands language-neutral. Verify the package via
Fleet with `cargo test --locked -p id-core --test checklist_catalogue` from
`pkgs/id`.

The browser presenter switches locale at runtime: choose **English** or
**Arabic overlay (example)** in the web view (or send the `locale en` /
`locale ar` command) to render the same guest release with the base catalog
or the explicitly selected demonstration overlay. The presenter shows the
selected locale and, for the overlay, its publisher; the Arabic overlay's
missing empty-state message falls back to readable English. Locale is
presenter state only — it writes no operation, so editing or ticking a
translated checklist keeps the same item and event identity as the English
baseline. The stdio presenter does not switch locale yet. The browser
receipt is `pkgs/id/e2e/checklist-locale.spec.ts`, registered as
`id.checklist.web-locale` in `.github/test-suite-registry.json` and run by
the `web-wasm` job of `.github/workflows/id-roc-game.yml`.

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

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/checklist/app.toml` (`id = "checklist"`, `name = "Checklist"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/checklist"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/checklist-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`core/App.roc` `wants = |_model| "{}"`, while `records` emits `"graph_records"` triples for live items in the open list)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (31 inline `expect` checks via `roc test pkgs/id/apps/checklist/core/main.roc`)

## Hosts and Checks

Run these commands in the pinned ID build environment on a Fleet runner from `pkgs/id/apps/checklist/`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

- `program/build.sh` builds, optimizes (`wasm-opt -Os --all-features`), strips, and validates `program/checklist.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `web/build.sh` builds, optimizes, strips, validates, and checks `wasm_size_budget` on `web/checklist-web.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `stdio/build.sh` builds `stdio/checklist-stdio` (`--target=x64musl`).
- Additional acceptance harnesses under `tests/`: `tests/export-vtodo.mjs` (`node tests/export-vtodo.mjs <OUTPUT_DIRECTORY>`, comparing `stdio` and `web/checklist-web.wasm` `export_vtodo` outputs), `tests/read-vtodo.py` (`python tests/read-vtodo.py <FIRST.ics> <SECOND.ics>`, validating byte-identical `VTODO` exports with `icalendar` and `vobject`), plus browser fixtures `tests/web-locale.html` and `tests/web-resume.html`.

## Host ABI & Platform Contracts

- **`roc-world` (`program/main.roc`):** binds `core.App.program` (`core/App.roc:98`) targeting the Plaza ABI v1 specified in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` (`web/main.roc`):** binds `core.App.program` targeting the Web Wasm ABI v1 specified in [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` (`stdio/main.roc`):** binds `core.App` for line-mode terminal execution (see [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`):** `core/App.roc:150-151` returns `"{}"` (`purity = "pure"`, `permissions = ["graph", "graph.read"]` in [`app.toml`](app.toml)), conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via:

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).

## Manifest Drift & Census Verification

- **Manifest & source alignment**: Audited line-by-line against [`app.toml`](app.toml) (`id = "checklist"`, `version = "0.1.0"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/checklist-web.wasm"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`), `core/App.roc` (`program` at `core/App.roc:88-98`, `stdio_program` at `core/App.roc:100-109`, `wants = |_model| "{}"` at `core/App.roc:150-151`, and 31 inline `expect` checks), and `program/` / `web/` / `stdio/` build scripts.
- **Graph permission note**: Declaring `permissions = ["graph", "graph.read"]` alongside `purity = "pure"` and `wants = |_model| "{}"` reflects Checklist's pure `graph` / `graph export` / `"graph_records"` triple projection tracked by [`roc_app_census.py`](../../scripts/roc_app_census.py).
- **Census & exchange contract**: Verify with `python3 pkgs/id/scripts/roc_app_census.py` inside `nix develop ./pkgs/id`; patch-series coordination follows [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md).
