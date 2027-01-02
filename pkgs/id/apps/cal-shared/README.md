# Shared Calendar (cal-shared)

A multi-writer shared calendar for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, and the second app of the Starter Conformance Library calendar family (#21552).

## Features

- Every change is an operation in an append-only log. Each writer has a replica of the log, and `sync` merges replicas by set union, so any order of syncs reaches the same calendar.
- Operations are ordered by a Lamport clock, then writer, then the writer's own sequence number.
- An event's time and its title are multi-value registers. An edit names the heads its writer had seen. Two writers who move or rename the same event without seeing each other leave two heads: the calendar shows the later one, marks the event as in conflict and lists it under `conflicts`. The next edit by anyone who has seen both heads resolves it.
- Each writer owns the events they create and grants others one level on their own calendar: `none`, `freebusy`, `details` or `edit`. A viewer sees, per owner, nothing, a busy block, or the event. Conflict reports in the command output and records expose event identifiers only to viewers with detail or edit access and to the owner. Only the owner and people with `edit` can move, rename or delete an owner's event. Grants are read from the merged log, so revoking `edit` also withdraws the edits made under it.
- `freebusy` prints the viewer's projection as an RFC 5545 `VFREEBUSY`. Overlapping busy blocks are merged, so the output does not reveal how many events sit behind a block.
- Pure and deterministic (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`). Snapshot and restore carry every replica's log. Unsupported CALS-family versions or structurally complete unknown operation types are retained byte-for-byte in a read-only recovery state instead of silently dropping data.
- Arcade challenge mode (`play`/`challenge`): six escalating multiple-choice rounds over grant levels, sync union, Lamport order, conflict heads, free/busy merging, and revocation, with score/streak, lives/tries that shrink as the level rises, staged hints, one-step undo that never refunds spent hints/tries/lives/points, and a win/lose grade (S-F). Challenge prompts are fixed hypotheticals that never name a live event, uid, or title, so a `freebusy`/`none` viewer's campaign leaks nothing the projection would not show; a nonzero init seed rotates each round's options (seed 0 is canonical). The view always carries a state-aware `Buttons:` row whose labels are exactly the typed commands (dead buttons omitted), the HUD and `challenge` records/snapshot key appear only during or after a campaign, junk input is a loud `ERROR:` that changes nothing but `last_msg`, legacy snapshots restore with the challenge off, and challenge snapshots are accepted only inside the reachable score/lives/tries/streak envelope for their level.

## Manifest Contract (`app.toml`)

- **App ID / Version**: `cal-shared` (`0.1.0`), genres `productivity`, `dev-tool` (`primary_genre = "productivity"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/cal-shared"`, `wasm_bundle = "web/cal-shared-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

## Build & Verification

- Pure tests (`47` inline `expect` assertions in `core/App.roc`, including challenge win/lose to completion, level escalation, seed rotation, undo-no-refund, junk-input freeze, forged-snapshot rejection, hint/quit, privacy, and snapshot round-trips): `nix develop ./pkgs/id --command roc test pkgs/id/apps/cal-shared/core/main.roc`
- Type-check entrypoints and verify manifest census (from the repository root):
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/cal-shared/program/main.roc`
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/cal-shared/web/main.roc`
  - `nix develop ./pkgs/id --command roc check pkgs/id/apps/cal-shared/stdio/main.roc`
  - `python3 -I pkgs/id/scripts/roc_app_census.py --check --app cal-shared`
- Build targets (from the repository root):
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/cal-shared/program/build.sh` → `program/cal-shared.wasm`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/cal-shared/web/build.sh` → `web/cal-shared-web.wasm`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/cal-shared/stdio/build.sh` → `stdio/cal-shared-stdio`

## Limits of this slice

All replicas live in one app instance, and `sync` stands in for the network. Times are UTC, to the minute. Finite UTC daily/weekly recurrence is supported in Shared Calendar as one atomic time/series register. Detached UTC instance cancellation and time moves are supported. Named daily/weekly wall-time rules can now be attached to exact existing UTC anchors; rich iCalendar import remains in Personal Calendar or later slices; Shared has no host alarms. `DTSTAMP` repeats the period start, since the app has no clock.

## Commands

- `as <writer>` (switch to, or create, that writer's replica)
- `viewer <name>`
- `add <uid> <YYYY-MM-DD> <HH:MM> <minutes> <title>`
- `move <uid> <YYYY-MM-DD> <HH:MM> <minutes>`
- `add-ixdtf <uid> <timestamp> <minutes> <title>`, `move-ixdtf <uid> <timestamp> <minutes>`: shared exact-minute profile of [RFC 9557](https://www.rfc-editor.org/rfc/rfc9557.html), e.g. `2024-02-29T09:00:00Z[UTC]`. Accepts `Z`, `+00:00` or `-00:00` with `[UTC]` or `[Etc/UTC]`, optionally critical (`[!UTC]`). Also accepts the same pinned 2025b current-rule named-zone subset as Calendar Personal and converts to exact UTC (both instances of a repeated minute are representable). Refuses nonzero seconds, inconsistent numeric offsets, unknown or pre-rule zones and extra suffixes rather than guessing. The named annotation itself is not stored. The existing UTC operation log, permissions and snapshot format are unchanged.
- `repeat <uid> daily|weekly <count> [interval]`, `repeat <uid> off`: a finite UTC series uses the same owner and atomic time MVR as a single event. Count includes DTSTART (1–366), interval is bounded to 366 days, and moves preserve the winning rule. CALS2 retains all competing heads and repeat-off history; unaffected single-event snapshots remain CALS1. Projections include overlapping instances; free/busy clips, merges and permission-filters them.
- `repeat-wall <uid> <zone> daily|weekly <count> [interval]`: binds a finite interval rule to the existing UTC anchor using the pinned 2025b current-rule subset. Zone aliases are canonicalized; generated spring gaps are skipped before COUNT, the first autumn fold is used, and each original identity remains an exact UTC minute. An existing second-fold anchor is refused rather than silently changing its instant. Named rule, duration, UTC anchor and count are one atomic time head; ordinary UTC moves retain the named rule, and `repeat` or `repeat off` explicitly replace it. CALS4 is used only if wall-head history exists; older CALS1–3 records retain their prior shape. Unknown pins/zones or malformed wall records are retained read-only. This profile does not implement full historical TZDB, arbitrary recurrence/import, cross-device network sync, or alarms. Details viewers see zone and rule version; freebusy viewers still see only busy spans.
- `cancel-instance <uid> <original UTC date> <time>`, `move-instance <uid> <original UTC date> <time> <new UTC date> <time> <minutes>`, `clear-instance <uid> <original UTC date> <time>`: exceptions bind the selected series time-head and original minute; concurrent edits of one original have separate heads, clear resolves seen heads, master changes leave prior exceptions dormant instead of silently rebasing. CALS3 is used only with exception history; CALS1/2 retain their previous shape. Details/edit viewers see `instance_conflicts` (distinct current original occurrence keys with multiple heads) and `dormant_instances` (distinct former time-head/original-minute keys). Counts appear only when the viewer can read currently permitted detached history, and not for freebusy/no-access viewers. The existing conflict labels and legacy records without detached history are unchanged. Web forms label the original and replacement UTC date/time separately. Freebusy continues to reveal only clipped spans.
- `rename <uid> <title>`
- `delete <uid>`
- `grant <name> none|freebusy|details|edit`
- `sync <from> <to>`, `syncall`
- `range <YYYY-MM-DD> [days]`
- `freebusy [viewer]`
- `conflicts`
- `quit` (legacy `BYE cal-shared` while inactive; exits the challenge during/after a campaign)
- `play`/`challenge`/`restart`, `next`/`again`, `answer <n>` or bare `1`-`4`, `hint`, `undo`, `score` (challenge mode, below)
- `help` (legacy text while inactive; challenge commands listed during/after a campaign)

## Challenge Mode

Type `play` (or `challenge`) to start six deterministic rounds. Each round asks a multiple-choice question (options `1`-`4`): what a `freebusy` grant reveals, how many ops a two-way sync union holds, which op wins a Lamport-clock tie, what concurrent moves leave in a register, how overlapping busy blocks merge in a `VFREEBUSY`, and what revoking `edit` does to edits made under it. Prompts are fixed hypotheticals, so changing replicas, grants, or viewer mid-campaign never moves the answers, and legacy calendar commands keep working (still grant-filtered, log untouched by the campaign itself) during a campaign.

- `answer <n>` or bare `1`-`4` answers; a right answer banks `(50 + 50*round + 10*streak - 15*hints) * level` points and advances to the harder next round, a wrong answer says only that the option is not correct (no too-low/too-high oracle), costs `10*level` points and the streak, and uses one try. Running out of tries costs one life and retries the round; losing the last life ends the campaign. `DANGER` warnings appear on the last try and/or last life.
- `hint` gives up to 3 staged hints per round, each shaving `15*level` points off that round's award. `undo` rewinds one answer/hint move's position but never refunds spent hints, tries, lives, or points, and cannot resurrect a won/lost campaign, so probing via undo costs exactly as much as probing without it. `score` shows the HUD and `quit` exits to the legacy surface. Mid-round `play`/`next`/`restart` are refused (no reset farming); starting or restarting never touches replicas, viewer, or range.
- Escalation: `next` after a win raises the level (cap 5) — lives drop to 2 at level 2 and 1 at level 4, tries per round drop to 2 at level 3, and awards/penalties scale by level; `next` after a loss retries the same level, and `play`/`restart` returns to level 1. A nonzero init seed rotates each round's options so memorised answer positions do not transfer (seed 0 keeps the canonical order and byte-legacy snapshots; a nonzero seed is stored additively in the snapshot).
- Grades (on `score / level`): `S` ≥1400, `A` ≥1100, `B` ≥800, `C` ≥500, `D` ≥200, otherwise `F` (a perfect no-hint level-1 run scores 1500).
- Junk input (unknown command, wrong arity, out-of-range answer, dead hint/undo/score) is a loud `ERROR:` that changes nothing but `last_msg` — not `steps`, not the free/busy flag, not the campaign, not the log.
- The semantic view and stdio output always end with a state-aware `Buttons:` row whose labels are exactly the typed commands (e.g. `Buttons: 1 | 2 | 3 | 4 | hint | score | quit | help` mid-round, `Buttons: next | restart | score | quit | help` after a win/loss, `Buttons: play | syncall | freebusy | conflicts | help | quit` while inactive; dead buttons are omitted), mirrored as view actions for default controls / text box / terminal. During/after a campaign they also show the HUD (goal/level/score/round/lives/tries/streak) and the question and options or win/lose banner; `records` gains a `challenge` object (plus an always-present `buttons` field) and snapshots gain a `challenge` key that round-trips the full campaign including undo state and level, validated against the reachable envelope on restore.

### Records Schema (`core/App.roc:1649-1680`)

`records : Model -> Str` emits a JSON object (with `"{}"` fallback via `RocJson.encode_or`) containing 13 always-present fields (including `tzdb_version` and `tzdb_profile`) plus optional `instance_conflicts`/`dormant_instances` and `challenge` objects when `model.challenge.phase != 0`:

- **Base fields:** `app_id` (`"cal-shared"`), `replica` (`Str`), `viewer` (`Str`), `replicas` (`U64`), `ops` (`U64`), `visible` (`U64`), `conflicts` (`Str`), `steps` (`U64`), `last_msg` (`Str`), `freebusy` (`Str`), `buttons` (`Str`).
- **Conditional field:** `challenge` (JSON object from `encode_challenge_json(model)`), emitted only while a campaign is active or finished (`model.challenge.phase != 0`).

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (2,974 lines, 47 col-0 `expect` checks at `L2171–2960`, `wants = |_model| "{}"` at `L210–211`, `program` at `L158–168`, `stdio_program` at `L170–179`, `records` at `L1649–1680`, `app_id` at `L1653`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`), and standalone build scripts (re-audited `2027-01-02T09:03:00Z` / `2027-01-02T03:03:00-06:00` at `b8db97568ee4` by `Gemini (executing runtime exposes only the generic model name Gemini)`, seed `Gemini|2027-01-02T09:03:00Z|2027-01-02T03:03:00-0600`; 0 manifest/source drift; `compiled_by_producer: false`):

| Field                                       | Declared value                                                                                                                                                             | Verified source                                                                                                                     |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `cal-shared` / `Shared Calendar` / `0.1.0`                                                                                                                                 | `app.toml:2-4`, [`core/App.roc`](core/App.roc) (`core/App.roc:1653` `app_id`)                                                       |
| `[app].description`                         | Multi-writer shared calendar on a mergeable operation log, with concurrent-edit conflicts kept visible and per-viewer free/busy projection exported as RFC 5545 VFREEBUSY. | `app.toml:5`                                                                                                                        |
| `[app].primary_genre` / `genres`            | `productivity` / `["productivity", "dev-tool"]`                                                                                                                            | `app.toml:6-7`                                                                                                                      |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                                                                   | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`cal-shared.wasm`)                |
| `[interfaces.web].mode` / `route`           | `adapter` / `/cal-shared`                                                                                                                                                  | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                                    |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`                                                                  | `app.toml:18` (8 platforms)                                                                                                         |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                                                                                        | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`App.stdio_program`), [`stdio/build.sh`](stdio/build.sh) (`cal-shared-stdio`) |
| `[platforms].wasm_bundle`                   | `web/cal-shared-web.wasm`                                                                                                                                                  | `app.toml:21`, [`web/build.sh`](web/build.sh) (`--output=cal-shared-web.wasm`)                                                      |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                                                                              | `app.toml:22-23`, `wants = \|_model\| "{}"` at `core/App.roc:210-211` (`47` col-0 `expect` checks at `L2171-2960`)                  |

## Host ABI & Platform Contracts

This app implements the canonical host ABI and capability contracts documented in
[`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
[`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md),
[`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and
[`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md):

- **Entrypoint bindings:** `program/main.roc` wires `App.program` (`core/App.roc:158-168`) against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc), `web/main.roc` wires `App.program` (`core/App.roc:158-168`) against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`web/cal-shared-web.wasm`), and `stdio/main.roc` wires `App.stdio_program` (`core/App.roc:170-179`) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Manifest contract ([`app.toml`](app.toml)):** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`app.toml:22-23`).
- **Capability subscription (`wants`):** `core/App.roc:210-211` defines `wants = |_model| "{}"`, requesting no host capabilities under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and matching the pure manifest declaration in `app.toml:22-23`.

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` apps are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md) (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py); flat `r3` patch-series handoff follows the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`60` min).

The runtime records expose `tzdb_version` and `tzdb_profile` to identify the
currently executing pinned IANA rule subset (`pinned-current-rule-subset`).
This does not certify complete historical IANA data or identify the rule
version used to create a previously saved event. Save/ICS/op-log formats are
unchanged.

### Manifest (`app.toml`) Audit

- **Run:** `20270102-090300z` (`2027-01-02T09:03:00Z` / `2027-01-02T03:03:00-06:00`)
- **Model:** `Gemini (executing runtime exposes only the generic model name Gemini)`
- **Selection seed:** `Gemini|2027-01-02T09:03:00Z|2027-01-02T03:03:00-0600`
- **Base SHA:** `b8db97568ee4f946925d06ed0b147e990909e9cf`
- **Parity & doc drift fixed:** `id = "cal-shared"`, `name = "Shared Calendar"`, `version = "0.1.0"`, `purity = "pure"`, `permissions = []`; fixed stale `core/App.roc` references in `README.md` (`2,974` lines, `47` col-0 `expect` checks at `L2171-2960`, `program` `L158-168`, `stdio_program` `L170-179`, `wants` `L210-211`, `layout` `L1556-1557`, `records` `L1649-1680` with `13` always-present fields and `app_id: "cal-shared"` at `L1653`), `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`, `program/build.sh:11`, `web/build.sh:11,18`, and `stdio/build.sh:9`; zero code drift.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
