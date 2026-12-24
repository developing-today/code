# Shared Calendar (cal-shared)

A multi-writer shared calendar for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, and the second app of the Starter Conformance Library calendar family (#21552).

## Features

- Every change is an operation in an append-only log. Each writer has a replica of the log, and `sync` merges replicas by set union, so any order of syncs reaches the same calendar.
- Operations are ordered by a Lamport clock, then writer, then the writer's own sequence number.
- An event's time and its title are multi-value registers. An edit names the heads its writer had seen. Two writers who move or rename the same event without seeing each other leave two heads: the calendar shows the later one, marks the event as in conflict and lists it under `conflicts`. The next edit by anyone who has seen both heads resolves it.
- Each writer owns the events they create and grants others one level on their own calendar: `none`, `freebusy`, `details` or `edit`. A viewer sees, per owner, nothing, a busy block, or the event. Conflict reports in the command output and records expose event identifiers only to viewers with detail or edit access and to the owner. Only the owner and people with `edit` can move, rename or delete an owner's event. Grants are read from the merged log, so revoking `edit` also withdraws the edits made under it.
- `freebusy` prints the viewer's projection as an RFC 5545 `VFREEBUSY`. Overlapping busy blocks are merged, so the output does not reveal how many events sit behind a block.
- Pure and deterministic (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`). Snapshot and restore carry every replica's log.

## Manifest Contract (`app.toml`)

- **App ID / Version**: `cal-shared` (`0.1.0`), genres `productivity`, `dev-tool` (`primary_genre = "productivity"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/cal-shared"`, `wasm_bundle = "web/cal-shared-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

## Build & Verification

- Pure tests (`13` inline `expect` assertions in `core/App.roc`): `roc test core/main.roc`
- Build targets:
  - `bash program/build.sh` → `program/cal-shared.wasm`
  - `bash web/build.sh` → `web/cal-shared-web.wasm`
  - `bash stdio/build.sh` → `stdio/cal-shared-stdio`

## Limits of this slice

All replicas live in one app instance, and `sync` stands in for the network. Times are UTC, to the minute. Recurrence and `.ics` import live in `cal-personal`; time zones and `schedule.at` alarms are later slices of #21552. `DTSTAMP` repeats the period start, since the app has no clock.

## Commands

- `as <writer>` (switch to, or create, that writer's replica)
- `viewer <name>`
- `add <uid> <YYYY-MM-DD> <HH:MM> <minutes> <title>`
- `move <uid> <YYYY-MM-DD> <HH:MM> <minutes>`
- `rename <uid> <title>`
- `delete <uid>`
- `grant <name> none|freebusy|details|edit`
- `sync <from> <to>`, `syncall`
- `range <YYYY-MM-DD> [days]`
- `freebusy [viewer]`
- `conflicts`
- `quit`
