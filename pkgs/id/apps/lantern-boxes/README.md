# Lantern Boxes

Connect nine festival posts to light four lanterns. **A** goes first. Each player claims one open edge per turn. Whoever completes a square earns its lantern, even if the rival strung all three other sides.

Use **A** and **D** to cycle backward and forward through the open edges. The cursor wraps in reading order and skips claimed edges. Press **X** to add the selected string. In text mode, plus signs mark the posts, brackets mark the cursor and letters inside the boxes show who owns the lanterns.

Completing one or two boxes gives the same player another turn. After all twelve strings are up, the higher lantern count wins. Two apiece is a draw.

Both players share the controls without seat reservations or a clock. Send `reset` to start again. All seeds have the same starting layout. Version 1 saves store the cursor and the order of up to twelve claimed edges.

At seed 0 play `xxxdxxxxxxxxx` one letter at a time. Leave the upper middle vertical string for last. **B** takes the two lower lanterns, then closes both upper squares at once to win 4 to 0.

## Platforms & build

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]` with
`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/lantern-boxes-web.wasm"`,
`purity = "pure"`, and `permissions = []`.

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
