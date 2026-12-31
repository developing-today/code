# Gilded Draw

Try to finish five hands above five play chips: 6+ wins, 5 draws, under 5 loses. `deal` deals five cards and takes the 1-chip stake immediately. `left`/`right` (A/D) move the cursor, `hold` (Z) toggles a hold on the selected card, and `hold1`–`hold5` toggle a card directly. `draw` replaces all unheld cards once, left to right, and settles the hand; `x`/`play`/`enter` deal or draw as appropriate. `deal` and `draw` are distinct: typing one in the wrong phase is refused with an explanatory note rather than silently doing the other, as are unknown commands. You may keep all five or discard all five. A fresh 52-card deck supplies each hand. On the final hand a straight or better earns a +2 gilded bonus on top of the pay table. Final grades: Bronze 6, Silver 7–9, Gold 10–14, Gilded 15+ chips.

T means ten. C, D, H and S mean clubs, diamonds, hearts and spades. An ace may be high or low in a straight. A pair of tens or lower returns nothing. The highest qualifying hand pays once.

| Hand            | Chips returned, including the stake |
| --------------- | ----------------------------------- |
| Jacks or better | 1                                   |
| Two pair        | 2                                   |
| Three of a kind | 3                                   |
| Straight        | 4                                   |
| Flush           | 6                                   |
| Full house      | 9                                   |
| Four of a kind  | 25                                  |
| Straight flush  | 50                                  |
| Royal flush     | 250                                 |

Seed zero route `xdzaazxxxxxxxxzdzdzx` keeps two aces on the first deal, redraws everything on the next three and keeps three tens on the last. It ends with seven chips (Silver). The same route using only the on-screen button labels (`deal right hold left left hold draw …`) is covered by an expect, as is a button-only losing run (`deal draw` five times, discarding everything, ends with three chips).

All chips are fictional, local to the run and have no monetary value. There are no purchases or external services. The seeded sequence is reproducible: `reset` replays the same seed and `next` starts the next seed, but both are locked while a run is in progress so a dealt hand cannot be peeked at and abandoned — they unlock before the first deal and after hand five. `hint` suggests holds (a made hand stays pat, a four-flush or four-card straight draw is kept whole, otherwise pairs/trips and jacks-or-better) but is limited to two per run; a hint that already matches your holds spends nothing.

## Platforms and build

`app.toml` declares `id = "gilded-draw"`, `name = "Gilded Draw"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/gilded-draw"`, and all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/gilded-draw-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{}"` and includes 34 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

The view's `Buttons:` row is state-aware and verbatim: every label (`deal`, `left`, `right`, `hold`, `hold1`–`hold5`, `hint`, `draw`, `next`, `reset`) is an exact typed command that is live right now, so the default-controls deck, a text box, and a terminal all drive the same logic; capitalised forms and A/D/Z/H/X/N are also accepted. The view shows GOAL and grade lines, score and net chips, hints left, the return still needed to finish above five, a DANGER call on the final hand (priced with the gilded bonus), a short stack, or a draw that would break a made hand, a WIN CLINCHED call once losing out still finishes ahead, and a note explaining any refused or unknown command. Snapshots are `G2…` (legacy `G1…` strings still restore, with hints reset); the suffix carries hints used and the current note, and forged selectors/logbook/suffix digits are rejected by re-snapshot comparison. Records include an additive `grade` field.

## Host ABI & Platform Contracts

This app targets the three canonical Roc platform bindings documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md):

- **World platform (`program/main.roc`)**: exports `Game.program` for the `roc-world` host contract (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `default_surface = "text"`, `line_mode = true`).
- **Web WASM adapter (`web/main.roc`)**: exports `Game.program` for `roc-web-wasm` (`route = "/gilded-draw"`, `mode = "adapter"`, `wasm_bundle = "web/gilded-draw-web.wasm"`).
- **Stdio host (`stdio/main.roc`)**: exports `Inspect.stdio(Game.program)` via `midway.Inspect` (`id-midway-kit`) for [`roc-stdio`](../../examples/roc-stdio/README.md) line-mode terminals (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` share the same text surface).
- **Capabilities & purity**: `app.toml` declares `purity = "pure"` and `permissions = []`, matching `game/Game.roc` (lines 424–425: `wants = |_m| "{}"` under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); no host capability requests).

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `077336ac6d31`:

- **Identity & routing:** `id = "gilded-draw"`, `name = "Gilded Draw"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/gilded-draw"`, `wasm_bundle = "web/gilded-draw-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_m| "{}"` (`game/Game.roc:424-425`) with zero host capability requests and `34` inline `expect` assertions (`game/Game.roc:520-672`); `program/main.roc:10`, `web/main.roc:10`, and `stdio/main.roc:12` bind `Game.program` (`game/Game.roc:31`) with zero code-level manifest drift.
