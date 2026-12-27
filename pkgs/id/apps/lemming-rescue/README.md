# Lemming Rescue

Ten lemmings drop from the hatch (`H`), one every four beats, and march forward. They step up a single block, turn around at a taller wall or a blocker, and fall when the ground runs out. A fall of more than four cells kills a lemming unless it holds a floater, water (`~`) drowns it, and the exit (`E`) saves it.

X opens the hatch. A and D pick the previous or next lemming still on the field; the picked one shows as `@`. B turns the picked walker into a blocker that sends the others back, U into a builder that lays four bricks ahead of itself, and G into a digger that clears diggable blocks (`#`) straight down until it reaches air or steel (`=`). F gives any lemming a floater. Each skill has a budget of three on Easy, two on Normal and one on Hard, and you must bring home 5, 7 or 9 of the ten by beat 300; V before play picks the level.

The run's seed picks one of three levels, and every beat moves the lemmings in the order they came out, so the same keys always replay the same run. A lemming home is worth 100 points, and a win adds 20 for every unused skill. The first key starts the beat, one every 250 ms; in the terminal, enter `tick` for one beat. Saves replay at most 1000 inputs, beats included.

## Platforms and build

`app.toml` declares `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/lemming-rescue-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
