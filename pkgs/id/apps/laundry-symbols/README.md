# Laundry & Fabric Care Symbol Decoder

Enter `decode wash40 nobleach tumblelow` to decode a care label into plain-language instructions, in label order. The decoder is fully offline and covers the standard ISO care symbols: washing (`wash30`, `wash40`, `wash60`, `handwash`, `nowash`), bleaching (`bleach`, `nobleach`), drying (`tumblelow`, `tumble`, `notumble`), ironing (`ironlow`, `iron`, `ironhigh`, `noiron`) and dry cleaning (`dryclean`, `nodryclean`).

The decoded label is the saved entry: a host can save the snapshot string and restore it to reproduce the same decoded label. An unknown symbol name is a typed error and leaves the previous label intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Laundry quiz

Type `play` for an escalating quiz over the same care-symbol table. Campaign 1 asks symbol meanings (6 rounds, 3 lives), campaign 2 garment scenarios (7 rounds, 2 lives), and campaign 3+ the hard scenario set (8 rounds, 1 life, campaign 20 is the summit) with rising points per correct answer and streak bonuses. The host seed permutes question order and rotates option order per round (seed 0 is the original order). Answer with `answer <1-4>` (or `a`-`d`) or a bare `1`-`4`; commands are case-insensitive. `hint` costs 30 points, at most once per round and 3 per campaign, becoming debt against future points if you cannot pay; quiz moves are final (no undo, and `restart` retries the same campaign at your banked score with hints/debt carried over). The decoder, `example` and workspace are locked during a quiz so they cannot leak answers. `quit` returns to the decoder, but `play` then resumes that campaign at its bank with hints/debt kept — only a finished campaign (win or loss) lets `play` start a fresh run with debt cleared. `next` starts the harder campaign only after a win. Invalid input explains itself and consumes no turn, life or point. The view shows GOAL and DANGER lines plus a state-aware verbatim button row such as `Buttons: [1] [2] [3] [4] [hint] [restart] [quit]`. Finishing a campaign with lives left wins it, with a grade from S to E (hints cost grade bands, so every grade is reachable; F if you run out of lives). Snapshots taken mid-quiz round-trip the full game state (`game2;` format, forged values projected onto reachable states — answered rounds, lives, win/loss, bank, score, hints and debt must agree); legacy `game1;` and plain `decode ...` snapshots still restore under the same validation.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest metadata

Declared in `app.toml` (`id = "laundry-symbols"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/laundry-symbols"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/laundry-symbols-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 43 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)
