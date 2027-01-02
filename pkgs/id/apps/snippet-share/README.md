# Snippet Share

Keep text and code snippets under their SHA-256 hash, offline. The same text always gets the same address, a snippet never changes once stored, and an optional lease makes it disappear after a set number of minutes.

Try `example`: it stores a three-line Rust snippet with a 60-minute lease under `7144754e4118...`. `raw 7144754e` then returns the text byte for byte, and after `wait 60` the same request reports that the snippet is gone.

Commands work the same on every host:

- `line <text>` adds a line to the draft exactly as typed after `line` and one space, keeping spaces, tabs and empty lines. `draft` shows it and `clear` empties it.
- `paste` stores the draft, optionally with `lang rust` and `ttl 60` (minutes, up to a week). Up to 20 snippets can be live at once.
- `get <hash>` shows a snippet with line numbers, size and lease; `raw <hash>` shows only its text. Four or more hex digits of the hash are enough when they match one snippet.
- `diff <hash> <hash>` compares two snippets line by line: `-` lines are only in the first, `+` lines only in the second.
- `list` shows the live snippets and `wait <minutes>` moves the clock forward.
- `example`, `reset` and `help`.

## Arcade challenge: Lease Runner

`challenge` starts a five-round arcade run over the snippet-share's own rules — lease arithmetic, stored byte counts, diffs, expiry order, and finally the 20-snippet cap. Every screen states its `GOAL:` and `DANGER:` lines. The goal is to recover all five snippets before your 3 integrity runs out. Each round shows numbered options and a verbatim, state-aware `Buttons:` row (the `hint` button disappears once bought or unaffordable, `next` at the top level); typing the same commands takes the same path as the buttons. A run starts with 50 score, a correct guess pays 100–400 by round (more at higher levels), a wrong guess costs score (25 at level 1, +5 per level) and 1 integrity (losing all 3 ends the run), and one `hint` per round costs score (30 at level 1, +5 per level) and is refused when the score cannot pay it. Faults — wrong guesses plus bought hints — set the grade: a win grades S/A/B/C by faults, a loss D/E/F by the round reached, so every grade is reachable. Junk and extra-argument commands are loud `ERROR:`s that change nothing. Winning all five rounds offers `next` — a harder level with shifted numbers and steeper penalties, score carried over — while `restart` replays the level from 50 and `quit` returns to the tool. The init seed shifts the first run's numbers and answer positions, and every restart or re-entry (including after `reset`) rotates them again, so a memorised answer sequence or an eliminated option never carries into a fresh run.

While a run is live the snippet-share itself is locked: `line`, `paste`, `get`, `raw`, `diff`, `list`, `wait`, `clear`, `draft` and `example` are refused, so the tool cannot be used as an oracle to check an answer, and neither the view nor a hint ever names the correct option. Snippets and the draft are kept untouched underneath and are usable again after `quit`.

The snapshot is the list of accepted commands (a fresh game start with a rotated variant is logged as e.g. `restart#1`; legacy plain entries still restore to their original questions), so a restored session replays to the same snippets, clock, view and challenge state. Score exists only as the result of replaying accepted moves, so a forged snapshot cannot inject score — a forged variant is only a reachable seeded/restarted state that still has to be played — and any refused or unknown command in a snapshot restores the empty snippet-share. The app makes no network requests.

## Platforms and manifest

Declared in `app.toml` (`id = "snippet-share"`, `name = "Snippet Share"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, route `/snippet-share`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/snippet-share-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
- **Surface & execution:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `core/App.roc:85`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); 48 inline `expect` checks)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/snippet-share/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/snippet-share/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/snippet-share/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/snippet-share/stdio/build.sh
node pkgs/id/apps/snippet-share/test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:87-88`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).

## Manifest Drift Audit

Audited at base `663af9fa8cc915acc67e05cdf5c98450175118f9` (run `20270102-181122z`, model `Gemini (executing runtime only exposes the generic name Gemini)`, `2027-01-02T18:11:22Z` / `2027-01-02T12:11:22-06:00`, seed `Gemini|2027-01-02T18:11:22Z`; `compiled_by_producer: false`):

- **Manifest:** `pkgs/id/apps/snippet-share/app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "snippet-share"`, `name = "Snippet Share"`, `version = "0.1.0"` (matching `title = "Snippet Share"` at `core/App.roc:76` and `app_id = "snippet-share"` at `core/App.roc:77`).
- **Classification:** `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"` (`program/main.roc:10` -> `App.program` `core/App.roc:10–20` via `Panel.keep_status`; `program/build.sh:16` -> `snippet-share.wasm`), `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/snippet-share"` (`web/main.roc:10`; `web/build.sh:16` -> `snippet-share-web.wasm`).
- **Platforms:** 8 declared (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/snippet-share-web.wasm"` (`stdio/main.roc:10` -> `App.stdio_program` `core/App.roc:22–31`; `stdio/build.sh:14` -> `snippet-share-stdio`).
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** 1,086 lines; `wants = |_model| "{}"` (`L87–88`); `records` (`L102–108`, appending `transclude_refs`); `snapshot` (`L823–824`), `restore` (`L836–837`); **50** col-0 inline `expect` blocks (`L208–1083`).
- **Discrepancy Flagged:** `app.toml:5` description states `"Store text and code snippets under their SHA-256 hash"`, whereas `core/App.roc` (`L3`, `L34`, `L78`) hashes snippets with `hash.Blake3` (`BLAKE3`). Tracked in `EXPOSITION.md` / `PROPOSED_ISSUES.md` for coordinated `app.toml` + `pkgs/id-explorer/src/packaged.json` update.
