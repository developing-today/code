# Yarn Yardage & Substitution Scaler

Calculate whole skeins, purchased yardage, and total project weight for a yarn substitution. A yarn-weight mismatch is called out as a gauge risk; swatch before relying on the substitution.

```text
scale 1000 worsted dk 150 50
```

The command reads required metres, pattern yarn weight, substitute yarn weight, metres per skein, and grams per skein, and reports whole skeins to buy, purchased yardage, and total project weight, flagging a yarn-weight mismatch as a gauge risk. Use `help`, `example`, or `reset` in the Roc host. Weight tokens are `lace`, `fingering`, `sport`, `dk`, `worsted`, `aran`, `bulky`, and `super-bulky`.

Amounts use exact thousandths; the calculator uses integer ceiling division and never rounds a floating-point estimate. Invalid or empty input is reported as an error without replacing the last accepted calculation. Commands are single-line and capped at 160 UTF-8 bytes (`core/App.roc`).

## Hosts and checks

Per `app.toml` (`id = "yarn-yardage-scaler"`, `name = "Yarn Yardage & Substitution Scaler"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/yarn-yardage-scaler"`, `wasm_bundle = "web/yarn-yardage-scaler-web.wasm"`), this pure, permission-free app (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` in `core/App.roc:78` with 54 inline `expect` checks, `default_surface = "semantic"`, `line_mode = true`) targets `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` from the shared `core/App.roc` package. Run the in-source calculation, validation, and save/restore oracles or build any target from this app directory:

```sh
roc test core/main.roc        # 54 in-source expect checks in core/App.roc
bash program/build.sh         # builds program/yarn-yardage-scaler.wasm (roc-world)
bash web/build.sh             # builds web/yarn-yardage-scaler-web.wasm (roc-web-wasm)
node test-web.mjs             # verifies web/yarn-yardage-scaler-web.wasm
bash stdio/build.sh           # builds stdio/yarn-yardage-scaler-stdio (roc-stdio)
```

## Challenge mode

`challenge` (or `challenge <seed>` for an unplayed seed) starts a seeded
9-round arcade quiz in three escalating levels: count skeins, count
skeins at larger yardage across a yarn-weight substitution, then give
the total project weight in grams. The host seed varies the first run;
seed 0 keeps the legacy start. GOAL is 600+ points **and** 6+ correct
answers with 3 lives, so skipping ahead to the high-value rounds cannot
win on a handful of answers; final grades run F, D, C, B, A, S and every
grade is reachable in play. Correct answers pay 50 + 50 per level plus a
streak bonus, and wrong answers cost a life (the view shows GOAL and
DANGER lines as lives and rounds run down).

The view declares state-aware verbatim `Buttons:` rows for the
default-controls deck, auto text box and Quake terminal: four plausible
`[answer <value>]` choices (step-sized misses around the target, rotated
by seed and round, none labelled correct) plus only the actions that
currently do something, such as `[hint]`, `[next]`, `[restart]`,
`[example]`, `[reset]` and `[help]` — every label is an exact command
the parser accepts, so a run can be won or lost by buttons alone.
Typed answers also work (`answer 7`, `answer 7 skeins`,
`answer 350 grams`; `guess` is an alias).

The calculator is cleared, locked and masked during a run, so `scale`
and `example` cannot be used as an oracle mid-round. `hint` costs 25
points once per round and is refused below 25 points, so it is never
free. `next` skips a round for no points without revealing its answer.
A played seed is burned the moment its run starts: `restart` is refused
mid-run and, like `next` after the end and bare `challenge`, starts a
fresh unplayed seed afterwards; naming a burned seed is an error, and
`reset` abandons a run while preserving the burn. Revealed answers and
paid hints therefore cannot be farmed or refunded. Junk input is an
`ERROR:` with zero state change.

With no challenge and no burned seed the snapshot is exactly the legacy
form and legacy snapshots restore unchanged. Otherwise a `seed-state`
watermark (no run in progress) or `challenge-state` numeric state
(including the burned-seed watermark and correct count) prefixes the
same legacy text; legacy challenge snapshots restore with their seed
burned and correct count derived. Snapshot forms are restore-only —
typing one is junk — and restore bounds forgery to states reachable in
play (score, correct, streak, lives, win/lose consistency).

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
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (926 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`), and [`test-web.mjs`](test-web.mjs) at base commit `1642f2d48bf5` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "yarn-yardage-scaler"`, `name = "Yarn Yardage & Substitution Scaler"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/yarn-yardage-scaler"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/yarn-yardage-scaler-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_model| "{}"` (`core/App.roc:77-78`), with `App.program` (`18`), `App.stdio_program` (`25`), `app_id` / `title` (`47-48`), `layout` (`86-87`), `records` (`92-93`), `snapshot` (`711`), `restore` (`726`), and `54` inline `expect` checks (`740-926`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app yarn-yardage-scaler` alongside `roc test pkgs/id/apps/yarn-yardage-scaler/core/main.roc` and `node pkgs/id/apps/yarn-yardage-scaler/test-web.mjs`.
