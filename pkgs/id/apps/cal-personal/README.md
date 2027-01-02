# Personal Calendar (cal-personal)

A personal calendar for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `web/cal-personal-web.wasm`), and the first app of the Starter Conformance Library calendar family (#21552).

## Features

- Events with a start, a duration, a title and an optional recurrence: daily, weekly (on chosen weekdays), monthly or yearly, with an interval and either a count or an end date.
- RFC 5545 iCalendar import and export. Import reads `VEVENT` with `UID`, `DTSTART`, `DTEND` or `DURATION`, `SUMMARY`, `RRULE`, `RDATE` and `EXDATE`, unfolds folded lines, and reads the first `VALARM` whose `TRIGGER` is a duration at or before the start as the event's alarm; other nested components are ignored. Export writes CRLF lines folded at 75 octets. Importing an export gives the same export.
- Recurrence follows RFC 5545: `DTSTART` is the first instance, `COUNT` counts instances an `EXDATE` later removes, and explicit dates are unioned with generated starts before exclusions (duplicates do not consume COUNT). A monthly event on the 31st or a yearly one on February 29 skips the months or years without that day.
- A month grid (Monday first) and an agenda list.
- Alarms: `alarm <uid> <minutes>` reminds that many minutes (up to four weeks) before every instance, and `alarm <uid> off` drops it. At most 32 events carry one. The app asks the host for `time.now`, then keeps each alarmed event's next fire inside the 30 day horizon scheduled with `schedule.at`, cancels fires that no longer apply with `schedule.cancel`, and on a fire shows `ALARM <uid> <title> at <date time>` and schedules the next instance. A platform without these capabilities still stores, imports and exports alarms.
- The calendar itself is deterministic; only alarms need the host (`purity = "impure"`, permissions `time.now`, `schedule.at` and `schedule.cancel`). Snapshot and restore carry the events as their own `.ics` export, plus the pending requests and scheduled fires.

## Manifest & Capabilities

`app.toml` declares app ID `cal-personal` (`name = "Personal Calendar"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/cal-personal` (`mode = "adapter"`, `wasm_bundle = "web/cal-personal-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, and `permissions = ["time.now", "schedule.at", "schedule.cancel"]` across all 8 declared platforms.

`core/App.roc` implements `wants : Model -> Str`, returning `"{}"` when idle or a v1 envelope `{"v":1,"subscribe":[],"requests":[...]}` carrying outstanding `time.now`, `schedule.at`, and `schedule.cancel` capability requests.

## Limits of this slice

Times are kept to the minute; a floating time is read as UTC. An event whose `DTSTART` names a `TZID` keeps its wall-clock time in that zone and repeats in it, so a 09:00 meeting stays at 09:00 across daylight saving. Zones come from a pinned table of 72 IANA zones with their current rules, checked against tzdb 2025b, plus the Windows zone names Outlook writes (`Eastern Standard Time` and the like). A time the spring change skips reads with the offset before the change, and a time the autumn change repeats reads as its first instance (RFC 5545 section 3.3.5). Export writes `TZID` times with a `VTIMEZONE` built from the same rules; a file's own `VTIMEZONE` is not read. An event in a zone outside the table, one dated before its zone's current rules took effect, or one whose `RRULE` uses a part not listed above (such as `BYMONTHDAY` or `BYDAY=2MO`) is skipped on import and counted with its reason. Views show times in UTC. `DTSTAMP` repeats `DTSTART` in UTC, since the app has no clock. The core can also write and read RFC 9557 (IXDTF) timestamps such as `2026-03-08T03:30:00-04:00[America/New_York]`; reading one refuses an offset that disagrees with its zone at that instant, so a skipped spring time is an error rather than a guess. Its conformance vectors sit with the time-zone tests in `core/App.roc` (#22988).

## Commands

- `add <YYYY-MM-DD> <HH:MM> <minutes> <title>`
- `add-ixdtf <timestamp> <minutes> <title>`: add an exact annotated timestamp using the pinned zone rules (for example, `2026-07-15T13:00:00Z[America/New_York]`). Z and -00:00 identify the UTC instant; an explicit numeric offset must agree with the named zone. UTC/Etc/UTC supported. The current wall-minute save format cannot preserve the second instance of a repeated DST minute, so it refuses that input rather than shifting the appointment. Unknown zones, unsupported historical rules, and nonzero seconds are also refused. This shares ordinary creation and the Date Quest lock.
- `allday <YYYY-MM-DD> <days> <title>`
- `repeat <uid> daily|weekly|monthly|yearly [every N] [count N] [until YYYY-MM-DD] [on MO,WE]`
- `skip <uid> <YYYY-MM-DD>`
- `alarm <uid> <minutes>`, `alarm <uid> off`
- `zone <uid> <tzid>` (keeps the wall-clock time and reads it in that zone), `zone <uid> utc`
- `remove <uid>`
- `month <YYYY-MM>`, `next`, `prev`
- `agenda <YYYY-MM-DD> [days]`
- `import <ics text>` (the whole calendar in one event, line breaks kept)
- `ics <content line>` (one line at a time; `ics END:VCALENDAR` imports what was collected)
- `export`
- `help` (show the command summary and idle button row)
- `quit` (end the session with `BYE cal-personal`, or exit Date Quest if active)
- `challenge` (aliases `play`, `quest`, `restart`), `answer <n>` (aliases `guess`, `ans`; or a bare number), `hint` (alias `clue`), `challenge off` (Date Quest; see below). Commands are case-insensitive, bracketed button labels such as `[challenge off]` work as typed, and extra words after a fixed-arity command are rejected with a notice instead of being ignored.

## Date Quest (challenge mode)

`challenge` starts Date Quest, an arcade run of six escalating calendar-maths rounds — days in February, weeks-and-days totals, weekday offsets, recurrence counts, month spans, and year spans — seeded by the app seed (so runs differ between seeds, including seeds past the small moduli cycle) and never touching your events. The view shows a `GOAL:` line, the HUD (`SCORE=`, `DEBT=`, lives, streak, tries, hints), the current question, and a state-aware `Buttons: [...]` row whose labels are exact commands accepted verbatim, brackets included (`Buttons: [challenge] [help]` when idle, `[hint] [help] [challenge off]` mid-round, `[next] [challenge] [challenge off] [help]` after a finish). Answer with `answer <n>` or a bare number; you get too-high/too-low feedback, three tries per round, and three lives (running out of tries costs a life and reveals the answer, with a `DANGER` warning whenever you are on your last try or life). Correct answers score more in later rounds and build a streak bonus, but each wrong try already spent cuts the round's gain by 20 and a sloppy correct answer does not build the streak, so probing is not free. `hint` costs 30 points, once per round and at most three per run; any shortfall becomes debt that survives quit, restart and snapshot restore and is repaid from later gains (and deducted for the grade), so it is never free. While a round is unfinished the calendar tool is locked — month/agenda/export/import and event edits are refused and the grid, agenda, `.ics` and raw game state are hidden — so it cannot be used as an oracle; it unlocks as soon as the run finishes or exits, with events and month cursor preserved. Junk, extra words and locked commands are `ERROR:` replies that change nothing but the message. Surviving all six rounds wins, losing all three lives loses, and either finish shows `SCORE=` and a `GRADE=` (S/A/B/C/D/F, on the score net of debt); `next` after a win starts the next, harder level (capped at 50) and after a loss an easier one (floored at 1), `challenge` restarts at level 1 with re-rolled questions (abandoning a progressed run adds 25 debt, so revealed answers cannot be replayed for free), and `challenge off` or `quit` leaves the game and returns to the calendar. The stored game state carries the seed, run nonce, hint count and debt with a checksum, and implausible states (score past the completed rounds' maximum, zero tries, a streak surviving a spent try, over-cap hints/debt) are rejected on restore; legacy seven- and nine-field snapshots without them still restore unchanged and upgrade on their next move, and the debt/run counters travel as additive snapshot keys only when nonzero.

## Records, Snapshots, and Restore

Implemented in `core/App.roc`:

- **`records`**: emits JSON with `app_id` (`"cal-personal"`), `buttons`, `month`, `events`, `month_occurrences`, `steps`, `alarms_scheduled`, `alarms_fired`, `alarms_refused`, `last_msg`, and `ics`, plus additive `challenge_hud`, `challenge_goal`, `challenge_prompt`, and `challenge_buttons` fields while Date Quest is active. While a Date Quest round is unfinished, `month` and `ics` are masked as `"locked"` and `month_occurrences` is `0`.
- Explicit `RDATE` accepts up to 512 DATE or minute-precision DATE-TIME values in the event clock. Different zones, nonexistent local times, mismatched date types, PERIOD values, and unsupported seconds refuse the full event with reason `rdate`; they never overwrite an event with missing instances.
- **`snapshot` / `restore`**: encodes JSON tagged `"CAL1"` or `"CAL2"` with `ics`, `next_id`, `month`, `agenda_from`, `agenda_days`, `pending`, `exported`, `steps`, `last_msg`, `counter`, `requests`, `has_now`, `now_ms`, `next_sid`, `scheduled` (each alarm with `sid`, `req`, `uid`, `at`, `start`), `fired`, and `refused`, plus additive `game`, `seed`, `quest_debt`, and `quest_runs` keys when non-default. `restore` accepts `"CAL1"` and `"CAL2"` (CAL2 is emitted only for events with explicit recurrence dates; older CAL1 saves retain their encoding), re-imports `ics`, keeps only scheduled alarms with valid app-generated identifiers (`sid` starting with `alarm-` up to 26 UTF-8 bytes, `req` starting with `r`, non-empty `uid`), validates Date Quest reachability, and falls back to `init(0)` on decode or version failure.

## Build & Verification

`core/App.roc` includes `118` inline `expect` tests (`L3041-3898`) covering recurrence, iCalendar import/export, time zones and RFC 9557 (IXDTF) timestamps, host alarms, snapshots, and Date Quest.

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cal-personal/core/main.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/cal-personal && bash program/build.sh'  # -> program/cal-personal.wasm
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/cal-personal && bash web/build.sh'      # -> web/cal-personal-web.wasm
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/cal-personal && bash stdio/build.sh'    # -> stdio/cal-personal-stdio
```

## Manifest & Host ABI Contracts

- **Manifest (`app.toml`):** `id = "cal-personal"`, `name = "Personal Calendar"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/cal-personal"`.
- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/cal-personal-web.wasm"`, `purity = "impure"`, `permissions = ["time.now", "schedule.at", "schedule.cancel"]`).
- **Specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) (driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Entrypoints:** `program/main.roc` binds `App.program` (`core/App.roc:147`) against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc); `web/main.roc` binds `App.program` (`core/App.roc:147`) against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc); `stdio/main.roc` binds `App.stdio_program` (`core/App.roc:154`) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc).
- **Capability Wants:** [`core/App.roc`](core/App.roc) (lines 193–205) encodes pending `RocCap.requests(model.cap)` (`time.now`, `schedule.at`, `schedule.cancel`) into `{"v":1,"subscribe":[],"requests":[...]}` and returns `"{}"` when idle (exercised by inline `wants` `expect` checks at `core/App.roc:3273`, `3332`, `3339-3340`, `3352`, `3363-3364`, and `3384`; 118 inline `expect` checks total across `L3041-3898`), matching [`app.toml`](app.toml) lines 22–23.

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), platform entrypoints, and build scripts:

| Manifest Field                              | Declared Value                                                | Source / Build Verification                                                                                                                                                                                                 | Status  |
| :------------------------------------------ | :------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------ |
| `[app].id` / `name` / `version`             | `"cal-personal"` / `"Personal Calendar"` / `"0.1.0"`          | Matches `app_id` `"cal-personal"` in `records` (`core/App.roc:2681`) and README title                                                                                                                                       | Aligned |
| `[app].primary_genre` / `genres`            | `"productivity"` / `["productivity", "dev-tool"]`             | Matches RFC 5545 calendar and alarm tool in `core/App.roc`                                                                                                                                                                  | Aligned |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                  | `program/main.roc:2,10` binds `roc-world` platform to `App.program` (`core/App.roc:147`)                                                                                                                                    | Aligned |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/cal-personal"`                 | Matches web adapter mount and `web/main.roc:2,10` (`App.program`)                                                                                                                                                           | Aligned |
| `[platforms].supported`                     | 8 platforms (`roc-world` .. `roc-ssh`)                        | `program/`, `web/`, and `stdio/` (`stdio/main.roc:10` -> `App.stdio_program` at `core/App.roc:154`) all present                                                                                                             | Aligned |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                                         | Semantic layout with line commands accepted across all hosts                                                                                                                                                                | Aligned |
| `[platforms].wasm_bundle`                   | `"web/cal-personal-web.wasm"`                                 | Matches `--output=cal-personal-web.wasm` in `web/build.sh:11`                                                                                                                                                               | Aligned |
| `[platforms].purity` / `permissions`        | `"impure"` / `["time.now", "schedule.at", "schedule.cancel"]` | Matches `wants` (`core/App.roc:193-205`) issuing Request caps `time.now` (`L1013`), `schedule.cancel` (`L1105`), and `schedule.at` (`L1110`) per `WANTS_PROTOCOL.md:266,282-283`; 118 inline `expect` checks (`L3041-3898`) | Aligned |

The runtime records expose `tzdb_version` and `tzdb_profile` to identify the
currently executing pinned IANA rule subset (`pinned-current-rule-subset`).
This does not certify complete historical IANA data or identify the rule
version used to create a previously saved event. Save/ICS/op-log formats are
unchanged.

Detached `RECURRENCE-ID` import supports a bounded initial profile: minute-exact UTC timed, explicit all-day DATE or same pinned named-zone recurring masters and their single-instance moves/cancellations in the same import or an explicit later local import against the canonical saved master. A later unversioned detached import replaces the same original identity; orphan, duplicate or versioned (SEQUENCE) standalone changes are refused, and an invalid master present in the same file never falls back to an older one. This is not network invitation revision ordering. Exceptions are exported separately and stored via CAL4; older CAL1/2/3 imports remain accepted. Duplicate, orphan, different-zone, nonexistent or pre-rule named wall times, mismatched DATE/DATE-TIME, RANGE and detached instances with their own VALARM are refused. Master reminders are inherited at actual projected starts; cancelled occurrences are omitted and collisions within the same series/start share one reminder with occurrence titles. A stale host fire after a local change is suppressed. Named times use the existing first-fold convention; the stored exception identity remains in the master's wall clock and its displayed occurrence is projected to UTC. Rule, skip and zone edits on a master with exceptions are refused until those edits can preserve exception semantics; remove or replace a complete series explicitly.
