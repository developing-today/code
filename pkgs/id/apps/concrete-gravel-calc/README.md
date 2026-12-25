# Concrete & Gravel Volume

Work out how much concrete a slab, a strip footing or a set of post holes needs, how many bags that is, and how much gravel covers an area. A 5 m by 2 m slab 100 mm deep holds 1 m³ (1000 L) of concrete, which is 50 bags if each bag makes 20 L.

## Commands

Single-line commands are capped at 160 UTF-8 bytes; multiline input is rejected.

| Command                    | What it does                                                                                                                           |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `slab 4 3 100 20`          | A slab's length and width in metres, depth in millimetres, and an optional bag yield in litres.                                        |
| `footing 12 400 300 20`    | A strip footing's length in metres, width and depth in millimetres, and an optional bag yield in litres.                               |
| `post 300 600 6 10`        | Round post holes: diameter and depth in millimetres, number of holes, and an optional bag yield in litres.                             |
| `gravel 20 75 1600`        | Gravel over an area in square metres at a depth in millimetres, with an optional density in kg per cubic metre (default `1600` kg/m³). |
| `example`, `help`, `reset` | Run the worked example (`slab 4 3 100 20`), show command usage, or clear the current calculation.                                      |

The bag yield is optional on `slab`, `footing`, and `post`. Without it you get the volume alone, because a bag's yield depends on the product: read the litres of mixed concrete it makes from its label. Gravel weight uses `1600` kg/m³ unless you give another figure; that is a common estimating figure for loose gravel, and your supplier's figure is better. Invalid inputs keep the previous result intact and explain what to fix.

## Input bounds and precision

- Slab lengths/widths and footing lengths: `0.001` to `999.999` m (up to 3 decimal places).
- Footing widths and all depths: `1` to `3000` whole mm.
- Post-hole diameters: `1` to `1000` whole mm; post-hole counts: `1` to `500` whole holes.
- Bag yields: `0.1` to `1000` L (up to 1 decimal place).
- Gravel areas: `0.01` to `100000` m² (up to 2 decimal places); densities: `500` to `5000` whole kg/m³.

## Arithmetic, snapshots, and hosts

All arithmetic uses whole numbers: volumes are computed in cubic millimetres (post-hole cylinders use π to six decimals, `3.141593`, rounded half-up to cubic millimetres), displayed volumes round half-up once to the litre, bag counts round up directly from exact cubic millimetres so you never run short, and gravel tonnes round half-up to `0.01` t. None of the figures include spare for spillage, spreading, uneven ground or settling, so order a little extra.

`snapshot` saves the last valid command string; `restore` replays commands prefixed with `slab `, `footing `, `post `, or `gravel ` and falls back to a fresh session for anything else. Campaign snapshot words must be canonical numbers describing a reachable state (no zero-try jobs, no wins that did not order the final count, no unreachable normal-set scores); snapshots written by earlier versions still restore. The idle snapshot is empty, byte-identical to before. Declared in `app.toml` (`id = "concrete-gravel-calc"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`): web adapter route `/concrete-gravel-calc`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/concrete-gravel-calc-web.wasm"`, supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, `purity = "pure"`, and `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`; no network requests).

## Build and test

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc        # 48 inline expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Challenge campaign

Type `play` for an 8-pour arcade campaign: order the exact bag count for each slab, footing and post-hole job. The view shows a `GOAL:` line and a verbatim, state-aware `Buttons:` row whose every label works typed as-is (for example `Buttons: + | - | answer | hint | score | quit`, with `undo` appearing only when there is a pick or banking to take back; `Buttons: next | play | score | quit` after a win or loss). Input is canonicalised first — case and tabs do not matter — and extra words or unknown commands get an explanatory refusal that changes nothing and uses no try (`reset junk`, `enter junk` and `60 bags` included). Three tries per job, three lives, staged `hint`s (15 points each, at most 3 a job) charged off the job's award: hints and answers are final, so `undo` only takes back a `+`/`-` pick or banking after a win, never a probed miss or a hint, and hint charges stay on the job if a life is lost. `+`/`-` sets your pick and `answer` commits it (or `answer <n>`, or a bare number); a mistyped bare answer (`0`, `1000`, `60.5`) is refused without using a try. A `DANGER` line warns on the last try, the last life, or both. Clearing all 8 jobs grades the score S/A/B/C/D/F (a perfect set is 1980, grade S); `next` then banks the score into a harder set — 2 tries a job, 2 lives, 25-point hints, undoable banking — losing that set and typing `next` retries it from zero, while `play` always starts fresh. The calculator, `example` and `reset` are locked during a campaign (quit first) so none of them can answer or wipe a job; using the calculator after a campaign clears it and says so. Campaign state rides in the snapshot after the calculator command; legacy snapshots restore unchanged (the harder set is marked by the snapshot's capped streak of 8, so no format change).
