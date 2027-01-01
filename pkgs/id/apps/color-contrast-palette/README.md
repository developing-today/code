# Color Contrast & Palette Checker

Check the WCAG contrast of a text colour on a background, convert a colour
between hex, RGB and HSL, and build a palette from one colour. It runs on
`roc-world`, `roc-web-wasm` and `roc-stdio` with the same commands.

## Commands

| Command                    | Result                                                             |
| -------------------------- | ------------------------------------------------------------------ |
| `contrast <text> <back>`   | The ratio and the AA and AAA results for normal and large text     |
| `check <text> <back>`      | The same as `contrast`                                             |
| `convert <colour>`         | Hex, RGB, HSL, relative luminance and the better text colour       |
| `palette <colour>`         | Complement, analogous, triadic, split complement, tints and shades |
| `save`                     | Keep the last checked pair, up to 8                                |
| `forget`                   | Clear the saved pairs                                              |
| `example`, `help`, `reset` | Run the worked example, show the formats or start over             |
| `challenge [<seed>]`       | Start the arcade challenge (below)                                 |
| `answer <n>` or `<n>`      | Answer by choice number (the word itself also works)               |
| `hint` / `next` / `undo`   | Paid hint / skip, harder or eased run / take back one move (debt)  |
| `restart` / `quit`, `off`  | Fresh board at the same seed / forfeit mid-run, leave at the end   |

A colour is `#RRGGBB`, `#RGB`, `rgb(r,g,b)` with channels 0 to 255, or
`hsl(h,s%,l%)` with a hue of 0 to 360. Write rgb and hsl with no spaces.
Hex digits and the rgb and hsl names ignore case.

## Worked example

```text
contrast #777777 #FFFFFF
#777777 on #FFFFFF: 4.48:1 (AA large only)
AA normal text, 4.5:1: fail
AA large text, 3:1: pass
AAA normal text, 7:1: fail
AAA large text, 4.5:1: fail
```

Black on white is `21.00:1 (AAA)`. Large text is 18pt, or 14pt bold.

## How it is computed

The ratio is (L1 + 0.05) / (L2 + 0.05), where L1 is the lighter relative
luminance. Each channel's linear value comes from a 256-entry table of
WCAG 2 values times 10^10, so the rest of the arithmetic is whole
numbers. The ratio is shown rounded half up to two decimals, and each
pass compares the exact ratio, so 4.48:1 never passes AA.

HSL is rounded to whole degrees and percents. Palette colours turn the
hue and keep the saturation and lightness. Tints and shades move the
lightness by 15 and 30 points. A grey has no hue, so only its tints and
shades differ.

## Snapshots

A snapshot is the list of commands that rebuilds the state, separated by
semicolons, for example
`contrast #000000 #FFFFFF;save;palette #336699`. Restore replays it and
accepts only that canonical form. A challenge snapshot prefixes its
numeric state to that same text (below); an idle state carrying a debt
tab or board salt prefixes `tab-state <debt> <attempt>` instead.
Debt-free idle snapshots are exactly the legacy form and restore and
re-snapshot byte-identically.

## Manifest and platforms

`app.toml` declares `id = "color-contrast-palette"`, `name = "Color Contrast & Palette Checker"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program] kind = "roc-world"` (`source = "program/"`), and `[interfaces.web]` `mode = "adapter"`, route `/color-contrast-palette`.

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and input:** `default_surface = "semantic"`, `line_mode = true`
- **Web bundle:** `web/color-contrast-palette-web.wasm`
- **Purity and permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:57` returns `wants = |_model| "{}"`)

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/color-contrast-palette/core/main.roc
bash apps/color-contrast-palette/program/build.sh
bash apps/color-contrast-palette/web/build.sh
bash apps/color-contrast-palette/stdio/build.sh
node apps/color-contrast-palette/test-web.mjs
```

`core/App.roc` contains 140 `expect` checks.

## Challenge mode

`challenge` (or `challenge <seed>`) starts a seeded 9-round arcade quiz:
level 1 (rounds 1-3) pick the better text colour (`1=black`, `2=white`),
level 2 (rounds 4-6) judge AA normal text at 4.5:1 (`1=yes`, `2=no`),
level 3 (rounds 7-9) name the rating (`1=aaa`, `2=aa`, `3=aa-large`,
`4=fails`). Answer with `answer <n>`, a bare number, or the word itself
(`guess` is an alias); an out-of-range number is rejected with an
`ERROR:` and no state change, as is any junk or inapplicable command
(bracketed labels like `[Hint]` included). You have 3 lives; a wrong
answer loses one and resets the streak, and at 1 life the view shows a
`DANGER` warning. The colour tools (`contrast`, `convert`, `palette`,
`save`, `example`) lock while a run is live — and while an undo could
still return to it — because they would compute the answer; the last
calculator result and saved ratios are hidden for the same reason.

Scoring is exact: a correct answer pays `50 + 50 x level + streak bonus

- 10 x tier`, where the streak bonus is `10 x current streak`capped at
50 and tier is 0 on the first run, and pays any debt tab before it
scores. The goal is`600 + 150 x tier`net points, with tier capped at
5 for both goal and bonus, so a perfect first run scores 1650 against a
goal of 600.`hint`costs 25 points once per round; any part the score
cannot cover becomes debt instead of a free hint.`undo`takes back the
last answer, hint or skip (including the move that ended the run) for
100 debt, so it never refunds what a move revealed or charged. The
end-of-run grade is on the net score: S at 200% of goal, A at 150%,
B at 125%, C at 100% (a win), D at 50%, otherwise F; every band is
reachable in play. The view shows`GOAL:`, `DANGER:`(while running),`SCORE:`(with debt and net) and`GRADE:`lines, plus a verbatim
state-aware`Buttons:`row of exact tokens that currently fire (for
example`Buttons: 1 2 hint next restart quit help`in a level-1 round,`Buttons: challenge example help reset`at idle, with`save`/`forget`
  only when they would succeed) for the default-controls deck, auto text
  box and Quake terminal.

`next` skips a round without revealing the answer. After a win it banks
the net score and starts a harder run (next seed, tier + 1, higher goal,
finer colour channels: 51-steps, then 17, 5, then any channel value, so
ratios land nearer the thresholds); after a loss it banks nothing and
eases instead: same tier, next seed, 4 lives. `restart` deals a fresh
board at the same seed, tier and bank via an attempt salt (attempt 0 is
the legacy board), so a memorised board cannot be farmed. Abandoning a
live run — `quit`/`off` (recorded as a loss on the end screen; quit
again to leave), `restart`, a new `challenge`, or `reset` — forfeits for
50 debt. The debt tab and board salt survive quit, restart, reset and
snapshot restore, and settle against the finished score when a run ends
normally.

With no challenge running and no debt or salt, the snapshot is exactly
the legacy form; legacy snapshots restore with the challenge off. A
challenge snapshot prefixes its numeric state (`challenge-state seed
round score lives streak gmode hinted bank tier has_undo undo_gmode
undo_round undo_score undo_lives undo_streak undo_hinted`, plus
`debt attempt` only when either is nonzero, so debt-free first-attempt
snapshots stay byte-identical) ahead of the same legacy text, and the
earlier 7-field challenge snapshot form still restores with
bank/tier/undo/debt/attempt off. Snapshot fields are bounds-checked
against reachable play before any arithmetic: score by the rounds that
can have paid it, bank by 1740 per tier, streak by rounds played, and a
win only at round 9 with the goal met net of debt.

## Host ABI & Platform Contracts

`color-contrast-palette` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/color-contrast-palette"`, `wasm_bundle = "web/color-contrast-palette-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `App.program` via `Panel.keep_status`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for native/host execution and text/semantic protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `App.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/color-contrast-palette`.
- **`roc-stdio`** (`stdio/main.roc` -> `App.stdio_program`): Exposes the line-mode stdio entrypoint directly from `App.stdio_program`.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`core/App.roc:56-57`)**: `wants = |_model| "{}"` emits an empty capability request object on every state.
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T00:58:23Z` (`origin/main` `2cdaad174836`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                                        | Verified source / contract alignment                                                                                                                                                                                                               |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "color-contrast-palette"`, `name = "Color Contrast & Palette Checker"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`                                                           | Matches `app_id = "color-contrast-palette"` (`core/App.roc:41`) and directory `pkgs/id/apps/color-contrast-palette/`.                                                                                                                              |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                                        | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:18`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/color-contrast-palette.wasm`.    |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/color-contrast-palette"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/color-contrast-palette-web.wasm`.                                  |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/color-contrast-palette-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `App.stdio_program` (`core/App.roc:25`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/color-contrast-palette-stdio`. `core/App.roc` has 140 inline `expect` checks (`L1122-1306`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                              | `wants = \|_model\| "{}"` (`core/App.roc:56-57`) declares no host subscriptions or capability requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                               |
