# Sonar Hunt (`sonar-hunt`)

Dual-mode hidden-submarine hunt & 2-player LAN/hosted Ping Duel built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26106`).

## Features

- **`12×10` Seeded Ocean with Thermal Ridges (`^`):** 10–14 seamounts block submarine movement and add `+1` sonar attenuation (`[THERMAL]`) when intervening between ping source and target.
- **Solo Hunt (Default Mode — `#26106`):** Hidden enemy submarine follows a pure deterministic patrol `sub_pos(seed, tick)`. Issue active sonar pings (`x` / `ping A1..L10`) for `DIRECT`/`HOT`/`WARM`/`COOL`/`COLD` range bands, listen on passive hydrophone (`z` / `listen`) for quadrant bearings, and drop limited depth charges (`f` / `drop A1..L10`, direct=2 dmg sink, splash=1 dmg). Difficulty is real: diff 1 = 16 charges / 28 turns, diff 2 = 14 / 24, diff 3 = 12 / 20.
- **2-Player LAN/Hosted Ping Duel (`u` / `mode duel` / 2nd `players` join):** Two 3-HP submarines (`p1`, `p2`, 8 torpedoes — rival carries 6/8/10 by difficulty — 2 decoys) with `players` seat binding and automatic deterministic Tactical AI takeover for open seats. Active pinging exposes only your 3×3 ping **sector** (its centre cell) to your rival, never your exact cell; decoys fool enemy pings. Once seats are bound, only a seat's own participant may switch the viewer to that seat (`as p1|p2`); spectator is always open, and hotseat/AI games with no bound seats may switch freely.
- **Zero-Leak Hidden-Info Projection & Commitment Reveal:** Uses `Viewer` and `HiddenView.own_only` (`as p1|p2|spectator`) with initial salted commitment hashes (`commit_p1`, `commit_p2`). No opponent coordinates or commitment salts leak in `view`, `records`, or `stdio` prior to post-match `reveal`; the SH2 state hash no longer includes hidden sub coordinates, so it cannot be brute-forced for positions. (The seed itself is public for reproducibility, and the patrol/duel setup are deterministic functions of it — treat the seed/snapshot as host-side state in a hosted match.)
- **Arcade Loop:** The view shows a `GOAL:` line, a `DANGER:` warning when charges/turns/hull run low, live `SCORE` + `GRADE` (S–F on a finished round, `-` mid-hunt), and `SEED`/`DIFF` in the header; `score`/`live_score`/`hints`/`undos`/`grade` are in `records`. A state-aware verbatim button row (`Buttons: [w] [a] [s] [d] [x] [f] [z] [hint] …`, terminal: `[next] [reset] [reveal]`) lists only commands valid right now, each working exactly as typed. `hint` is capped at 3 per hunt and costs 25 score as real debt deducted from the final score (never free at score 0); it spends no tick/turn (Solo: bearing + echo band from the cursor; Duel: public-state tactical advice only, never rival coordinates). `undo` is capped at 3, costs 25 each (taped penalty marker, so it survives snapshot/restore and cannot be forged away), rolls back the derived Tactical AI reply, and is refused after a finished round or when the last action was a hint (no refunds). `next` after a terminal phase starts a fresh seed (`seed + 1`), one difficulty harder (cap 3) after a win, one easier (floor 1) after a loss, same after a draw, preserving mode/seats/viewer. `reset` preserves mode/difficulty/seats/viewer; once play has happened it advances to a fresh seed so a memorised/hinted/revealed sub cannot be farmed for a clean score (a pristine setup reset stays on the same seed).
- **Persistence & Replay:** `id.run/v1` + `app_result` + `RunGraph`, `persistence_hint` (`"auto_saved"` solo / `"pinned_permanent"` duel), and verified `< 2048` B `SH2|...` snapshots. Legacy `SH1|...` snapshots still verify via the legacy hash on restore (default-difficulty solo replays unchanged; legacy non-default-difficulty or duel snapshots whose replay depended on the old exact ping-flash may fail closed to `init(0)`).

## Controls

Commands are case-insensitive, surrounding/inner whitespace is collapsed, and every invalid, locked, out-of-turn, or unknown input gets an explanatory notice and spends no turn. `help` lists commands in-game.

- `w`/`a`/`s`/`d` (or `move n|w|s|e`, `up`/`down`/`left`/`right`, `north`/`south`/`west`/`east`, `↑`/`↓`/`←`/`→`, `[w]`/`[a]`/`[s]`/`[d]`): Move sonar cursor (Solo, free) or steer submarine (Duel, spends the turn; ridges/edges refuse with a notice). All aliases canonicalise to the same taped token, so snapshot replay of any spelling stays valid.
- `x` / `[x]` (or `ping [A1..L10]` in Solo, `sonar`): Active sonar ping. In Duel a ping always originates from your own sub and exposes its sector; `ping <coord>` there is refused with an explanation.
- `f` / `[f]` (or `drop [A1..L10]` / `fire [A1..L10]` / `charge` / `torpedo`): Drop depth charge (Solo) or fire torpedo (Duel).
- `z` / `[z]` (or `listen` / `decoy` / `hydrophone`): Passive hydrophone bearing (Solo) or deploy acoustic decoy (Duel).
- `u` / `[u]` (or `mode solo|duel`): Toggle Solo Hunt vs 2P Ping Duel before play starts (locked afterwards, with a notice).
- `v` / `[v]` (or `difficulty 1|2|3`): Cycle/set difficulty before play starts.
- `as p1|p2|spectator`: Switch viewer perspective in Duel mode (seat-gated once seats are bound).
- `reveal` / `[reveal]` / `r`: Post-match commitment verification & full trajectory reveal (refused mid-match, with a notice).
- `h` / `hint` / `[hint]` / `?`: Hint, max 3 per hunt, −25 score debt, no tick/turn spent (taped as canonical `h`).
- `undo` / `[undo]` / `back`: Undo the last taped command, max 3 per hunt, −25 score each; refused after a finished round or to refund a hint.
- `next` / `[next]` / `continue`: After game over, start the next seed — harder after a win, easier after a loss — preserving mode/seats/viewer (explains itself mid-game).
- `reset` / `restart` / `[reset]`: Restart preserving mode/difficulty/seats/viewer; fresh seed once play has happened.

## Local replay

Start the game with the unsigned seed `18446744073709551615` (`18446744073709551615n` in JavaScript) for the seed-zero opening driven by participant commands. This preset requests no subscriptions and ignores host events. The game keeps this preset across resets, rematches and save restores. Seed zero itself retains the ordinary subscriptions.

Try `x` then `d` to ping and move. Changing difficulty, choosing duel mode and undoing a command keep the preset. Local saves use `SHL|` and include the preset in the checksum. Ordinary saves keep `SH2|`.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/sonar-hunt/app.toml` and verified against `game/Game.roc` and the host adapters (conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "sonar-hunt"`, `name = "Sonar Hunt"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/sonar-hunt"`), `wasm_bundle = "web/sonar-hunt-web.wasm"`.
- **Supported Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`).
- **Purity and permissions** — `purity = "impure"` and `permissions = ["players"]` match the default subscription in `game/Game.roc`.
- **Adapter Bindings & Build Scripts:** `program/main.roc` and `web/main.roc` export `program = Game.program`; `stdio/main.roc` wraps `Game.program` with `Inspect.stdio_full(Game.program, "sonar-hunt")`, and `program/build.sh`, `web/build.sh`, and `stdio/build.sh` all delegate to `pkgs/id/scripts/build-midway.sh`.

`game/Game.roc` includes inline `expect` tests, and `test-web.mjs` provides the browser adapter smoke test. Note: if `test-web.mjs` contains a JS port of game logic (rather than only driving the wasm adapter), it will diverge from the behavior above and needs a follow-up sync — it was not edited in this pass. Build and test commands (from repository root):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/sonar-hunt/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/sonar-hunt/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/sonar-hunt/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/sonar-hunt/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/sonar-hunt/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/sonar-hunt/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/sonar-hunt/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sonar-hunt/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sonar-hunt/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app sonar-hunt
```

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "sonar-hunt"`, `name = "Sonar Hunt"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/sonar-hunt"`.
- **Platforms & purity:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sonar-hunt-web.wasm"`, `purity = "impure"`, `permissions = ["players"]`.
- **Source anchors:** `Game.program` (`game/Game.roc:76-86`), `wants` emitting `subscribe: ["players"]` (or `[]` when `m.local_only`, `1454-1460`), `layout` (`1606-1607`), `records` (`1674-1675`), `snapshot` (`1767-1768`), `restore` (`1934-1935`), and `50` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app sonar-hunt` alongside the `roc check` and `roc test` commands above.
