# Timers

Named countdown timers and a Pomodoro cycle that keep ringing while the app is
closed (#21554). By default each running timer is one host `schedule.at` fire at the
moment it ends, so the host wakes the app to ring it.

## Commands

| Command                            | Effect                                                                                                  |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `start <name> <duration>`          | Count down `25m`, `90s`, `1h30m` or a bare number of minutes, up to 7 days.                             |
| `pause <name>` / `resume <name>`   | Hold a timer with what is left, then carry on from the new time.                                        |
| `cancel <name>`                    | Drop a timer and its fire.                                                                              |
| `clear`                            | Drop the timers that have rung.                                                                         |
| `pomodoro [work short long every]` | Work and break phases in minutes, 25, 5 and 15 with a long break after every 4th work phase by default. |
| `skip`                             | End the current Pomodoro phase now without ringing.                                                     |
| `manual <unix ms>`                 | Start an offline clock while idle. No host alarms will be sent.                                         |
| `now <unix ms>`                    | Advance the manual clock or supply a time on a host without `time.now`.                                 |
| `host`                             | Return to the host clock while idle.                                                                    |
| `help` / `quit`                    | Show the command summary, or end the session (`BYE timers`).                                            |

Timer names are 1 to 24 ASCII letters, digits, `-`, or `_`.

## How time works

By default, `start`, `pause`, `resume`, `pomodoro` and `skip` need the current time. They
wait in a queue of at most 16 while the app asks the host for `time.now`, and
the answer applies them in order. The app then rings any timer already past
its end and asks for one `schedule.at` per running timer, cancelling the fires
it no longer wants.

A fire rings its timer. A Pomodoro phase hands over to the next one, which
starts where the last ended, so the cycle keeps going while the app is
closed. A phase found long past its end when the time arrives rings once and
the next phase starts from now. A fire for a timer that has since been
paused, cancelled or changed is ignored.

Snapshot and restore keep the timers, the fires the host holds, the pending
requests and the queue. At most 16 timers run at once.

### Manual clock

For a reproducible session, run `manual 1766560000000` before starting any
timers. The view marks the clock as manual. Commands take effect immediately
at the displayed time. Only `now <unix ms>` advances the clock, so alarms
cannot ring while the app is closed. Time moves forward only.

For example, run `start tea 4m`, `pomodoro 25 5 15 4`, then `pause tea`.
Tea has four minutes left. Run `now 1766561500000` to finish the first
Pomodoro work phase. To return to live time, run `cancel tea`,
`cancel pomodoro`, then `host`. Both clock changes require an empty timer
list and no outstanding work. Use `clear` to remove completed timers.

See the [manual clock design](docs/2026-12-28T18-30-37Z_design_manual_clock/2026-12-28T18-30-37Z_design_manual_clock.md).

## Wants, Records, and Snapshots

Implemented in `core/App.roc`:

- **`wants`**: returns `"{}"` when no capability requests are pending, or `{"v":1,"subscribe":[],"requests":[...]}` carrying queued `time.now`, `schedule.at`, and `schedule.cancel` requests.
- **`records`**: emits JSON with `app_id` (`"timers"`), `timers` (each with `name`, `pomo`, `phase`, `round`, `work`, `short`, `long`, `every`, `length`, `state`, `ends_at`, `remaining`), `running`, `waiting`, `fires_scheduled`, `rang`, `refused`, `steps`, and `last_msg`.
- **`snapshot` / `restore`**: encodes JSON tagged `"v": "TMR1"` with `timers`, `scheduled`, `counter`, `requests`, `has_now`, `now_ms`, `next_sid`, `awaiting`, `rings`, `fired`, `refused`, `steps`, and `last_msg`. Manual sessions use the separate tag `"TMR1-manual"` and restore without pending requests, schedules, or queued commands. `restore` validates the tag, deduplicates timers (capped at 16), filters invalid queued commands (capped at 16), and falls back to `init(0)` on decode or version failure.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/timers/app.toml` and verified against `core/App.roc` and the host adapters (conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "timers"`, `name = "Timers"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/timers"`), `wasm_bundle = "web/timers-web.wasm"`.
- **Supported Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`, `line_mode = true`).
- **Purity & Permissions:** `purity = "impure"`, `permissions = ["time.now", "schedule.at", "schedule.cancel"]`, matching `wants` in host mode.
- **Adapter Bindings:** `program/main.roc` and `web/main.roc` export `program = App.program`; `stdio/main.roc` exports `program = App.stdio_program`.

## Build & Verification

The inline `expect` tests live in `core/App.roc`. From the repository root, run

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/timers/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/timers/program/build.sh   # -> program/timers.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/timers/web/build.sh       # -> web/timers-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/timers/stdio/build.sh     # -> stdio/timers-stdio
```

## Manifest Drift Audit

- **Audit Anchor:** `e31e9bc99ced` (`origin/main`)
- **Manifest (`app.toml`):** `id = "timers"`, `name = "Timers"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres` = [`productivity`, `dev-tool`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/timers"`), `[platforms]` (all 8 standard targets, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/timers-web.wasm"`, `purity = "impure"`, `permissions = ["time.now", "schedule.at", "schedule.cancel"]`).
- **Source Verification:** `core/App.roc` (1163 lines) exports `program` (`L71-81`) and `stdio_program` (`L83-92`), defines `wants` (`L138-150`, `RocCap.requests(model.cap)` emitting `time.now`, `schedule.at`, and `schedule.cancel` requests or `"{}"` when empty), and contains 30 inline `expect` assertions (`L924-1157`). Entrypoints `program/main.roc:L10` (`App.program`), `web/main.roc:L10` (`App.program`), and `stdio/main.roc:L10` (`App.stdio_program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
