# Yarn Yardage & Substitution Scaler

Calculate whole skeins, purchased yardage, and total project weight for a yarn substitution. A yarn-weight mismatch is called out as a gauge risk; swatch before relying on the substitution.

```text
scale 1000 worsted dk 150 50
```

The command reads required metres, pattern yarn weight, substitute yarn weight, metres per skein, and grams per skein. The worked example needs 7 skeins, buys 1,050 m, and weighs 350 g; it flags DK in place of worsted as a gauge risk. Use `help`, `example`, or `reset` in the Roc host. Weight tokens are `lace`, `fingering`, `sport`, `dk`, `worsted`, `aran`, `bulky`, and `super-bulky`.

Amounts use exact thousandths; the calculator uses integer ceiling division and never rounds a floating-point estimate. Invalid or empty input is reported as an error without replacing the last accepted calculation. Commands are single-line and capped at 160 UTF-8 bytes (`core/App.roc`).

## Hosts and checks

Per `app.toml` (`id = "yarn-yardage-scaler"`, `name = "Yarn Yardage & Substitution Scaler"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/yarn-yardage-scaler"`, `wasm_bundle = "web/yarn-yardage-scaler-web.wasm"`), this pure, permission-free app (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` in `core/App.roc`, `default_surface = "semantic"`, `line_mode = true`) targets `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` from the shared `core/App.roc` package. Run the in-source calculation, validation, and save/restore oracles or build any target from this app directory:

```sh
roc test core/main.roc        # 34 in-source expect checks in core/App.roc
bash program/build.sh         # builds program/yarn-yardage-scaler.wasm (roc-world)
bash web/build.sh             # builds web/yarn-yardage-scaler-web.wasm (roc-web-wasm)
node test-web.mjs             # verifies web/yarn-yardage-scaler-web.wasm
bash stdio/build.sh           # builds stdio/yarn-yardage-scaler-stdio (roc-stdio)
```

## Challenge mode

`challenge` (or `challenge <seed>`) starts a seeded 9-round arcade quiz:
level 1 count skeins for round yardage, level 2 count skeins across a
yarn-weight substitution, level 3 give the total project weight in
grams. Answer like `answer 7`, `answer 7 skeins` or `answer 350 grams`.
Correct answers pay 50 + 50 per level plus a streak bonus; the goal is
600 points with 3 lives. `hint` costs 25 points once per round, `next`
skips a round (after the end it starts the next seed), `restart` retries
the seed, and `guess` is an alias for `answer`. The view declares a
`[Challenge] [Hint] [Next] [Help]` button row for the default-controls
deck, auto text box and Quake terminal. With no challenge running the
snapshot is exactly the legacy form; a challenge snapshot prefixes its
numeric state (`challenge-state …`) ahead of the same legacy text, and
legacy snapshots restore unchanged.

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
