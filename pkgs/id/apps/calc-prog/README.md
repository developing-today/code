# Programmer calculator (`calc-prog`)

Second app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app (`version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` in `core/App.roc` with 69 inline `expect` checks) declaring all eight surfaces in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, route `/calc-prog`, and `wasm_bundle = "web/calc-prog-web.wasm"`.

The register is a bit pattern 8, 16, 32 or 64 bits wide. Every operation wraps modulo 2^width, like a fixed-width machine integer. The value is shown in DEC, HEX, OCT and BIN at once, and `signed` reads the same bits as two's complement.

## Commands

Numbers accept decimal (optionally negative), `0x` hex, `0o` octal and `0b` binary, with `_` separators. Commands are case-insensitive and accept `[bracketed]` labels and aliases (see Challenge mode).

- `set <n>`: load the register
- `and <n>`, `or <n>`, `xor <n>`, `not`
- `add <n>`, `sub <n>`, `mul <n>`, `neg`: wrapping arithmetic
- `shl <k>`, `shr <k>`, `rol <k>`, `ror <k>`: shifts and rotations (`shr` is arithmetic when signed)
- `flip <bit>`: toggle one bit
- `swap`: reverse the byte order within the width
- `width 8|16|32|64`: change the width (the value is truncated)
- `signed`, `unsigned`: change how DEC reads the bits
- `clear`: set the register to 0

128-bit widths and the IEEE-754 float inspector from the research brief are not in this slice.

## Build and test

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/calc-prog/core/main.roc  # 69 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/calc-prog && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/calc-prog && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/calc-prog && bash stdio/build.sh'
python3 -I pkgs/id/scripts/roc_app_census.py --check --app calc-prog
printf 'width 8\nset 0x81\nrol 1\n' | ./pkgs/id/apps/calc-prog/stdio/calc-prog-stdio
```

## Challenge mode

`challenge` starts a seeded 5-round campaign over the register (seed 0 keeps the original round 1-5 targets; any other seed shifts every target deterministically, and endless rounds rotate their targets even on seed 0). Winning round 5 completes the campaign and grades it (S at 800+, A 700+, B 550+, C 400+, D 200+, else F; a flawless campaign banks 875); `next` then continues into endless rounds with fewer lives (2 from round 6, 1 from round 11). `next` before any campaign is refused rather than silently starting one.

Use the register freely, then `check` submits it. A wrong check costs one of 3 lives and says what mismatched (width, signedness, value, direct-set taint, or finishing move), with a `DANGER` warning on the last life. A direct `set`/`clear` onto the target does not count — including loading the target bits at a wider width and resizing or flipping away and back — and neither does a no-change move (`or 0`, `add 0`, `shl 0`): the required finishing operation must really construct the target at the target width (a width change clears the recorded finisher), though setting a non-target start recovers. `hint` gives a tiered clue (method, starting value, exact finish; max 3 per round) and each tier costs 25 points from that round's award, so a hint is never free even at score 0: unpaid hint tiers become hint debt that survives `reset` and lose/retry and is deducted from later awards (any amount the 25-point award floor cannot collect stays owed). Winning banks 100 + 25 per remaining life minus hint and debt costs (floor 25). `next` escalates after a win and retries after a loss for -50; `challenge` during a campaign is refused instead of wiping the score, and `reset` restarts the campaign while keeping the width/signed/seed setup (and any hint debt).

The view declares a state-aware verbatim button row for the default-controls deck — `Buttons: [challenge] [help] [reset]` before a campaign, `Buttons: [check] [hint] [help] [reset]` during a round (the hint button disappears once hints are spent), `Buttons: [next] [help] [reset]` after a win/loss/completion — listing only commands that do something right now. The text box and Quake terminal drive the same commands: case, `[brackets]`, a leading `/` and aliases (`submit`, `clue`, `continue`, `again`, `load`, `toggle`, `byteswap`, `clr`, `?`) all canonicalise to the same verbs. Unknown, empty, malformed or argument-misplaced commands are refused with a message naming the problem and change nothing.

Challenge state is in records (round/score/lives/state/hints/grade/hint-debt) and snapshots. Snapshots are additive: legacy snapshots without a seed, and with the old 4-field or 8-field game string, still restore as calculator-plus-challenge, and debt-free game strings encode byte-identically to the 8-field form (hint debt appends a 9th field only when owed); implausible challenge state (round 0, score banked before any win, lives above the round's allowance, campaign-complete off round 5, a finisher with no moves, unknown state) is discarded rather than trusted, with the calculator itself preserved.

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` at `core/App.roc:65`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program` at `core/App.roc:65`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc))**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:72-76`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: [`core/App.roc`](core/App.roc) exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`; `69` inline `expect` checks) with `wants = |_model| "{}"` (`core/App.roc:928-929`) conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), matching [`app.toml`](app.toml) (`app.toml:22-23`, `purity = "pure"`, `permissions = []`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T15:03:07Z` / `2027-01-01T09:03:07-06:00` (base `2da4429b767b694e5d86818ab4bb768b87b82342`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T15:03:07Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                   | Verified source alignment                                                                                                                                                                   |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "calc-prog"`, `name = "Programmer calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`         | Matches `records` (`core/App.roc:906-907+`) and directory `pkgs/id/apps/calc-prog/`.                                                                                                        |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                   | `program/main.roc:10` binds `App.program` (`core/App.roc:55-65`); `program/build.sh` emits `calc-prog.wasm`.                                                                                |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/calc-prog"`                                                                                                                    | `web/main.roc:10` binds `App.program` with `wasm_bundle = "web/calc-prog-web.wasm"`; `web/build.sh` checks `wasm_size_budget`.                                                              |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "semantic"`; `line_mode = true` | `stdio/main.roc:10` binds `App.stdio_program` (`core/App.roc:67-72`); `stdio/build.sh` emits `calc-prog-stdio`. `core/App.roc` has 1,265 lines and 69 inline `expect` checks (`L999-1260`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                         | `wants =                                                                                                                                                                                    | _model | "{}"` (`core/App.roc:928-929`) matches zero runtime capability requests. |
