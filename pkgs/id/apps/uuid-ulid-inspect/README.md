# UUID & ULID Inspector

Decode a UUID or a ULID offline. For a UUID the panel shows the version and variant read from the bits, and for versions 1, 6 and 7 the embedded time in UTC, the clock sequence and the node. For a ULID it shows the millisecond time, the 80 random bits and the same 128 bits written as a UUID. Every UUID is also shown as a ULID, so the two forms convert both ways.

Enter `example` on the line-based host to inspect a sample ULID and see its millisecond time in UTC, or `inspect <id>` for any UUID or ULID. `compare` takes two identifiers and says which sorts first and how far apart their times are; `sort` orders 2 to 8 identifiers as 128-bit numbers. `save` keeps the inspected identifier (up to 8) and `forget` clears them. The `example`, `help` and `reset` commands work across hosts, in any case and typed verbatim from the button row (brackets included).

`challenge` (alias `play`, no arguments — the host seed picks the starting offset and a stride through the pool, so seed/level/bank cannot be typed in to choose questions or a bank) starts an arcade game over 24 identifier questions (kind/version, earlier ULID, embedded year, spot the invalid, nil/max UUID, variant family): on level 1 reach the GOAL of 300 points in 5 rounds to win, with 3 lives — exhausting a round's attempts costs one, losing the last life (or finishing below the goal, or falling so far behind that even perfect remaining rounds cannot reach it) is GAME OVER, and DANGER warns on the last attempt, at 1 life and in the final round. Grades run S to C for a win and D/F for a game over, relative to the level goal. `answer <text>` (alias `guess`, one short answer) is case-insensitive and accepts variants like `v4`, `version 4` and `uuid-v4`; a correct answer scores 100/60/30 by attempt plus a streak bonus and a round bonus that grows each round, so later rounds pay more. `hint` always costs the full price (25 on level 1, more on higher levels): what the score cannot pay is owed and comes off the next correct gain, and it resets the streak, once per round. `undo` takes back the last move at most twice a level and never after game over, `next` advances after a resolved round, `restart` (alias `again`) works only after game over and preserves the level/bank setup on fresh questions, `reset` is refused mid-game, and `lab`/`quit` (or `challenge off`) exits and loses the level; the next challenge starts at a new offset, so quitting or restarting never replays the same order. Winning and entering `next` banks the excess over the goal (capped at 100) as the starting score of the next, harder level — more rounds, a higher goal, dearer hints, from level 3 only 2 attempts per round, and levels keep escalating past 5; after a game over `next` retries the same level with its bank preserved. The inspector, the example, saved identifiers and identifier-bearing help stay hidden while a challenge runs, so they cannot be used as an oracle mid-round. The button row is state-aware — `Buttons: [Example] [Challenge] [Help] [Reset]` in the lab, `Buttons: [Hint] [Lab] [Help]` at a fresh round (adding `[Undo]` only while an undo is available), `Buttons: [Next] [Undo] [Lab] [Help]` after a round, `Buttons: [Next] [Restart] [Lab] [Help]` when over — so no row offers a dead control, and every label typed verbatim works. Dead, malformed or wrong-arity commands fail with a `NOTICE:` refusal naming the problem and leave the state intact. Snapshots are versioned (`v2;…;check <n>`) with the challenge setup carried as snapshot-only fields; legacy snapshots without the wrapper still restore.

A UUID may be 36 characters with dashes, 32 hex digits, wrapped in braces or prefixed with `urn:uuid:`, in either case. A ULID is 26 Crockford base-32 characters, and the first must be 0 to 7 so the value fits in 128 bits. Version 1 and 6 times keep their full 100-nanosecond precision. The nil and max UUIDs are named. The app makes no identifiers and no network requests. Commands are single-line and capped at 400 UTF-8 bytes (`core/App.roc`).

## Platforms, build, and test

Per `app.toml` (`id = "uuid-ulid-inspect"`, `name = "UUID & ULID Inspector"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/uuid-ulid-inspect` with `mode = "adapter"`), this pure, permission-free app (`purity = "pure"`, `permissions = []`, `core/App.roc:81` `wants = |_model| "{}"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/uuid-ulid-inspect-web.wasm"`) targets `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` from the shared `core/App.roc` package (run from `pkgs/id/apps/uuid-ulid-inspect/` inside `nix develop ./pkgs/id`):

```sh
roc test core/main.roc        # 73 in-source expect checks in core/App.roc
bash program/build.sh         # builds program/uuid-ulid-inspect.wasm (roc-world)
bash web/build.sh             # builds web/uuid-ulid-inspect-web.wasm (roc-web-wasm)
bash stdio/build.sh           # builds stdio/uuid-ulid-inspect-stdio (roc-stdio)
node test-web.mjs             # BigInt/Date differential oracle against web/uuid-ulid-inspect-web.wasm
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
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:80-81`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`, 73 inline `expect` checks).

## Manifest Drift Audit

Audited at base `bbea001f59a626d1c80e8aeb1e63fdb17d5720d5` (run `20270101-185857z`, model `Gemini`, `2027-01-01T18:58:57Z` / `2027-01-01T12:58:57-06:00`, seed `Gemini|2027-01-01T18:58:57Z|2027-01-01T12:58:57-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "uuid-ulid-inspect"`, `name = "UUID & ULID Inspector"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/uuid-ulid-inspect"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/uuid-ulid-inspect-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 81-81); **73** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
