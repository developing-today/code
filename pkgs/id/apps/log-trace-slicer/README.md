# Log & Trace Latency Slicer

Ingest structured logs in JSONL, `key=value` logfmt, and syslog format, filter slices interactively, and compute exact integer-only (zero-float) status counts, latency percentiles (`min`/`P50`/`P90`/`P95`/`P99`/`max`), and error-burst timeline buckets with zero permissions.

## Commands

- `add <line>` — ingest one or more log lines (`\n`-separated):
  - JSONL: `{"level":"error","service":"auth","status":503,"latency_ms":420,"ts":1000,"msg":"upstream timeout"}`
  - logfmt: `level=warn service=api status=429 latency_ms=85 ts=1010 msg="rate limited"`
  - syslog: `[ERROR] auth: timeout 512ms`
- `filter level <level>` — filter by normalized severity (`trace`, `debug`, `info`, `warn`, `error`, `fatal`)
- `filter service <svc>` — filter by service name
- `filter status <op><num>` — filter by HTTP status (`>=500`, `<=499`, `>400`, `<400`, `=404`, `!=200`)
- `filter grep <substr>` — case-insensitive substring filter across message, service, level, and raw line
- `filter clear` — clear all active filters
- `slice` — display matching entries with active filter summary
- `stats` / `percentiles` — exact zero-float counts by level & HTTP status class (`2xx`/`3xx`/`4xx`/`5xx`), sorted `min`/`P50`/`P90`/`P95`/`P99`/`max` latency in ms, and error-burst timeline buckets
- `save <name>` / `load <name>` / `presets` / `unsave <name>` / `history` / `pin` / `unpin` — manage `id.workspace/v1` snapshots, `id-graph` proposals, and `id.backup/v2` BLAKE3 manifests
- `clear` / `example` / `reset` / `help`

## Input Limits

Each command accepts up to 4,096 UTF-8 bytes. Stored entries are capped at 200, saved presets at 16, and command history at 16. All latency statistics use exact `U64` arithmetic with zero floating-point operations.

## Hosts and checks

Each host uses the same pure Roc program and requests no permissions.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest metadata

Declared in `app.toml` (`id = "log-trace-slicer"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/log-trace-slicer"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/log-trace-slicer-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 57 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

## Challenge mode

Type `play` for an 8-round arcade challenge over this tool's subject
matter: guess the exact whole-number answer (`guess <n>` or a bare
number; `+`/`-`/`up`/`down` moves the pick, `guess` commits it), three
tries a round, three lives a campaign, `hint` (once a round, method
only) shaves 15 off the award, later rounds, streaks and tiers raise
it, and the live award, GOAL and DANGER (last try only) warnings are
shown each round. Commands are case-insensitive and whitespace-
agnostic; invalid guesses and extra words — challenge or tool
(`reset junk`, `clear junk`, …) — are rejected loudly without using a
try or mutating anything. The seed picks one of eleven numbers
variants and losing a life, quitting, or restarting rotates it, so
memorised or revealed answers do not replay. `score` shows progress
and, at the end, a grade (S/A/B/C/D; S/A require winning, a loss caps
at B, and flat tier pay does not inflate the grade); `quit` leaves a
live round only, never wiping a banked final score; `next` after a
win escalates to a harder, better-paying tier (tries drop to 2 at
tier 3 and 1 at tier 5), after a loss it retries with fresh numbers;
`reset` ends the challenge but preserves entries, filters and
presets. Each state shows a verbatim `Buttons: [cmd] ...` row of
exactly the commands live in that state (spent `hint` and dead
commands drop out; idle leads with `play`, not the entry-wiping
`example`), and the declared deck buttons use the same labels, so
the default-controls deck, auto text box, and Quake terminal all
drive the same parser — button-only win and loss are both possible.
Challenge state (including seed/tier/variant) persists in snapshots;
forged or inconsistent states (score outside the exact reachable
bounds for the rounds cleared and final streak, streak/lives
contradictions, non-numeric fields, out-of-range tier/variant)
restore idle, and legacy snapshots without a game field (or with
the old 8-field game state) restore as before.

## Host ABI & Platform Contracts

This app targets the `id` host ABI contracts and exposes three thin platform wrappers over `core/App.roc`:

- **Platform ABI Specs**:
  - [`roc-world` ABI](../../examples/roc-world/ABI.md) — Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) guest entry point in `program/main.roc` exporting `App.program` (`[program] kind = "roc-world"`, `source = "program/"`).
  - [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) — browser WebAssembly entry point in `web/main.roc` exporting `App.program`, built to `web/log-trace-slicer-web.wasm` and served via web adapter route `/log-trace-slicer`.
  - [**`roc-stdio`**](../../examples/roc-stdio/README.md) — native `x64musl` 3-callback CLI inspection/REPL entry point in `stdio/main.roc` exporting `App.stdio_program`.
- **Manifest & Surface Contract (`app.toml`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  - `default_surface = "semantic"`, `line_mode = true`
  - `purity = "pure"`, `permissions = []`
- **Host Effect Subscriptions (`wants`, `core/App.roc:112-113`)**: `core/App.roc` defines `wants = |_model| "{}"`, declaring no host subscriptions or outbound requests per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), matching `purity = "pure"` / `permissions = []` with zero runtime ABI drift.
