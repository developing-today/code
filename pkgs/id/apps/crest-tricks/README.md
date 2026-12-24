# Crest Tricks

Two heralds play eight tricks with the jacks, queens, kings and aces of all four suits. You start. Use lowercase `a` and `d` to choose a card and `x` to play. `reset` restores the original deal (once the match ends, all other inputs are ignored).

Hearts H are always trump. D, C and S mean diamonds, clubs and spades. When replying, follow the lead's suit if you hold it. Otherwise any card is allowed. A higher card of the same suit wins. A heart beats any other suit. The winner gets one point and leads next. Five points guarantees victory, four each is a draw.

The solo rival plays the first winning legal reply it holds, or its first legal card when it cannot win. It leads its first remaining card. The table shows both cards from the previous trick beside the current lead. A blank lead means you open the trick.

The low six seed bits select the teaching deal or a shuffled pack. In seed zero `xxxxxxxx` wins 6 to 2. The second trick gives the CPU the lead and your queen of spades takes it back.

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits `C2<seed><pos><choice><journal>` using base64url symbols (`A-Z`, `a-z`, `0-9`, `-`, `_`) for the 1-byte deal, cursor, and choice fields plus 3-byte journal entries (`x<pos>A`) for up to eight played tricks (length `5..=29` with `len % 3 == 2`). `restore` replays the journal and falls back to `init(0)` unless `snapshot(candidate) == text`.
- **Records & Wants:** `records` emits JSON with `turn`, `score`, `rival`, and `app_result` (`app_id: "crest-tricks"`, `result_kind: "match"`, `players: ["herald","cpu"]`, `score`, `outcome` in `"in_progress" | "won" | "lost" | "draw"`, `summary`). `wants` returns `{}`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "crest-tricks"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/crest-tricks`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/crest-tricks-web.wasm"`, `purity = "pure"`, `permissions = []`), `crest-tricks` supports all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) and includes 12 inline `expect` tests in `game/Game.roc`:

| Platform       | Entrypoint         | Build script            | Output                      |
| -------------- | ------------------ | ----------------------- | --------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/crest-tricks.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/crest-tricks-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/crest-tricks-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text table view. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
