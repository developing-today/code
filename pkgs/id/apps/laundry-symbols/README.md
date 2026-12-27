# Laundry & Fabric Care Symbol Decoder

Enter `decode wash40 nobleach tumblelow` to decode a care label: the three symbols decode to "Machine wash warm, at most 40 degrees C.", "Do not bleach." and "Tumble dry on low heat.", in label order. The decoder is fully offline and covers the standard ISO care symbols: washing (`wash30`, `wash40`, `wash60`, `handwash`, `nowash`), bleaching (`bleach`, `nobleach`), drying (`tumblelow`, `tumble`, `notumble`), ironing (`ironlow`, `iron`, `ironhigh`, `noiron`) and dry cleaning (`dryclean`, `nodryclean`).

The decoded label is the saved entry: a host can save the snapshot string and restore it to reproduce the same decoded label. An unknown symbol name is a typed error and leaves the previous label intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Laundry quiz

Type `play` for an escalating quiz over the same care-symbol table. Campaign 1 asks symbol meanings (6 rounds, 3 lives), campaign 2 garment scenarios (7 rounds, 2 lives), and campaign 3+ the hard scenario set (8 rounds, 1 life) with rising points per correct answer and streak bonuses. Answer with `answer <1-4>` or a bare `1`-`4`; `hint` costs 30 points once per round, `undo` takes back the last quiz move, `quit` returns to the decoder, and `next` starts the harder campaign after a win or loss (it is refused mid-game). Wrong answers on dangerous symbols (bleach, hot irons, forbidden cleaning) carry a DANGER warning. Finishing a campaign with lives left wins it, with a grade from S to D (F if you run out of lives). The view shows a `[Play] [1] [2] [3] [4] [Hint] [Undo] [Next] [Quit]` button row. Snapshots taken mid-quiz round-trip the full game state; legacy plain `decode ...` snapshots still restore with the game off.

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
- **Tests:** 28 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)
