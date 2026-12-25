# Joust Flap

Flap your mount (`P`) around a lava arena and knock enemy riders (`E`) off theirs. The view declares a button row — `[Left] [Flap] [Right] [Brake] [Pause] [Help] [Reset]` in play, `[Resume] [Help] [Reset]` while paused — and every label works exactly as written in the deck, the text box and the terminal. The same moves answer to F, W, space, `up` or `flap` (flap), A/D or `left`/`right` (steer, up to two speeds each way), and S, `down` or `brake` (brake to a stop and dive in one key), in any capitalisation. A goal line is always on screen, a `DANGER:` line warns about the reaching lava troll, flying low over lava, an egg about to hatch, a rider overhead or your last life, and an unknown or out-of-phase command is answered with a hint instead of being silently ignored (the hint is transient and not saved). Gravity pulls every rider down a little faster each beat; a flap pushes back up. Riders pass up through the ledges (`=`) and land on them from above. The arena wraps from one side to the other. Falling into the lava (`~`) costs a life.

When two riders meet, the higher one by at least half a cell wins: an enemy you hit from above drops an egg (`o`) and you score 500. Hit one from below and you lose a life; meet level and you both bounce away. Eggs fall to the nearest ledge and hatch into a new rider after 40 beats, so touch them first for 250 more. From wave 2, the lava troll (`^`) reaches up for 10 beats in every 60 and grabs you if you fly low over the lava.

Wave 1 has two riders, wave 2 three and wave 3 four faster ones. Clearing a wave scores 1000; clear all three to win. You have three lives and a short shield after each one is lost. Winning offers `[Continue]` (`c`/`continue`/`next`) into endless waves: eggs hatch faster, the lava troll reaches longer, and every second endless wave pays an extra life (max five). After a win or a loss, `[Retry]`/`reset` replays the same seed and `[Rematch]` (`rematch`/`again`, or `next` after a loss) deals the next seed, so neither ending is a dead end.

Enemy flaps and turns come from one stream seeded by the run, so the same seed and keys always replay the same fight. The first key starts the beat, one every 150 ms; `p`/`pause`/`resume` pauses and resumes (movement while paused is refused with a hint), `help`/`?` toggles controls help, and in the terminal, enter `tick` for one beat. Saves replay at most 2,400 inputs, beats included (`JF2` preserves paused state without altering the tape).

## Platforms and build

`app.toml` (`id = "joust-flap"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, web route `/joust-flap`) declares `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/joust-flap-web.wasm"`. In `game/Game.roc`, `wants` delegates to `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 150)` (`time.tick:150` while a run is active and unpaused).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
