# Serial Baud Timing

Frame time, throughput, transfer time and baud error for a UART setting.

Enter `uart 9600 8 n 1 16000000` in a line-based host: 9600 baud, eight data bits, no parity, one stop bit, and a 16 MHz clock.

One 8N1 frame is ten bit times: one start bit, eight data bits and one stop bit. At 9600 baud that frame takes 10 / 9600 s = 1041.67 µs, and 9600 / 10 = 960 whole bytes go out each second. One MiB is 1,048,576 bytes, so 10,485,760 bits at 9600 bits/s take 1092.27 s. A 16 MHz clock oversamples sixteen times, so the nearest divider is round(16,000,000 / 153,600) = 104. At divider 104 the line runs at 16,000,000 / 1664 = 9615.38 bits/s, which is 0.16% fast.

Drop the clock (`uart 115200 8 e 2`) and the app reports the frame length, frame time, throughput and one-MiB transfer time only. Parity is `n`, `e` or `o`; stop bits are 1 or 2; data bits are 5 to 9; the baud rate is 1 to 1,000,000,000 and the clock, when given, is 100,000 to 1,000,000,000 Hz.

Every figure is exact integer arithmetic over the frame length: hundredths of a microsecond for frame time, whole bytes for throughput, hundredths of a second for the transfer, the nearest whole oversampling divider, and the baud error in hundredths of a percent rounded half up away from zero. Nothing passes through floating point, and a rejected command leaves the previous plan in place.

`example` shows the figures above. `reset` abandons any live round but preserves the plan, bank, campaign and hint debt, and rotates the challenge questions to a new variant, so it cannot be used to farm hints or replay the same paper. The WebAssembly, world, stdio and line hosts run the same Roc logic, and the app uses no network services.

## Oracle

`apps/serial-baud-timing/core/App.roc` carries 61 inline `expect` tests covering the hand-computed expectations for 9600 8N1 with a 16 MHz clock, 115200 8E2, an exact divider (1,536,000 Hz at 9600 gives divider 10 and no error), a divider that falls short (1 MHz at 9600 gives divider 7 and -6.99%), 1 baud, the refusal set, and challenge-mode state/restore bounds. Rendered panel lines format frame times with ASCII `us` (`Frame time: 1041.67 us`) and signed baud error (`Baud error: +0.16%`). `test-web.mjs` recomputes every figure with its own reference implementation over the built WASM.

The issue that requested this app stated one megabyte at 115200 8N1 takes about 90.7 s. The exact figure is 91.02 s for 1,000,000 bytes and 109.23 s for one MiB of 12-bit 8E2 frames, so the app reports the computed value and the README states the basis rather than repeating the issue's approximate number.

## Interactive Commands & Input Limits

Alongside `uart`, `example`, and `reset`, `help` prints the 8N1 summary and usage string. Commands must be single-line and at most 160 UTF-8 bytes (`Commands.read(raw, 160)` in `core/App.roc`); parity accepts case-insensitive `n`/`N`, `e`/`E`, or `o`/`O`. `reset` (`reset_model` in `core/App.roc`) also banks a finished win (`game_status == 2`) and advances `game_campaign` before clearing the round.

## Manifest & Adapters

`app.toml` declares app ID `serial-baud-timing` (`name = "Serial Baud Timing"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/serial-baud-timing` (`mode = "adapter"`, `wasm_bundle = "web/serial-baud-timing-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

`core/App.roc` wraps `program` with `Panel.keep_status`, declares `wants = |_model| "{}"`, emits `records = |model| Panel.records(panel(model))`, and exports `stdio_program` for line-oriented hosts. `snapshot` serializes the active plan as `uart <baud> <data> <n|e|o> <stop> [clock]` with an optional challenge suffix `; game <level> <score> <lives> <tries> <status> <hints> <streak> <pick> [<bank> <campaign> [<variant> <debt>]]` (9, 11, or 13 words); `restore` replays segments and requires `replayed.ok` and `snapshot(replayed) == text` before accepting a challenge state.

Source layout: `core/` (`App.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), `web/` (`main.roc`, `build.sh`), and `test-web.mjs`. Build and test commands: `roc test core/main.roc`, `bash program/build.sh`, `bash web/build.sh`, `bash stdio/build.sh`, and `node test-web.mjs`.

## Challenge mode

Type `play` for an 8-round challenge over this calculator's own maths:
guess the exact whole-number answer (`guess <n>` or a bare number, or move
the pick with `+1`/`+10`/`+100`/`+1000`/`+10000` and the matching `-`
steps, then commit with `guess` — a button-only win is feasible). Three
tries a round, three lives a campaign; streaks raise the award and a
wrong guess ends the streak. One `hint` a round gives the formula only
and charges 15 hint debt (capped at 120), repaid out of future awards;
the debt survives failing the round, `quit`, `reset` and retrying, so a
hint is never free. An invalid guess (not a whole number from 1 to
1,000,000, or extra words) and any other junk are refused with a notice
and change nothing. Commands are case-insensitive. `score` shows the
standing, `quit` leaves keeping the bank, campaign and debt, and while a
round is live the calculator is paused and its figures are hidden (they
would be an answer oracle), `example` included. Winning shows an S–F
grade against the campaign's perfect score; typing `next` banks the
score and starts a harder campaign (two tries a round, then one, for a
bigger award), while losing and typing `next` retries the same campaign
with the bank intact. A perfect first campaign (every answer first try,
no hints) scores 2020, grade S. The seed picks one of four question
variants (seed 0 is the legacy paper) and `quit`, `reset` and `next`
rotate it, so the worked example above is not necessarily a round's
answer and a replay is never the same paper. The calculator plan
survives every restart. Buttons are state-aware and labelled with the
verbatim commands for the current state — `Buttons: [example] [play]
[score] [help]` when idle, `[guess]` plus the pick steps, `[hint]`
(while unused), `[score] [quit] [help]` during a round, `[next]
[example] [score] [quit] [help]` after a finish — declared for the
default-controls deck; text input and the Quake terminal drive the same
commands. A saved-game line is restore-only: typing one is refused, and
restore rejects states outside the reachable bounds (score beyond the
perfect score for the rounds completed, more than one hint, a streak
longer than the rounds completed, debt that is not a multiple of 15 up
to the cap), so a win cannot be forged. Legacy snapshots without
bank/campaign or variant/debt fields restore exactly.

## Manifest & Platforms

`app.toml` declares `[app]` (`id = "serial-baud-timing"`, `name = "Serial Baud Timing"`,
`version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`),
`[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`,
`route = "/serial-baud-timing"`), and `[platforms]` (`supported = ["roc-world", "roc-web-wasm",
"roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/serial-baud-timing-web.wasm"`,
`purity = "pure"`, `permissions = []`). `core/App.roc:72` defines `wants = |_model| "{}"` and
contains 61 inline `expect` checks. All three build scripts (`program/build.sh`, `web/build.sh`,
and `stdio/build.sh`) are standalone build scripts.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/serial-baud-timing/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/serial-baud-timing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/serial-baud-timing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/serial-baud-timing/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1
  (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`,
  `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports
  `web_error_ptr` / `web_error_len`) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & Callbacks (`core/App.roc`)**: declares `wants = |_model| "{}"`
  (`core/App.roc:71-72`), matching `purity = "pure"` and `permissions = []`
  in `app.toml` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol);
  exports `program` (`L27`), `stdio_program` (`L34`), `layout` (`L132`),
  `records` (`L138`), `snapshot` (`L284`), and `restore` (`L296`).
- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) (`purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:72` and 61 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

## Manifest Drift Audit

- **Audit Anchor:** `86ef04cf553c` (`origin/main`)
- **Manifest (`app.toml`):** `id = "serial-baud-timing"`, `name = "Serial Baud Timing"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres` = [`productivity`, `dev-tool`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/serial-baud-timing"`), `[platforms]` (all 8 standard targets, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/serial-baud-timing-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `core/App.roc` (950 lines) exports `program` (`L27`) and `stdio_program` (`L34`), declares `wants = |_model| "{}"` (`L71-72`), and defines 61 inline `expect` assertions (`L321-937`). Entrypoints `program/main.roc:L10` (`App.program`), `web/main.roc:L10` (`App.program`), and `stdio/main.roc:L10` (`App.stdio_program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
