# Crest Tricks

Two heralds play eight tricks with the jacks, queens, kings and aces of all four suits. You lead the first trick. The view declares a button row — `[Left] [Right] [Play] [Hint] [Next] [Reset] [Help]` — and the parser accepts those exact labels, so the default-controls deck, the text box and the terminal all send the same commands. Case and word aliases work too: `a`/`A`/`left` and `d`/`D`/`right` (also `<`/`>`) move the cursor, `x`/`X`/`play`/`p`/`enter` plays the selected card, `h`/`hint` asks for a hint, `?`/`help` shows the command summary, `n`/`next`/`rematch` starts the next deal after a match, and `r`/`reset`/`restart` replays the current deal at the current level. Typing a card face such as `AH` or `ah` selects that card directly. Anything else — an unknown command, a card you do not hold, an illegal reply, `[Next]` before the match ends, or play inputs after it ends — is rejected with a notice in the view and changes nothing else.

Hearts H are always trump. D, C and S mean diamonds, clubs and spades. When replying, follow the lead's suit if you hold it; otherwise any card is allowed. A higher card of the same suit wins, and a heart beats any other suit. The trick winner leads next. At level 0 you need five of the eight tricks to win the match and four is a draw. Winning a match and taking `[Next]` escalates to the next deal at level 1 or higher: the target rises to six tricks (five is a draw), the rival stops spending trump on jack and queen leads, and a match win pays a bonus of 25 points per level. `[Next]` after a draw or loss keeps the level and moves to a new deal; `[Reset]` always replays the same deal at the same level. Levels cap at 9.

Each trick you take scores `10 + 5 × current streak` points before the streak increments. The view shows a `GOAL` line (tricks still needed, and how many the CPU needs to stop you), a `DANGER` line when you must win every remaining trick, when the target is already out of reach, or when the CPU has led trump, and the CPU's remaining card and heart counts (deducible from the known 16-card pack). A hint (three per match) tries every legal card, rolls the rest of the match out under a fixed policy — lead the dearest card, reply with the cheapest winner or shed the cheapest legal card — and selects the card with the best simulated finish, cheapest on ties. At the end of a match you get a grade: S for 8 tricks with no hints, A for 7 or more, B for a win, C for a draw, D for a loss with at least 3 tricks, otherwise F.

The solo rival replies with its cheapest winning legal card, or sheds its cheapest legal card when it cannot win; from level 1 it sheds a plain card instead of trumping a jack or queen lead. It leads its highest non-trump card, or its cheapest trump when it holds only hearts. The table shows both cards from the previous trick beside the current lead. A blank lead means you open the trick.

The low six seed bits select the teaching deal or a shuffled pack. In seed zero the tape `xddxxddxdddxxxx` wins 6 to 2 for 95 points (grade B); seed 2 with `ddddxddddxdddddxdxxxxx` loses 3 to 5.

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits a versioned C3 string: `C3<seed><pos><choice><level><hints><points:2><notice-length><journal><notice>`, using base64url symbols (`A-Z`, `a-z`, `0-9`, `-`, `_`) for the header fields, 3-byte journal entries (`x<pos>A`) for up to eight played tricks, and the current notice encoded as two symbols per byte (notices are at most 63 bytes). `restore` validates the header, replays the journal at the saved level, restores cursor, hints, points and notice, and falls back to `init(0)` unless `snapshot(candidate) == text`. Legacy C2 snapshots (`C2<seed><pos><choice><journal>`, length `5..=29` with `len % 3 == 2`) still restore exactly as before, at level 0 with no hints or notice.
- **Records & Wants:** `records` emits JSON with `turn`, `score` (points), `tricks`, `rival`, `level`, `hints`, and `app_result` (`app_id: "crest-tricks"`, `result_kind: "match"`, `players: ["herald","cpu"]`, `score`, `outcome` in `"in_progress" | "won" | "lost" | "draw"`, `grade` in `"S" | "A" | "B" | "C" | "D" | "F" | "-"`, `summary`). `wants` returns `{}`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "crest-tricks"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/crest-tricks`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/crest-tricks-web.wasm"`, `purity = "pure"`, `permissions = []`), `crest-tricks` supports all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) and includes 28 inline `expect` tests in `game/Game.roc`:

| Platform       | Entrypoint         | Build script            | Output                      |
| -------------- | ------------------ | ----------------------- | --------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/crest-tricks.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/crest-tricks-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/crest-tricks-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text table view. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
