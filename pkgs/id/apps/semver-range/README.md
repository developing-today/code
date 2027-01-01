# SemVer Range Calculator + Challenge

Check an ordered list of exact versions against a single range, or play the
seeded challenge. Everything is evaluated locally and the app requests no
additional permissions.

## Challenge

`play` starts a round: a range and four candidates are shown, and you
`answer VERSION` with the highest candidate matching the range — or
`answer none` when none match. The view always shows `GOAL:`, `DANGER:`,
score/debt/grade, and a state-aware `Buttons:` row whose labels are exactly
the commands that work right now (during a round, one `answer …` button per
candidate, plus `answer none`, `hint`, and `give-up`).

- Wrong answers burn one attempt (3 per round early, 2 from round 4) and
  cost 25 points. Running out of attempts loses the round and reveals the
  answer; `retry` then deals a fresh challenge at the same round, so the
  revealed answer cannot be farmed.
- `hint` is capped at 2 per round and costs 30 points each (debt if your
  score cannot cover it; winnings repay debt first). Hint debt and the hint
  count survive `reset` and `retry` — they are never refunded.
- Winning pays 100 points plus 25 per round beyond the first (capped at
  250); `next` escalates to the next round. Grade (S–F) tracks wins,
  losses, and outstanding debt.
- While a round is playing, the calculator oracle is locked: `check`,
  `sort`, `explain`, `diff`, `intersect`, `example`, `load`, `presets`,
  `history`, and `save` are rejected with an `ERROR:` and consume nothing.
- The seed varies which challenge opens the game and the order that
  follows; seed 0 deals the standard opening round.
- `reset` clears only the current result. Saved queries, presets, pin,
  seed, round, challenge, attempts, hints, score, and debt are kept.
- Verbs are case-insensitive (`PLAY`, `guess …` work); unknown commands and
  extra words are rejected loudly with `ERROR:`/`NOTICE:` and consume no
  attempt, hint, or points. An answer that is not a candidate is rejected
  the same way.

## Calculator

```text
check RANGE -- VERSION...
```

For example, a caret range, a tilde range, or a hyphen range (with a space
before and after the hyphen) can stand in for `RANGE`, followed by `--` and
the candidate versions. The result shows the highest match and a verdict for
each input. Single exact, caret, tilde, partial, trailing wildcard, and
hyphen ranges are supported in `check`; compound ranges and disjunctions are
not. List 1–64 candidates in a command of up to 2048 UTF-8 bytes. `sort`,
`explain`, `diff`, and `intersect` cover ordering, range structure, version
comparison, and range overlap. `example` runs one sample `check`.

Use `save` to store up to five queries, `load 1` through `load 5` to run
one again, `save <name>` / `load <name>` / `unsave <name>` / `presets` for
named presets, and `clear-saved` to clear saved queries without losing the
current result. A rejected command preserves previous results and saved
queries. Snapshots persist the query, saved entries, workspace, and game
state; legacy plain-row and pre-game JSON snapshots still restore, and
forged game fields (score, attempts, hints, answer) are clamped or
recomputed on restore rather than trusted.

```sh
cd pkgs/id
out=$(mktemp -d)
python3 scripts/roc-kit.py build apps/semver-range --target all --output "$out"
```

Declared in `app.toml` (`id = "semver-range"`, `name = "SemVer Range Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/semver-range"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/semver-range-web.wasm"`, `purity = "pure"`, `permissions = []`), input is a line of text across all 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `core/App.roc:887-888` returns `wants = |_model| "{}"` (per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) and includes 30 inline `expect` tests.

## Build & Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/semver-range/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/semver-range/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/semver-range/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/semver-range/stdio/build.sh
node pkgs/id/apps/semver-range/test-web.mjs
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
- **Capability protocol (`core/App.roc:887-888`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), platform entrypoints, and build scripts (audited `2026-12-31T23:02:25Z`; zero drift):

| `app.toml` key                     | Declared value                                                                                            | Verified source / script evidence                                                                                                                                | Status |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                         | `"semver-range"`                                                                                          | `app_id = "semver-range"` in [`core/App.roc`](core/App.roc) (`L59`)                                                                                              | Match  |
| `[app].name`, `version`            | `"SemVer Range Calculator"`, `"0.1.0"`                                                                    | Title and manifest metadata match [`app.toml`](app.toml)                                                                                                         | Match  |
| `[app].primary_genre`, `genres`    | `"calculator"`, `["calculator", "everyday-tool"]`                                                         | SemVer range calculator + challenge in [`core/App.roc`](core/App.roc) (`30` inline `expect` checks)                                                              | Match  |
| `[program]`                        | `kind = "roc-world"`, `source = "program/"`                                                               | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:23`)                                                                           | Match  |
| `[interfaces.web]`                 | `mode = "adapter"`, `route = "/semver-range"`                                                             | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program`                                                                                                       | Match  |
| `[platforms].supported`            | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), and [`stdio/main.roc`](stdio/main.roc) (`L10`, `App.stdio_program` at `core/App.roc:26`) | Match  |
| `[platforms]` surface & bundle     | `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/semver-range-web.wasm"`           | [`web/build.sh`](web/build.sh) (`L16`, `--output=semver-range-web.wasm`)                                                                                         | Match  |
| `[platforms]` purity & permissions | `purity = "pure"`, `permissions = []`                                                                     | `wants` returns `"{}"` at [`core/App.roc`](core/App.roc) (`L887-888`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))                         | Match  |
