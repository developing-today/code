# Sonar Hunt (`sonar-hunt`)

Dual-mode hidden-submarine hunt & 2-player LAN/hosted Ping Duel built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26106`).

## Features

- **`12×10` Seeded Ocean with Thermal Ridges (`^`):** 10–14 seamounts block submarine movement and add `+1` sonar attenuation (`[THERMAL]`) when intervening between ping source and target.
- **Solo Hunt (Default Mode — `#26106`):** Hidden enemy submarine follows a pure deterministic patrol `sub_pos(seed, tick)`. Issue active sonar pings (`x` / `ping A1..L10`) for `DIRECT`/`HOT`/`WARM`/`COOL`/`COLD` range bands, listen on passive hydrophone (`z` / `listen`) for quadrant bearings, and drop limited depth charges (`f` / `drop A1..L10`, 14 charges, direct=2 dmg sink, splash=1 dmg) within 24 turns.
- **2-Player LAN/Hosted Ping Duel (`u` / `mode duel` / 2nd `players` join):** Two 3-HP submarines (`p1`, `p2`, 8 torpedoes, 2 decoys) with `players` seat binding and automatic deterministic Tactical AI takeover for open seats. Active pinging exposes your ping origin sector to your rival; decoys fool enemy pings.
- **Zero-Leak Hidden-Info Projection & Commitment Reveal:** Uses `Viewer` and `HiddenView.own_only` (`as p1|p2|spectator`) with initial salted commitment hashes (`commit_p1`, `commit_p2`). Zero opponent coordinates or commitment salts leak in `view`, `records`, or `stdio` prior to post-match `reveal`.
- **Arcade Loop:** Live `SCORE` (base score − 25 per hint, floored at 0) plus `SEED`/`DIFF` in the view header and `score`/`live_score`/`hints` in `records`; a `[Hint] [Undo] [Next] [Reset]` button row in the view footer. `hint` spends no tick/turn (Solo: bearing + echo band from the cursor; Duel: public-state tactical advice only, never rival coordinates). `undo` truncates the last taped command and replays the rest — including rolling back the derived Tactical AI reply, a reveal, or the winning move. `next` after a terminal phase starts a fresh seed (`seed + 1`), one difficulty harder (cap 3) after a win/decisive duel, same difficulty after a solo loss.
- **Persistence & Replay:** `id.run/v1` + `app_result` + `RunGraph`, `persistence_hint` (`"auto_saved"` solo / `"pinned_permanent"` duel), and verified `< 2048` B `SH1|...` snapshots (legacy pre-hint snapshots still verify: the hint count only enters the state hash when a hint was used).

## Controls

- `w`/`a`/`s`/`d` (or `move n|w|s|e`, `up`/`down`/`left`/`right`, `north`/`south`/`west`/`east`, `↑`/`↓`/`←`/`→`, uppercase): Move sonar cursor (Solo) or steer submarine (Duel). All aliases canonicalise (trim + lowercase) to the same taped token, so snapshot replay of any spelling stays valid.
- `x` (or `ping [A1..L10]`): Active sonar ping.
- `f` (or `drop [A1..L10]` / `fire [A1..L10]`): Drop depth charge (Solo) or fire torpedo (Duel).
- `z` (or `listen` / `decoy`): Passive hydrophone bearing (Solo) or deploy acoustic decoy (Duel).
- `u` (or `mode solo|duel`): Toggle Solo Hunt vs 2P Ping Duel before turn 1.
- `v` (or `difficulty 1|2|3`): Cycle difficulty before turn 1.
- `as p1|p2|spectator`: Switch viewer perspective in Duel mode.
- `reveal` / `r`: Post-match commitment verification & full trajectory reveal.
- `h` / `hint` / `[Hint]` / `?`: Hint for −25 live score, no tick/turn spent (taped as canonical `h`).
- `undo` / `[Undo]` / `back`: Undo the last taped command (works after game over / reveal; no-op on an empty tape).
- `next` / `[Next]` / `continue`: After game over, start the next seed, harder after a win (no-op mid-game).
- `reset` / `restart` / `[Reset]`: Restart on current seed, preserving mode and difficulty.

## Platforms and build

Declared in `app.toml` (`id = "sonar-hunt"`, `name = "Sonar Hunt"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/sonar-hunt`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sonar-hunt-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["players"]`
- **Host capability subscription (`wants`):** `game/Game.roc` returns `{"v":1,"subscribe":["players"],"requests":[]}` unconditionally, matching the `players` permission.

`game/Game.roc` includes 39 inline `expect` tests, and `test-web.mjs` provides the browser adapter smoke test. From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
