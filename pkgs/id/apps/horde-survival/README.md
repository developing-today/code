# Horde Survival

Stay alive for 480 beats while monsters pour into a 24 by 12 arena. Lowercase `w`, `a`, `s`, and `d` set the way you walk (`@`), one cell a beat, and `x` stops. Bats (`b`) come in from the edges from the start; zombies (`z`, 3 hit points) join at beat 120 and brutes (`B`, 6) at beat 300. Every monster walks straight at you, and one that reaches you bites for 1 hit point. You start with 10.

You never attack by hand. The wand hits the nearest monster within six steps, faster and harder as it levels. The whip hits everything next to you every third beat, and garlic stings everything within its level in steps every second beat. Slain monsters leave gems (`*`) worth 1, 2 or 3; gems within the magnet's reach roll toward you. Each level takes five times your level in gems. A level up pauses the game and offers three upgrades: a weapon level (up to 5), a heart (3 more hit points, healed) or a stronger magnet. Keys `1`, `2`, and `3` pick one.

Monsters come faster every 80 beats and in bigger groups every 160. Spawns, monster kinds and the upgrade offers all come from one stream seeded by `seed % 90`, so the same seed and keys always replay the same run.

## Controls, Clock, and Input Caps

Inputs are matched as exact lowercase strings:

- `w`, `a`, `s`, `d` — set walk direction (starts the beat clock on first input).
- `x` — stop moving (also starts the beat clock on first input).
- `1`, `2`, `3` — pick an offered level-up upgrade while paused.
- `tick` (or host `time.tick` beat) — advance one beat; `ERROR` (no state change) before the first input (`path == ""`) and while an upgrade offer is open.
- `p` / `pause` — toggle pause (tape parity); while paused only `p`/`reset`/`help` act.
- `help` — `NOTICE:` summary, no state change. Uppercase `W/A/S/D/X/P`, arrows, direction words and space also map onto the tape keys.
- `reset` — restart the current seed (`init(m.seed)`), preserving setup. `next` — only once `phase` is `"won"`/`"lost"`, starts seed+1.
- Invalid input (unknown command, `1`–`3` with no/short offer, walking/pausing/ticking during an upgrade offer, acting while paused or after the run ends, `next` mid-run, tick before starting) shows `ERROR: …` with zero game-state/path change; valid moves/picks show `NOTICE: …`. The view carries a `GOAL:`/`DANGER:` escalation line (spawn rate, foe kinds), score + S–F grade, `YOU WIN`/`GAME OVER` banners, and a state-aware verbatim `Buttons: [w] [a] [s] [d] [x] [p] [reset] [help]` row (offer: `[1] [2] [3] …`, paused: `[p] …`, terminal: `[next] [reset] [help]`) whose labels are exactly the typed commands.
- `records` (`roc-stdio` wrapper only, `stdio/main.roc`) — display `Game.program.records` JSON instead of the arena view.

Using all `max_path = 3000` recorded inputs (beats included) ends an in-progress run as `"lost"` (`"Out of moves."`).

## Records, Wants, and Snapshots

- **`wants`**: Conditional 250 ms beat subscription via `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and List.len(m.offer) == 0 and !(paused(m)), 250)` (`time.tick:250` only while active, unpaused, and not on an upgrade offer).
- **`records`**: Emits JSON with `seat` (`1`), `humans` (`1`), `cpu` (`false`), `score`/`p1` (`kills * 10 + beat`, plus `500 + hp * 20` on a win), `grade` (S/A/B/C/D/F by score: 5500/4500/3500/2500/1500), `beat`, `hp`, `max_hp`, `level`, `xp`, `kills`, `wand`, `whip`, `garlic`, `magnet`, `offer`, `phase`, `board`, and `app_result` (`app_id: "horde-survival"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`).
- **`snapshot` / `restore`**: Encodes `HS1<seed+10:2><path>` (`5..=3005` bytes, `seed` `0..=89` stored as `10..=99`, `.` per beat). `restore` replays the input tape and requires exact canonical equality with `snapshot`, falling back to `init(0)` on any invalid save.

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `horde-survival` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/horde-survival`, `wasm_bundle = "web/horde-survival-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio"]` (`default_surface = "text"`, `line_mode = true`, `layout` delegates directly to `view`).
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["time.tick"]`.

Build and verification commands (from `pkgs/id/`):

- `roc test apps/horde-survival/game/main.roc` — runs the 24 inline `expect` tests in `game/Game.roc`.
- `apps/horde-survival/program/build.sh` — builds the `roc-world` target.
- `apps/horde-survival/web/build.sh` — builds `web/horde-survival-web.wasm`.
- `apps/horde-survival/stdio/build.sh` — builds the `roc-stdio` binary.
- `node apps/horde-survival/test-web.mjs` — runs the browser WASM check.
