# Velvet Twenty-One

Try to finish five hands above ten play chips. X deals for two chips. Press X again to hit, Z to stand or D to double your stake to four and take exactly one final card. Doubling requires the original two cards and four available chips. Chips change at settlement. The session ends early when you cannot cover the next hand.

An ace counts as eleven when possible, otherwise one. Face cards and T count ten. C, D, H and S mean clubs, diamonds, hearts and spades. A two-card 21 wins three chips unless both sides have it. Either natural ends the hand immediately. The dealer stands on every 17, including soft 17. A regular win gains the stake, a loss costs it and a tie changes nothing. There is no split or insurance. **S** surrenders a fresh two-card hand
for half the stake. Soft totals are labelled. After five hands **N**
starts the next shoe at a stake one chip higher, chips carrying over.
The bottom button row ([Deal/Hit X] [Stand Z] [Double D]
[Surrender S] [Reset]) plays the whole hand by tap/click.

Each hand uses a fresh 52-card deck. Only the dealer's first card is visible during your turn. The saved input sequence can reconstruct the entire deal using the `V1` snapshot format in `game/Game.roc` (13 to 240 UTF-8 bytes encoding the offset seed and canonical logbook; malformed or non-canonical snapshots fall back to `init(0)`).

Seed zero route `xxzxzxzxzxz` hits once then stands in the first hand and stands on each following deal. The result is a draw at ten chips.

All chips are fictional, local to the run and have no monetary value. There are no purchases or external services. The seeded sequence is reproducible. Use `reset` to replay it.

## Platforms and capabilities

Declared in `app.toml` (`id = "velvet-twenty-one"`, `name = "Velvet Twenty-One"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`):

- Program & web interface: `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/velvet-twenty-one"`
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/velvet-twenty-one-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/velvet-twenty-one/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 14 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
