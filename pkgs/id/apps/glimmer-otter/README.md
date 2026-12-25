# Glimmer Otter

A turn-based tactical river-foraging puzzle-action game across three escalating river stages (**Mossy Creek**, **Whirlpool Bend**, and **Rapids Gorge**). Gather all three glimmer pearls (`*`) on each stage to unlock the den (`H`) while chaining shells (`s`) and berries (`b`) for combo multipliers, managing your seven-breath meter, diving under logs, bracing against currents and whirlpools, and hiding in kelp from patrolling predators.

## Controls

The HUD footer shows the core actions as a button row: `[W Up] [A Left] [S Down] [D Right] [X Brace] [Z Dive/Surface] [N Wait] [H Hint] [U Undo] [reset Restart]`, under a live goal/escalation line, score/best readout, and a warnings line (low air, nightfall approaching, expiring combo, locked den, and predators about to reach your tile).

- **W A S D** — walk on mossy banks or swim in water (one tile per stroke). Blocked strokes (boulder, or a log while surfaced) spend no step or breath, keep any brace, and explain themselves in the status line.
- **X** — brace for your next stroke (resists current push and whirlpool spin at +1 extra breath; blocked moves keep the brace).
- **Z** — dive or surface in water (costs 2 breath per stroke while submerged; dodges the Heron `G`, slips under log jams `=`, and avoids whirlpool spin; auto-surfaces on dry ground). You cannot dive on dry ground or surface directly beneath a log jam — attempting either explains why.
- **N** — wait/next: spend a stroke in place so patrols shift. Costs breath like a swim stroke in water (free and refilling on dry bank), decays the combo, consumes any brace, and still faces predators and nightfall — waiting in kelp `K` or on a bank is the safe way to let a patrol pass.
- **H** — hint: a free compass bearing toward the nearest remaining pearl (or the den `H` once all pearls are gathered), with low-air, diving/kelp, and predator cautions. Costs no step, breath, or combo time; also works after victory/defeat.
- **U** — undo the last taped stroke by replaying the tape minus one byte from the run start, restoring the exact prior state — including across stage clears, deaths, and game over (redoing the stroke reproduces the undone state exactly). Empty tape is a no-op, and a `reset` cannot itself be undone.
- **`reset`** — restart the run from Stage 1 at the same seed while keeping your **Best** score.
- **Aliases** — Arrow keys, `north`/`south`/`east`/`west`, uppercase WASD/X/Z/N/H/U, `brace`, `dive`/`surface`, `next`/`wait`/`pass`, `hint`/`help`, `undo`/`back`, and `restart`/`new` all work. Aliases canonicalize before dispatch, so the tape (and every snapshot) only ever stores `wasd`/`x`/`z`/`n`/`h`; undo and reset are actions, never tape bytes.

## Legend

| Glyph                       | Meaning                                                                                                               |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `O` / `@` / `D` / `C` / `X` | Otter: on bank / swimming / diving / hidden in kelp / defeated                                                        |
| `#`                         | Boulder wall (impassable)                                                                                             |
| `.`                         | Mossy bank (refills breath to 7/7, auto-surfaces, safe from predators)                                                |
| `~`                         | Calm water (1 breath/stroke on surface, 2 diving)                                                                     |
| `>` `<` `^` `v`             | Flowing river current (pushes 1 extra tile on entry unless braced)                                                    |
| `K`                         | Kelp bed (hides otter from **both** Heron `G` and Pike `P`)                                                           |
| `=`                         | Fallen log jam (blocks surface swimming; dive `Z` to slip underneath)                                                 |
| `%`                         | Whirlpool (unbraced surface spins 1 tile clockwise +2 breath; braced resists +1 breath; diving avoids spin +1 breath) |
| `G`                         | Great Blue Heron patrol (dodged by diving `Z`, kelp `K`, or dry bank `.`)                                             |
| `P`                         | River Pike patrol (strikes swimming **and** diving otters; dodged only by kelp `K` or dry bank `.`)                   |
| `*`                         | Glimmer pearl (200 base pts; collect all 3 to open den `H`)                                                           |
| `s`                         | River shell (100 base pts; builds combo chain)                                                                        |
| `b`                         | Wild berry (75 base pts, restores +2 breath up to 7/7)                                                                |
| `H`                         | River den / stage exit                                                                                                |

## Scoring, Combos & Stages

- **Combo chains:** Each pickup (`*`, `s`, `b`) increments your multiplier (up to **x5**) and refreshes a 7-step combo window. Switching item types mid-chain awards a **+50 diversity bonus**. Pickups resolve before the out-of-air check, so a berry reached on your last breath still restores +2 air instead of drowning you on its tile.
- **Lives:** Start with 3 hearts (`♥3/3`). Running out of air or getting caught by a predator costs 1 heart and respawns you at the stage's starting bank with full breath (breaking your combo). Losing all 3 hearts or hitting nightfall ends the run — reaching the den on the final stroke beats nightfall, and `U` undo can take back even the fatal stroke.
- **Stage progression & Par bonus:**
  1. **Mossy Creek** — Par `28`, limit `72` steps (currents, kelp, heron, log jam).
  2. **Whirlpool Bend** — Par `34`, limit `88` steps (adds whirlpools and pike patrol).
  3. **Rapids Gorge** — Par `56`, limit `96` steps (NW den behind log jam, twin whirlpools, dual patrols).
- Clearing a stage awards `+100` plus remaining `air * 15` and a par bonus (`150 + (par - steps) * 10` when `steps <= par`). Clearing Stage 3 adds `lives * 100`.
- **Seeds & saves:** The seed deterministically shifts predator patrol phases (`seed % 4`). Snapshots use the canonical versioned format `GO2:<seed>:<start_best>:<tape>` (up to 20,000 bytes), validated by full replay on restore. The format is unchanged: legacy `GO2` saves (tape bytes `wasd`/`x`/`z` only) restore identically, including the full verified 3-stage run below; new canonical bytes `n` (wait) and `h` (hint) extend the tape alphabet, and blocked-stroke attempts are now taped so their warnings replay exactly.
- **Records:** `records` reports live JSON — stage/name/count, pearls/total, air/max, lives/max, combo and combo timer, braced/diving, score, best, total and per-stage steps, steps left before nightfall, par, and the goal — alongside the `app_result` completion summary.

## Verified Seed-0 Playthrough (Par on All 3 Stages)

```text
Stage 1 (Mossy Creek, 24 steps):    dddswddaawwawaddddwdddzdd
Stage 2 (Whirlpool Bend, 29 steps): wwdddddssddsssdssdwwwawwdwzddd
Stage 3 (Rapids Gorge, 50 steps):   ssssddddwaaawwddddwddsdwddwwxsssaasxaawaawwaaxaadwzaaa
```

## Platforms and verification

`app.toml` declares `route = "/glimmer-otter"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/glimmer-otter-web.wasm"`, `purity = "pure"`, and `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"` and contains 78 `expect` checks).

From this app's directory inside the pinned `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Lane TH: `again`/`rematch` after victory or defeat starts a fresh run at seed+1 keeping Best (end screen shows `[again Next run]`); mid-run it is a tape-safe no-op.
