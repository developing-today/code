# Copper Current

Ride the magnetic rail through alternating forks. Level 1 is the original
4-segment rail with one fork; each `next` level (up to level 9, the
campaign finale) adds two segments and another fork. Forks alternate
polarity — the seed picks the starting polarity and which way the
alternation runs (seed 0 is the original rail) — and the view never states
a fork's polarity, so track the alternation or buy a hint. Match the
polarity as the train crosses each fork: a missed fork latches the main
route for the level and costs 1 of your 2 hull. Hull never grows, so
escalation is real: the second miss in any level derails the train (lose;
R retries the level, easing one hint slot back), while hitting every fork
and arriving on the BONUS route is the win. Arriving after exactly one
miss is a main-route survival and still unlocks `next`. The view always
states the `GOAL`, warns `FORK NEXT!` and `DANGER:` (hull down to 1), and
grades a finished or derailed run S/A/B/C/D/F by route and debt. Score
pays 100 per fork hit, 50 per level on arrival, plus another 50 per level
for a perfect bonus-route arrival, minus debt (floored at 0).

Hints and undos are capped and costed: at most 3 hints per level at 50
debt each and 3 undos per level at 25 debt each; undo never refunds hints
or debt and cannot reopen a finished or derailed run. Debt survives
reset, retry, undo and `next`; abandoning a live run costs 25 debt and
replaying a finished level costs 50, so resetting cannot farm score.
Reset/retry/next preserve the seed and level setup.

Press P to switch polarity, then Space, Enter or X to advance one rail
segment. H buys a hint (the exact next move), U undoes, R resets/retries
the level, N starts the next level after arrival, ? toggles help. Input
is canonicalised (case, surrounding space, `[brackets]` and `tap:`
prefixes all parse the same); extra words or junk are rejected with a
notice and cost nothing, as are live-looking but currently dead controls
(`next` before arrival, switch/step after the run ends). The view
declares a state-aware `Buttons:` row — only live controls are offered,
e.g. `Buttons: [switch] [step] [hint] [reset] [help]` at the depot,
`[undo]` once there is something to undo, `Buttons: [next] [reset]
[help]` after arrival — and every button label works typed verbatim, so
the text box and Quake-style terminal accept the same words. In the
browser, tap the labeled buttons, which follow the same state-aware set.
The controls and polarity are written out as text, so no color cue is
needed.

The game advances only on an explicit step input. Its `CC2:` save records
level, position, polarity and forks hit (hull is re-derived from forks
hit on restore, and a save with two misses restores as derailed), with an
additive `:seed:hints:undos:debt:attempts:streak` suffix whenever that
new state is non-default — a default-state save is byte-identical to the
old format, and legacy `CC1:` saves still restore as level 1. Forged
saves outside reachable states (finished with two misses, bad prefix,
over-cap counters) are rejected to a fresh level 1. The same pure Roc
package drives the ID-world, browser WASM and line-oriented hosts. A
fixed event tape is checked at 30 and 144 render frames per second;
rendering never advances the rail.

## Platforms & Capabilities

Declared in [`app.toml`](app.toml) (`id = "copper-current"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and [`game/Game.roc`](game/Game.roc):

- **Route:** `/copper-current` (`[interfaces.web]`, `mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "screen"`, `line_mode = true`
- **Web WASM bundle:** `web/copper-current-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`; `wants = |_model| "{}"` in `game/Game.roc:510-511`)
- **Accessibility:** `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "none"`, `colour_dependence = "none"`, `text_alternatives = "full"`
- **Build & test:** `roc test game/main.roc` (65 inline `expect` checks in `game/Game.roc`, including full win and derail-lose playthroughs and a button-label-only win), `program/build.sh`, `web/build.sh`, `stdio/build.sh`; manifest census check: `python3 -I pkgs/id/scripts/roc_app_census.py --check --app copper-current`

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:76-86`) targeting the
  Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  via its local `{ init, update, view }` adapter targeting the native `x64musl` and `arm64musl`
  3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:510-511` returns `"{}"` (no live
  subscriptions or requests), matching `purity = "pure"` and `permissions = []`
  in `app.toml:22-23` under the host capability contract in
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  and [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)
  (65 inline `expect` checks in `game/Game.roc`).

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/copper-current/app.toml`, `game/Game.roc` (783 lines, 65 inline `expect` tests), `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` (audited at `origin/main` `1ed74ef81f81`):

| Manifest Key                  | Declared Value (`app.toml`)                                                                                                        | Verified Source / Contract                                                                        | Status |
| ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                    | `"copper-current"`                                                                                                                 | `game/Game.roc:616,634` (`app_id` `"copper-current"` in `records`)                                | Match  |
| `[app].name`                  | `"Copper Current"`                                                                                                                 | `README.md` title and `stdio/main.roc:14` banner                                                  | Match  |
| `[app].version`               | `"0.1.0"`                                                                                                                          | Initial release manifest version                                                                  | Match  |
| `[app].primary_genre`         | `"puzzle"`                                                                                                                         | Deterministic polarity-switching magnetic-rail puzzle                                             | Match  |
| `[app].genres`                | `["puzzle", "logic"]`                                                                                                              | Alternating-fork logic progression across 9 levels                                                | Match  |
| `[program].kind`              | `"roc-world"`                                                                                                                      | `program/main.roc:9` binds `Game.program` (`game/Game.roc:76-86`)                                 | Match  |
| `[program].source`            | `"program/"`                                                                                                                       | `program/main.roc` and `program/build.sh` present                                                 | Match  |
| `[interfaces.web].mode`       | `"adapter"`                                                                                                                        | `web/main.roc:9` binds `Game.program` to `roc-web-wasm`                                           | Match  |
| `[interfaces.web].route`      | `"/copper-current"`                                                                                                                | Canonical adapter route matching `app.id`                                                         | Match  |
| `[platforms].supported`       | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`)              | `program/main.roc:9`, `web/main.roc:9`, `stdio/main.roc:9` (local `init`/`update`/`view` adapter) | Match  |
| `[platforms].default_surface` | `"screen"`                                                                                                                         | Screen layout with state-aware `Buttons:` row                                                     | Match  |
| `[platforms].line_mode`       | `true`                                                                                                                             | Manual line-command stepping (`switch`/`step`/`hint`/`undo`/`reset`/`next`)                       | Match  |
| `[platforms].wasm_bundle`     | `"web/copper-current-web.wasm"`                                                                                                    | `web/build.sh:40` outputs `--output=copper-current-web.wasm`                                      | Match  |
| `[platforms].purity`          | `"pure"`                                                                                                                           | `wants` returns `"{}"` unconditionally (`game/Game.roc:510-511`)                                  | Match  |
| `[platforms].permissions`     | `[]`                                                                                                                               | Zero runtime capabilities; `time.tick` is an explicit no-op (`game/Game.roc:205,672`)             | Match  |
| `[accessibility]`             | `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "none"`, `colour_dependence = "none"`, `text_alternatives = "full"` | Manual step-only progression with full text polarity labels and button controls                   | Match  |
