# Unit Price

Compare two prices for the same product. Enter a package price in dollars and its size, then do the same for the second package. Match units first. A 12-ounce box for $3.75 and a 24-ounce box for $6.50 cost $0.3125 and $0.2708 per ounce, respectively.

Open [Everyday apps](https://id-launchpad.developing-today.workers.dev/try/#unit-price) or enter `compare 3.75 12 6.50 24` on the line-based host. The `example`, `help`, and `reset` commands work across hosts. Single-line commands are bounded to 160 UTF-8 bytes (`core/App.roc`).

Prices use cents and sizes use thousandths. Cross multiplication chooses the lower unit price before rounding to four decimal places. Enter a price from 0 to 999999.99 and a size from 0.001 to 999999.999. The app makes no network requests.

## Challenge mode

Type `challenge` to start a five-round arcade game. Each round shows two
packages and asks which is cheaper per unit: `answer a`, `answer b`, or
`answer tie` (bare `a`/`b`/`tie` also work). Margins shrink as rounds
rise. Correct answers earn 100–300 pts plus a 25-pt-per-streak bonus; a
wrong answer costs 50 pts and one of three lives, and losing all three
ends the game early. `next` advances after answering; skipping an
unanswered round is refused. While a round is unanswered the calculator
is locked (`compare`, `example`, presets, history, pin, undo/redo, and
export are refused, and earlier results are hidden) so it cannot be
used as an answer oracle.

`hint` reveals both unit rates for 30 pts once per round (repeats in
the same round are free). If the score cannot cover it, the shortfall
goes on a debt tab: earnings repay the tab before banking, and the tab
survives `quit`, `reset`, and snapshot restore — there is no way to
launder it. `quit` (or `reset`) mid-game forfeits: recorded as a loss
with grade F and no easing. Starting a challenge mid-game is refused;
finish, quit, or reset first.

The first game on seed 0 is the legacy fixed board; every later attempt
(and any seeded game) deals a fresh board derived from the attempt and
seed, so a memorised answer tape cannot be farmed by restarting.
Winning a game (3+ round wins) raises the tier for the next game:
tighter margins and +10 pts per round per tier, up to tier 5. Losing
eases the next game instead: 4 lives and wider margins, with the grade
capped at A.

Grades run S–F on 5/4/3/2/1/0 round wins, all reachable; S additionally
requires no hints, no debt, and an uneased game (a hinted or eased
perfect run grades A), and a forfeit grades F. The view always shows
`GOAL:` / `DANGER:` / `SCORE:` / `GRADE:` lines and a verbatim,
state-aware `Buttons:` row listing the exact command tokens that fire
right now, for example `Buttons: answer a | answer b | answer tie |
hint | quit | help | reset` during an unanswered round. Commands are
exact: capitalised, bracketed, or punctuated forms (`Answer B`,
`[answer b]`, `answer b!`) and any other junk or inapplicable input
return an `ERROR:` message and change no state.

Challenge state is saved in snapshots: a game whose meta fields are all
at their legacy defaults still serialises as the old `up2` envelope,
byte for byte, while attempt/debt/tier/easing/forfeit/seed state uses
the additive `up3` envelope wrapping the usual inner snapshot, so a
game restores exactly. Legacy `compare ...`, `ws1`, and `up2` snapshots
still restore as before. Forged challenge records are bounds-checked
field by field before any arithmetic and must be reachable (lives match
losses, score is capped by what the wins could have earned plus the
debt tab), or the snapshot is rejected.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare` (standalone 1-word `compare` shows pinned A/B slots; `compare <price_a> <size_a> <price_b> <size_b>` compares package prices)
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `compare 3.75 12.000 6.50 24.000`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.

## Platforms and capabilities

Declared in [`app.toml`](./app.toml) (`id = "unit-price"`, `name = "Unit Price"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`):

- Program entry: `[program]` (`kind = "roc-world"`, `source = "program/"`)
- Route: `/unit-price` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms (`[platforms]`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "semantic"`, `line_mode = true`
- Web WASM bundle: `wasm_bundle = "web/unit-price-web.wasm"`
- Purity & permissions: `purity = "pure"`, `permissions = []` ([`core/App.roc`](./core/App.roc) lines 35–36 return `wants = |_model| "{}"` and lines 859–1194 define 53 inline `expect` checks)

## Host ABI & Platform Contracts

- **Shared Roc core ([`core/App.roc`](./core/App.roc))**: Defines `State : Model` (line 9), exports `program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })` (lines 11–21) and `stdio_program = { init, update, view: stdio_view }` (lines 23–32), implements `wants = |_model| "{}"` (lines 35–36), and includes 53 inline `expect` checks (lines 859–1194).
- **World host adapter ([`program/main.roc`](./program/main.roc))**: Binds `program = App.program` against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) under [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md). [`program/build.sh`](./program/build.sh) is a zero-argument standalone `wasm32` build (`--wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` and `validate`) emitting `program/unit-price.wasm`.
- **Web WASM adapter ([`web/main.roc`](./web/main.roc))**: Binds `program = App.program` against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) under [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md). [`web/build.sh`](./web/build.sh) is a zero-argument standalone `wasm32` pipeline (`wasm-opt`, `wasm-tools`, plus `wasm_size_budget unit-price unit-price-web.wasm` via [`../../examples/wasm-size-budget.sh`](../../examples/wasm-size-budget.sh)) emitting `web/unit-price-web.wasm`.
- **Stdio adapter ([`stdio/main.roc`](./stdio/main.roc))**: Binds `program = App.stdio_program` against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) under [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md); [`stdio/build.sh`](./stdio/build.sh) is a zero-argument standalone `x64musl` native build emitting `stdio/unit-price-stdio`.
- **Capabilities & wants ([`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))**: `wants` returns `"{}"` with no capability requests, matching `purity = "pure"` and `permissions = []` in [`app.toml`](./app.toml).

## Tests and builds

Run from the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/unit-price/core/main.roc  # 53 expect checks in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/unit-price/program/build.sh   # builds program/unit-price.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/unit-price/web/build.sh       # builds web/unit-price-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/unit-price/stdio/build.sh     # builds stdio/unit-price-stdio
```

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)
