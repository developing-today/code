# Concrete & Gravel Volume

Work out how much concrete a slab, a strip footing or a set of post holes needs, how many bags that is, and how much gravel covers an area. A 5 m by 2 m slab 100 mm deep holds 1 m³ (1000 L) of concrete, which is 50 bags if each bag makes 20 L.

## Commands

Single-line commands are capped at 160 UTF-8 bytes; multiline input is rejected.

| Command                    | What it does                                                                                                                           |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `slab 5 2 100 20`          | A slab's length and width in metres, depth in millimetres, and an optional bag yield in litres.                                        |
| `footing 12 400 300 20`    | A strip footing's length in metres, width and depth in millimetres, and an optional bag yield in litres.                               |
| `post 300 600 6 10`        | Round post holes: diameter and depth in millimetres, number of holes, and an optional bag yield in litres.                             |
| `gravel 20 75 1600`        | Gravel over an area in square metres at a depth in millimetres, with an optional density in kg per cubic metre (default `1600` kg/m³). |
| `example`, `help`, `reset` | Run the worked example (`slab 5 2 100 20`), show command usage, or clear the current calculation.                                      |

The bag yield is optional on `slab`, `footing`, and `post`. Without it you get the volume alone, because a bag's yield depends on the product: read the litres of mixed concrete it makes from its label. Gravel weight uses `1600` kg/m³ unless you give another figure; that is a common estimating figure for loose gravel, and your supplier's figure is better. Invalid inputs keep the previous result intact and explain what to fix.

## Input bounds and precision

- Slab lengths/widths and footing lengths: `0.001` to `999.999` m (up to 3 decimal places).
- Footing widths and all depths: `1` to `3000` whole mm.
- Post-hole diameters: `1` to `1000` whole mm; post-hole counts: `1` to `500` whole holes.
- Bag yields: `0.1` to `1000` L (up to 1 decimal place).
- Gravel areas: `0.01` to `100000` m² (up to 2 decimal places); densities: `500` to `5000` whole kg/m³.

## Arithmetic, snapshots, and hosts

All arithmetic uses whole numbers: volumes are computed in cubic millimetres (post-hole cylinders use π to six decimals, `3.141593`, rounded half-up to cubic millimetres), displayed volumes round half-up once to the litre, bag counts round up directly from exact cubic millimetres so you never run short, and gravel tonnes round half-up to `0.01` t. None of the figures include spare for spillage, spreading, uneven ground or settling, so order a little extra.

`snapshot` saves the last valid command string; `restore` replays commands prefixed with `slab `, `footing `, `post `, or `gravel ` and falls back to a fresh session for anything else. Campaign snapshot words must be canonical numbers describing a reachable state (no zero-try jobs, no wins that did not order a final job's count, and no score above the perfect-award ceiling for that job and set — 1980 for a normal win, 4120 for a harder-set win); snapshots written by earlier versions still restore, including a win whose streak is below 8 after a late life loss. The harder-set championship marker rides in the snapshot's existing undo slot, so the format is unchanged; a legacy harder-set win without the marker can bank once more, after which the marker stops further farming, and farmed scores above the ceilings fall back to idle. The idle snapshot is empty, byte-identical to before. Declared in `app.toml` (`id = "concrete-gravel-calc"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`): web adapter route `/concrete-gravel-calc`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/concrete-gravel-calc-web.wasm"`, supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, `purity = "pure"`, and `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`; no network requests).

## Build and test

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc        # 52 inline expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Challenge campaign

Type `play` for an 8-pour arcade campaign: order the exact bag count for each slab, footing and post-hole job. The view shows `GOAL:`, `SCORE:` and `GRADE:` lines (a `DANGER:` line on the last try and/or last life) and a verbatim, state-aware `Buttons:` row whose every label works typed as-is (for example `Buttons: + | - | answer | hint | score | help | quit`, with `undo` appearing only when there is a pick or banking to take back, `Buttons: next | play | score | help | quit` after a win or loss, and `Buttons: play | example | help | reset` in the idle help). Input is canonicalised first — case and tabs do not matter — and extra words or unknown commands get an `ERROR:` refusal that changes nothing and uses no try (`reset junk`, `enter junk` and `60 bags` included). Three tries per job, three lives, staged `hint`s (15 points each, at most 3 a job) charged off the job's award: hints and answers are final, so `undo` only takes back a `+`/`-` pick or banking after a win, never a probed miss or a hint, and hint charges stay on the job if a life is lost. `+`/`-` sets your pick and `answer` commits it (or `answer <n>`, or a bare number); a mistyped bare answer (`0`, `1000`, `60.5`) is refused without using a try. Clearing all 8 jobs grades the score S/A/B/C/D/F (a perfect set is 1980, grade S; a loss grades F however many points were banked on the way); `next` then banks the score once into a harder set — different jobs, 2 tries a job, 2 lives, 25-point hints, undoable banking — and winning that set is the championship, so `next` there is refused instead of farming the bank (`play` starts fresh). Losing the harder set, `next` retries it from zero while `play` eases back to the normal set. The calculator, `example` and `reset` are locked during and after a campaign (quit first) so none of them can answer a job or wipe a score; the worked example is deliberately not a campaign job. Campaign state rides in the snapshot after the calculator command; legacy snapshots restore unchanged (the harder set is marked by the snapshot's capped streak of 8, so no format change).

## Host ABI & Platform Contracts

This app targets the `id` host ABI contracts and exposes three thin platform wrappers over `core/App.roc`:

- **Platform ABI Specs**:
  - [`roc-world` ABI](../../examples/roc-world/ABI.md) — Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) guest entry point in `program/main.roc` exporting `App.program` (`[program] kind = "roc-world"`, `source = "program/"`).
  - [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) — browser WebAssembly entry point in `web/main.roc` exporting `App.program`, built to `web/concrete-gravel-calc-web.wasm` and served via web adapter route `/concrete-gravel-calc`.
  - [**`roc-stdio`**](../../examples/roc-stdio/README.md) — native `x64musl` and `arm64musl` 3-callback CLI inspection/REPL entry point in `stdio/main.roc` exporting `App.stdio_program`.
- **Manifest & Surface Contract (`app.toml`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  - `default_surface = "semantic"`, `line_mode = true`
  - `purity = "pure"`, `permissions = []`
- **Host Effect Subscriptions (`wants`, `core/App.roc:33-34`)**: `core/App.roc` defines `wants = |_model| "{}"`, declaring no host subscriptions or outbound requests per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), matching `purity = "pure"` / `permissions = []` with zero runtime ABI drift.
- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) (`purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:34` and 52 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/concrete-gravel-calc/app.toml`, `core/App.roc` (1200 lines, 52 inline `expect` tests), `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` (audited at `origin/main` `dcc9fa030bf2`):

| Manifest Key                  | Declared Value (`app.toml`)                                                                                           | Verified Source / Contract                                                                                  | Status |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                    | `"concrete-gravel-calc"`                                                                                              | `core/App.roc:145` (`app_id = "concrete-gravel-calc"`)                                                      | Match  |
| `[app].name`                  | `"Concrete & Gravel Volume"`                                                                                          | `README.md` title                                                                                           | Match  |
| `[app].version`               | `"0.1.0"`                                                                                                             | Initial release manifest version                                                                            | Match  |
| `[app].primary_genre`         | `"calculator"`                                                                                                        | Concrete and gravel volume/bag estimator                                                                    | Match  |
| `[app].genres`                | `["calculator", "everyday-tool"]`                                                                                     | Everyday estimation tool with 8-pour arcade campaign                                                        | Match  |
| `[program].kind`              | `"roc-world"`                                                                                                         | `program/main.roc:10` binds `App.program` (`core/App.roc:9-19`)                                             | Match  |
| `[program].source`            | `"program/"`                                                                                                          | `program/main.roc` and `program/build.sh` present                                                           | Match  |
| `[interfaces.web].mode`       | `"adapter"`                                                                                                           | `web/main.roc:10` binds `App.program` to `roc-web-wasm`                                                     | Match  |
| `[interfaces.web].route`      | `"/concrete-gravel-calc"`                                                                                             | Canonical adapter route matching `app.id`                                                                   | Match  |
| `[platforms].supported`       | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10` (`App.stdio_program` at `core/App.roc:21-26`) | Match  |
| `[platforms].default_surface` | `"semantic"`                                                                                                          | Semantic layout surface with state-aware `Buttons:` row                                                     | Match  |
| `[platforms].line_mode`       | `true`                                                                                                                | Single-line commands (`slab`/`footing`/`post`/`gravel`/`play`)                                              | Match  |
| `[platforms].wasm_bundle`     | `"web/concrete-gravel-calc-web.wasm"`                                                                                 | `web/build.sh:16` outputs `--output=concrete-gravel-calc-web.wasm`                                          | Match  |
| `[platforms].purity`          | `"pure"`                                                                                                              | `wants` returns `"{}"` unconditionally (`core/App.roc:33-34`)                                               | Match  |
| `[platforms].permissions`     | `[]`                                                                                                                  | Zero host capabilities or subscriptions requested in `wants`                                                | Match  |
