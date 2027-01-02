# Manual clock for Timers

Graph release demos (#32440) run the admitted app with a fixed input script
and no permission to read the time or schedule alarms. The existing `now`
command answers a pending time request, but the guest has already requested
host access by that point.

Add an explicit `manual <unix ms>` command for idle sessions. Apply timed
commands immediately, advance only on `now`, and ring due timers in the app.
Label this clock in the view. Save manual sessions under a distinct tag so
older hosts cannot interpret simulated timers as real alarms. Keep the
default host snapshot and capability protocol unchanged. Allow `host` to
return to normal operation once the user has removed all timers.

**Verified when** the Roc tests show that the form examples pause tea at
four minutes, leave Pomodoro running and survive a save and reload without
any host requests. The same tests must show that live work prevents a mode
change, manual time can advance after reload, and switching back resumes
normal host requests.

## Implemented contract (`core/App.roc` & `app.toml`)

Verified against [`pkgs/id/apps/timers/core/App.roc`](../../core/App.roc) and [`pkgs/id/apps/timers/app.toml`](../../app.toml) (see also [`pkgs/id/apps/timers/README.md`](../../README.md)):

- **Commands & mode guards (`switch_clock`, `handle_clock`):** `manual <unix ms>` requires a single positive integer argument (`ms != 0`) and an idle session (refusing live timers or pending host capability replies with `ERROR: clock busy (cancel or clear timers and finish pending requests)`). `now <unix ms>` advances the clock monotonically (rewinds return `ERROR: clock_backwards`). `host` takes no arguments, requires an idle session, and resets `has_now = Bool.False` and `now_ms = 0` so the next timed command queries the host's `time.now`.
- **View label & capability suppression:** `clock_text` renders `"manual <HH:MM:SS>"` (UTC) in manual mode; `wants(model)` returns `"{}"` with zero `time.now`, `schedule.at`, or `schedule.cancel` requests (`reschedule` is a no-op while `model.manual` is `Bool.True`).
- **Snapshot isolation (`TMR1-manual`):** `snapshot` tags manual sessions with `"v": "TMR1-manual"` (vs. `"TMR1"` for host sessions). `restore` rejects `"TMR1-manual"` payloads with `now_ms == 0` and strips any smuggled `scheduled`, `requests`, or `awaiting` arrays.
- **Manifest & ABI boundary:** [`app.toml`](../../app.toml) declares `id = "timers"` (`Timers`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`), `purity = "impure"`, `permissions = ["time.now", "schedule.at", "schedule.cancel"]` (governed by [`WANTS_PROTOCOL.md`](../../../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../../../examples/roc-world/ABI.md#capability-protocol)), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/timers-web.wasm"`, and all eight platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) binding [Plaza ABI v1](../../../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`), [`roc-web-wasm` ABI v1](../../../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`), and native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../../../examples/roc-stdio/README.md).

## Scheduled CI coverage

Tracked under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-roc-game.yml`](../../../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` / `cron: "17 7 * * *"` and `workflow_dispatch`)
- [`.github/workflows/id-check.yml`](../../../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` / `cron: "41 8 * * *"` and `workflow_dispatch`)
