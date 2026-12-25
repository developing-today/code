# Unit Price

Compare two prices for the same product. Enter a package price in dollars and its size, then do the same for the second package. Match units first. A 12-ounce box for $3.75 and a 24-ounce box for $6.50 cost $0.3125 and $0.2708 per ounce, respectively.

Open [Everyday apps](https://id-launchpad.developing-today.workers.dev/try/#unit-price) or enter `compare 3.75 12 6.50 24` on the line-based host. The `example`, `help`, and `reset` commands work across hosts. Single-line commands are bounded to 160 UTF-8 bytes (`core/App.roc`).

Prices use cents and sizes use thousandths. Cross multiplication chooses the lower unit price before rounding to four decimal places. Enter a price from 0 to 999999.99 and a size from 0.001 to 999999.999. The app makes no network requests.

## Challenge mode

Type `challenge` to start a five-round arcade game. Each round shows two
packages (pasta, rice, coffee, detergent, then a close-call trail mix —
margins shrink as rounds rise) and asks which is cheaper per unit:
`answer a`, `answer b`, or `answer tie`. Correct answers earn 100–300 pts
plus a 25-pt-per-streak bonus; a wrong answer costs 50 pts and one of
three lives, and losing all three ends the game early. `hint` reveals both
unit rates for 30 pts once per round (repeats are free), but only with at
least 30 pts banked — there are no free hints at score 0. `next` advances
after answering (and starts a fresh game once one is finished); skipping
an unanswered round is refused with a danger warning. While a round is
unanswered the calculator is locked (`compare`, `example`, presets,
history, pin, undo/redo, and export are refused, and earlier results are
hidden) so it cannot be used as an answer oracle. Finishing all five
rounds awards a grade from S (5 wins) to F (0 wins); a perfect run scores
1250 pts. The view always shows the goal/score line and a
`Buttons: [challenge] [answer a] [answer b] [answer tie] [next] [hint]
[help] [reset]` row whose labels are exact commands; capitalised or
bracketed forms (`Answer B`, `[answer b]`) and bare `a`/`b`/`tie` work
too. Challenge state is
saved in snapshots inside an `up2` envelope wrapping the usual
inner snapshot, so a game restores exactly; legacy `compare ...` and
`ws1` snapshots still restore with no game in progress.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare` (standalone 1-word `compare` shows pinned A/B slots; `compare <price_a> <size_a> <price_b> <size_b>` compares package prices)
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `compare 3.75 12.000 6.50 24.000`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.

## Platforms and capabilities

Declared in `app.toml` (`id = "unit-price"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`):

- Route: `/unit-price` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "semantic"`, `line_mode = true`
- Web WASM bundle: `web/unit-price-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 37 `expect` checks)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/unit-price/`:

```sh
roc test core/main.roc        # 37 expect checks in core/App.roc
bash program/build.sh         # builds program/unit-price.wasm
bash web/build.sh             # builds web/unit-price-web.wasm
bash stdio/build.sh           # builds stdio/unit-price-stdio
```
