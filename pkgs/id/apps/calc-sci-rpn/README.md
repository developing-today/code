# Scientific RPN calculator (`calc-sci-rpn`)

A scientific calculator with an RPN stack and an algebraic mode, the fifth app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

Every number is a Roc `Dec`. Square root, `exp`, `ln`, `log`, the trig functions and their inverses are computed in pure Roc (Newton steps and Taylor or atanh series on `Dec`), so results are the same on every target. Results are shown rounded to 10 decimal places while the stack keeps full precision, so `0.1 0.2 +` is exactly `0.3`.

## Commands

The same line protocol works on every surface.

RPN mode (the default) takes space-separated words, applied left to right; a line either applies whole or not at all:

- numbers push; `push 3` also works
- `+ - * / ^ hypot swap` take two numbers
- `neg inv sqrt sq abs sin cos tan asin acos atan ln log exp` take one
- `dup drop clear`, and `sum mean sd` (sample standard deviation) over the whole stack
- `pi e` push constants
- `sto <name>` stores the top of the stack; `rcl <name>` or a bare `<name>` pushes it

Algebraic mode (`alg`) evaluates expressions such as `2 + 3 * 4`, `-2^2`, `hypot(x, 4)`, `sin(30)` or `pow(2, 10)`, assigns with `r = 5`, and reads the top of the stack as `ans`. Results are pushed onto the same stack.

- `rpn` / `alg`: switch mode
- `deg` / `rad`: angle units (radians by default)
- `eval <expr>`: evaluate algebraically in either mode
- `undo`, `redo`: walk the journal of changes
- `journal`: count the journal's entries
- `reset`: clear the stack and variables (mode, angle and challenge kept; `undo` restores)
- `challenge` / `check` / `hint` / `next` / `restart`: the scored campaign below (aliases `begin`, `submit`, `clue`, `continue`, `again`; commands are case-insensitive)

## Journal

Every change, including mode and angle switches, is a journal entry holding the line that made it. `undo` and `redo` move along the journal, and a new line clears what was undone. The journal keeps the last 64 entries; older ones fold into the starting state. A snapshot stores that starting state and the journal's lines, and restore replays them, so the restored state is exactly the one the journal describes.

The design's host-backed `journal.append` / `journal.read` capability is not yet wired for Roc apps, so this slice keeps the journal in the app's own state and declares no permissions.

## Build and test

```sh
roc test core/main.roc
python3 -I ../../scripts/roc_app_census.py --check --app calc-sci-rpn
bash program/build.sh   # roc-world module for id serve
bash web/build.sh       # standalone roc-web-wasm module
bash stdio/build.sh     # native roc-stdio binary
printf '3 4 hypot\ndeg\n30 sin\nundo\nalg\n2 + 3 * 4\n' | ./stdio/calc-sci-rpn-stdio
```

Build outputs are gitignored.

### Declared Manifest ([`app.toml`](app.toml))

- **App & Program:** `id = "calc-sci-rpn"`, `name = "Scientific RPN calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `mode = "adapter"`, `route = "/calc-sci-rpn"`, `wasm_bundle = "web/calc-sci-rpn-web.wasm"`
- **Purity, Permissions & Tests:** `purity = "pure"`, `permissions = []` ([`app.toml`](app.toml) `app.toml:22-23`, matching [`core/App.roc`](core/App.roc) `core/App.roc:1418-1419` `wants = |_model| "{}"` and 134 inline `expect` checks in `core/App.roc`)

## Challenge mode

`challenge` starts a 5-round scored campaign. The seed rotates the round order and picks a target variant (seeds 0–4 keep the original targets), and each new campaign or restart rotates both again, so a memorised order or answer set does not replay. Rounds 1–2 have 3 lives, rounds 3–5 only 2. The calculator stack, variables, mode and angle are kept when a round starts, but the finishing line must be committed _after_ the round starts — a preloaded stack cannot be submitted, and the finishing operation must be the last RPN word or a trailing call (matched case-insensitively as a whole token, with identity operands such as a zero leg or a `^1` exponent rejected, so a variable like `hypotx` or `3 4 hypot 0 +` does not count). Then `check` submits it: a wrong check costs a life and explains why (stale line, wrong stack, wrong angle, or wrong finishing operation), with a `DANGER` warning on the last life; losing all lives loses the campaign (grade F). Winning a round banks 100 + 25 per remaining life; winning round 5 wins the campaign with a grade (S ≥ 725, A ≥ 600, B ≥ 450, else C; a perfect campaign scores 800).

`hint` is once per round, at most 5 per campaign, and adds 25 **debt** that is deducted from the next payout — debt survives `restart`, campaign loss and starting a new campaign, so a hint is never free and never charged twice. `next` escalates after a win or starts a new (rotated) campaign after a campaign win/loss. `restart` abandons an open campaign: banked score is forfeited (any unpaid part of the 50-point forfeit becomes debt), faults and hints carry over, and the rounds rotate — there is no win/restart farming loop. Re-entering `challenge` mid-round, `reset`, and undo/redo never reset or refund score, lives, hints or debt. Aliases `begin`/`play`, `submit`, `clue`, `continue` and `again` mean the same as the button words, case-insensitively, in the text box and the Quake terminal; empty lines, junk words and extra arguments (`check now`) answer with an error and change nothing.

Buttons are exact typed commands, state-aware per phase — the deck sends each label verbatim:

- no campaign: `Buttons: [challenge] [help]`
- round open: `Buttons: [check] [hint] [deg] [restart] [help]` (the angle button flips to `[rad]` in degree mode, and `[hint]` disappears once bought or capped)
- round/campaign decided: `Buttons: [next] [restart] [help]`

The view and stdio surface declare that `Buttons:` row verbatim for the default-controls deck, with the text box and Quake terminal accepting the same commands. Challenge state is in records (round, score, lives, state, hints, faults, grade, debt, variant) and snapshots; legacy 4-field challenge snapshots and calculator-only snapshots still restore, a debt-free legacy-variant game encodes byte-identically to the previous 9-field form, and malformed or implausible forged challenge state (unreachable round/lives/state/score/debt/variant) is discarded to calculator-only. Snapshots also carry the seed additively.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, 8-field record at `core/App.roc:92-102`) targeting the
  Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` / `arm64musl` 3-callback stdio
  platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `core/App.roc:1418-1419` returns `"{}"` (no live
  subscriptions or requests), matching `purity = "pure"` and `permissions = []`
  in [`app.toml`](app.toml) (`app.toml:22-23`) under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)
  (134 inline `expect` checks in `core/App.roc`).

## Scheduled CI coverage

- [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — nightly Roc app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), platform entrypoints, and build scripts (audited `2027-01-01T00:09:27Z`; zero drift):

| `app.toml` key                     | Declared value                                                                                            | Verified source / script evidence                                                                                                                                     | Status |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                         | `"calc-sci-rpn"`                                                                                          | `app_id = "calc-sci-rpn"` in [`core/App.roc`](core/App.roc) (`L1399`)                                                                                                 | Match  |
| `[app].name`, `version`            | `"Scientific RPN calculator"`, `"0.1.0"`                                                                  | Title and manifest metadata match [`app.toml`](app.toml)                                                                                                              | Match  |
| `[app].primary_genre`, `genres`    | `"calculator"`, `["calculator", "everyday-tool"]`                                                         | Scientific RPN + algebraic calculator in [`core/App.roc`](core/App.roc) (`134` inline `expect` checks)                                                                | Match  |
| `[program]`                        | `kind = "roc-world"`, `source = "program/"`                                                               | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:92,102`)                                                                            | Match  |
| `[interfaces.web]`                 | `mode = "adapter"`, `route = "/calc-sci-rpn"`                                                             | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program`                                                                                                            | Match  |
| `[platforms].supported`            | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), and [`stdio/main.roc`](stdio/main.roc) (`L10`, `App.stdio_program` at `core/App.roc:104,109`) | Match  |
| `[platforms]` surface & bundle     | `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/calc-sci-rpn-web.wasm"`           | [`web/build.sh`](web/build.sh) (`L15`, `--output=calc-sci-rpn-web.wasm`)                                                                                              | Match  |
| `[platforms]` purity & permissions | `purity = "pure"`, `permissions = []`                                                                     | `wants` returns `"{}"` at [`core/App.roc`](core/App.roc) (`L1418-1419`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))                            | Match  |
