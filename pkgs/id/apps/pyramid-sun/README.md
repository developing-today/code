# Pyramid Sun

Clear ten cards in twelve turns. A card is open when both cards directly below it have gone. The bottom row starts open. Work up to the king at the summit.

Use `a` and `d` to move through the rows in reading order. Press `x` to pin a card, then `x` on another open card to remove a pair totalling 13. The ace is 1, jack 11, queen 12. The king clears alone. Pressing `x` again on a pinned card cancels the pin. A failed pair costs nothing. In text mode `>` is the cursor, `+` the pin and `!` both.

The first card on the sun wheel can also make a pair. Use `z` to combine it with the card under the cursor. Press `w` to advance time and rotate the wheel. Removing a pair, clearing a king or turning the wheel costs one turn and releases any pin. A cleared card earns ten points, with five more per unused turn on victory. `reset` deals the same puzzle again.

Each of 64 solo deals has a solution. The base holds two pairs, the middle three cards hold a pair and one card whose partner is on the wheel. The next row holds a pair. Spending sun cards on other matches can leave the puzzle stranded. You can reset or advance to dusk. Version S2 saves the deal, cursor, pin and up to twelve paid actions in 41 bytes.

Seed zero clears in six turns with 130 points. Play `xdx`, `dxdx`, `aaaaxax`, `az`, `axax`, `ax` in sequence. The fourth action pairs the four of diamonds with the nine of spades.

## Platforms and build

`app.toml` declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) at route `/pyramid-sun` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/pyramid-sun-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{}"` and includes 14 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Word/button aliases (`left`, `right`, `pin`, `sun`, `rotate`) canonicalise
to the tape keys; `next` deals the next puzzle after a result, and the
view shows cleared/score, a last-daylight DANGER warning, and a declared
button row.

`hint` moves the cursor to a free king, a sun pair, or a pairable free card; `undo` replays the journal without its last entry.
