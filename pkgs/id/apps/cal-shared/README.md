# Shared Calendar (cal-shared)

A multi-writer shared calendar for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, and the second app of the Starter Conformance Library calendar family (#21552).

## Features

- Every change is an operation in an append-only log. Each writer has a replica of the log, and `sync` merges replicas by set union, so any order of syncs reaches the same calendar.
- Operations are ordered by a Lamport clock, then writer, then the writer's own sequence number.
- An event's time and its title are multi-value registers. An edit names the heads its writer had seen. Two writers who move or rename the same event without seeing each other leave two heads: the calendar shows the later one, marks the event as in conflict and lists it under `conflicts`. The next edit by anyone who has seen both heads resolves it.
- Each writer owns the events they create and grants others one level on their own calendar: `none`, `freebusy`, `details` or `edit`. A viewer sees, per owner, nothing, a busy block, or the event. Conflict reports in the command output and records expose event identifiers only to viewers with detail or edit access and to the owner. Only the owner and people with `edit` can move, rename or delete an owner's event. Grants are read from the merged log, so revoking `edit` also withdraws the edits made under it.
- `freebusy` prints the viewer's projection as an RFC 5545 `VFREEBUSY`. Overlapping busy blocks are merged, so the output does not reveal how many events sit behind a block.
- Pure and deterministic (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`). Snapshot and restore carry every replica's log.
- Arcade challenge mode (`play`/`challenge`): six escalating multiple-choice rounds over grant levels, sync union, Lamport order, conflict heads, free/busy merging, and revocation, with score/streak, 3 lives, 3 tries per round, staged hints, one-step undo, and a win/lose grade. Challenge prompts are fixed hypotheticals that never name a live event, uid, or title, so a `freebusy`/`none` viewer's campaign leaks nothing the projection would not show. While the challenge is inactive, every legacy command, view, record, and snapshot is byte-identical to the pre-challenge app; the HUD, `[Play] [Hint] [Next] [Quit] [Help]` button row, and `challenge` records/snapshot key appear only during or after a campaign, and legacy snapshots restore with the challenge off.

## Manifest Contract (`app.toml`)

- **App ID / Version**: `cal-shared` (`0.1.0`), genres `productivity`, `dev-tool` (`primary_genre = "productivity"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/cal-shared"`, `wasm_bundle = "web/cal-shared-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

## Build & Verification

- Pure tests (`17` inline `expect` assertions in `core/App.roc`, including challenge win/lose to completion, hint/undo/quit, privacy, and snapshot round-trips): `roc test core/main.roc`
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
- `quit` (legacy `BYE cal-shared` while inactive; exits the challenge during/after a campaign)
- `help` (legacy text while inactive; challenge commands listed during/after a campaign)

## Challenge Mode

Type `play` (or `challenge`) to start six deterministic rounds. Each round asks a multiple-choice question (options `1`-`4`): what a `freebusy` grant reveals, how many ops a two-way sync union holds, which op wins a Lamport-clock tie, what concurrent moves leave in a register, how overlapping busy blocks merge in a `VFREEBUSY`, and what revoking `edit` does to edits made under it. Prompts are fixed hypotheticals, so changing replicas, grants, or viewer mid-campaign never moves the answers, and legacy calendar commands keep working (still grant-filtered, log untouched by the campaign itself) during a campaign.

- `answer <n>` or bare `1`-`4` answers; a right answer banks `50 + 50*round + 10*streak - 15*hints` points and advances to the harder next round, a wrong answer says whether the option was too low/high, costs 10 points and the streak, and uses one of 3 tries. Losing all 3 tries costs one of 3 lives and retries the round; losing the last life ends the campaign. `DANGER` warnings appear on the last try and/or last life.
- `hint` gives up to 3 staged hints per round, each shaving 15 points off that round's award. `undo` takes back one answer/hint move, `score` shows the HUD, `next` (or `play`/`restart`) restarts after a win/loss (clearing all 6 rounds wins), and `quit` exits to the legacy surface.
- Grades: `S` ≥1400, `A` ≥1100, `B` ≥800, `C` ≥500, otherwise `D` (a perfect no-hint run scores 1500).
- During/after a campaign the semantic view and stdio output show the HUD (goal/score/round/lives/tries/streak), the question and options or win/lose banner, and the declared `[Play] [Hint] [Next] [Quit] [Help]` button row (also declared as view actions for default controls / text box / terminal); `records` gains a `challenge` object and snapshots gain a `challenge` key that round-trips the full campaign including undo state.
