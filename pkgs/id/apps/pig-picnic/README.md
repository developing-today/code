# Pig Picnic

A multi-round risk-reward dice game with hot-streak bonuses, combo hazards, exact target milestones, Golden Acorn shields, a turn-by-turn history ledger, and three selectable AI rival personalities. Play local 2-player hotseat or challenge `Cautious`, `Greedy`, or `Adaptive` AI.

## Rules & Scoring

Matches are **best of 3 rounds** with escalating targets:

- **Round 1:** Target `30` (36-roll cap)
- **Round 2:** Target `35` (36-roll cap)
- **Round 3:** Target `40` (36-roll cap)

The loser of each round leads the next round for comeback tension. If a round reaches 36 rolls without a winner, the higher round score takes it (equal scores draw the round). If rounds are tied after Round 3, total match score plus **+2 per leftover Golden Acorn** breaks the tie.

### Hot-Streak Bonuses

Consecutive safe rolls in a single turn build a streak bonus added directly to your active basket:

- Streaks 1–2: `+0` (calm / warm)
- Streak 3: `+2` per roll (**HOT**)
- Streak 4: `+3` per roll (**BLAZING**)
- Streak 5+: `+4` per roll (**FEAST**)

### Hazards & Live Odds

Every roll shows your exact hazard percentage (`16%`, `33%`, or `50%`):

- **Hungry Pig (`1`):** Full bust — lose 100% of your basket and streak, and pass the turn.
- **Ant Raid (double `2`s in one turn):** Combo hazard — lose half your basket (keep `basket / 2`), reset streak, and pass the turn.
- **Wasp Buzz (`3` while on streak `4+`):** Fatigue hazard — lose half your basket (keep `basket / 2`), reset streak, and pass the turn.

### Bonuses & Golden Acorns

- **Picnic Basket Bonus:** Packing a basket of `12` or more treats earns **`+3` bonus points**.
- **Exact Milestones (`10` and `20`):** Packing so your pre-bonus score lands **exactly** on `10` or `20` grants **`+3` points and `+1` Golden Acorn**.
- **Exact Target Finish:** Landing **exactly** on the round target (`30`, `35`, or `40`) grants **`+5` match score and `+1` Golden Acorn**.
- **Picnic Jackpot (double `6`s):** Adds **`+4` treats** to your basket and **`+1` Golden Acorn** immediately.
- **Golden Acorn Shield (`a`):** Both players start each match with `1` Golden Acorn (carried across rounds). Spend `1` acorn on your turn while holding a nonempty basket to deflect the next hazard (`1`, Ant Raid, or Wasp Buzz), keeping your basket and streak intact.

## Commands

The view shows the goal, live `SCORE`, round/match banners, a `Next:` hint (with a hazard `WARNING` when odds reach 33%+), and an on-screen button row:

```text
[Roll X] [Pack Z] [Shield A] [Next N] [Reset]
[Hotseat H] [Cautious C] [Greedy G] [Adaptive D]
```

Case-insensitive; invalid commands are ignored without changing state. Word and arrow aliases normalize to the canonical tape letters before recording, so text-box, terminal, and button input all produce identical `P2` saves:

- `x` / `roll` / `right` / `ArrowRight` / `>` / space — Roll the picnic die (also starts the next round between rounds, or a rematch after the match)
- `z` / `pack` / `bank` / `up` / `ArrowUp` / `^` — Pack a nonempty basket, claim bonuses/milestones, and pass the turn
- `a` / `shield` / `acorn` / `left` / `ArrowLeft` / `<` — Spend `1` Golden Acorn to arm **Acorn Shield** for the current turn
- `n` / `next` / `continue` / `down` / `ArrowDown` / `v` — Start the next round when `round_over`; after the match, start a rematch with the same seed/rival
- `h` / `hotseat` / `2p` — Set rival mode to **Hotseat 2P** (default)
- `c` / `cautious` — Set rival mode to **Cautious AI** (banks early at 10+, respects milestones, shields high hazards)
- `g` / `greedy` — Set rival mode to **Greedy AI** (chases hot streaks to 20+, shields monster baskets)
- `d` / `adaptive` — Set rival mode to **Adaptive AI** (reads score deficit, round pressure, milestones, and hazard odds)
- `reset` / `restart` / `again` / `rematch` / `new` — Restart the match with the same seed and selected rival mode

Solo play: pick `Cautious`, `Greedy`, or `Adaptive` at the start (the opening hint reminds you) and P2 plays itself. Rival mode can also be switched between rounds or after the match, before pressing `Next`. Switching to an AI rival while it is P2's turn immediately executes the AI's turn deterministically.

## Seed-Zero 2-Round Route

Send `xxxxzxxxzxnxxxxxzxxxzxxxzxxzxzx` one character at a time:

| Round   | Player | Keys    | Outcome                                                                                       |
| ------- | ------ | ------- | --------------------------------------------------------------------------------------------- |
| R1 (30) | P1     | `xxxxz` | Rolls 2, 5, 3 (+2 HOT), 5 (+3 BLAZING) = 20; pack +3 Basket +3 exact M20 (+1 Acorn) -> **26** |
| R1 (30) | P2     | `xxxz`  | Rolls 5, 2, 6 (+2 HOT) = 15; pack +3 Basket -> **18**                                         |
| R1 (30) | P1     | `x`     | Rolls 4 -> **30 EXACT** (+5 match, +1 Acorn). P1 wins R1 (30–18)                              |
| R2 (35) | —      | `n`     | Starts Round 2 (target 35, P2 leads)                                                          |
| R2 (35) | P2     | `x`     | Rolls 1 -> Pig bust                                                                           |
| R2 (35) | P1     | `xxxxz` | Rolls 2, 5, 4 (+2), 3 (+3) = 19; pack +3 Basket -> **22**                                     |
| R2 (35) | P2     | `x`     | Rolls 1 -> Pig bust                                                                           |
| R2 (35) | P1     | `xxz`   | Rolls 3, 2 = 5 -> **27**                                                                      |
| R2 (35) | P2     | `x`     | Rolls 1 -> Pig bust                                                                           |
| R2 (35) | P1     | `x`     | Rolls 1 -> Pig bust                                                                           |
| R2 (35) | P2     | `xz`    | Rolls 6 -> **6**                                                                              |
| R2 (35) | P1     | `xxz`   | Rolls 3, 2 = 5 -> **32**                                                                      |
| R2 (35) | P2     | `xz`    | Rolls 3 -> **9**                                                                              |
| R2 (35) | P1     | `x`     | Rolls 4 -> **36** (target reached). P1 wins R2 and match **2–0** on roll 23                   |

For a quick Hungry Pig bust, start at seed `2453` and press `x` twice. To see **Acorn Shield** deflect that exact Pig, start at seed `2453` and send `xax`.

## Strategy Notes

- **Aim for exact `10` and `20`:** Packing early for an exact milestone gives `+3` immediate points plus an Acorn worth either a full hazard save or `+2` tiebreak points.
- **Watch streak `4` and double `2`s:** Rolling a `2` doubles hazard odds to `33%` (Ant Raid); hitting streak `4` unlocks **BLAZING (+3/roll)** but adds Wasp Buzz (`3`), pushing odds to `33%` (or `50%` combined).
- **Spend Acorn Shields offensively:** Arming a shield at `basket >= 12` lets you safely push past `33–50%` hazard odds to chase a `FEAST (+4/roll)` streak or double-six jackpot.
- **Exploit rival styles:** `Cautious AI` leaves windows open for comebacks; `Greedy AI` gives up big busted baskets; `Adaptive AI` switches gears when ahead or facing match point.

## Portability & Saves

Seed values repeat every `6,000` starting states using a deterministic full-period LCG (`(61 * rng + 1723) % 6000`). `layout` adapts the ledger height automatically (`4` lines compact, `8` lines when terminal height >= `22`).

Saves use the strict versioned `P2` format: `P2<seed+1000: 4 digits><canonical path>` (up to `246` bytes). Word/arrow aliases are normalized to canonical letters before recording, so existing `P2` saves restore unchanged. `restore` validates the `P2` header, strict 4-digit seed range, and exact replay match against the saved text, falling back to `init(0)` on any legacy, malformed, or tampered save.

## Platforms, Manifest, and Build

Declared in `app.toml` (`id = "pig-picnic"`, `version = "0.1.0"`, `[program]` `kind = "roc-world"` from `program/`, `[interfaces.web]` `mode = "adapter"` at route `/pig-picnic`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/pig-picnic-web.wasm"`, `purity = "pure"`, `permissions = []`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (the five line-mode gateway targets share the `roc-world` program via `line_mode = true`).
- **Host capability subscription (`wants`):** `game/Game.roc` returns `{"v":1,"subscribe":[],"requests":[]}` (no host subscriptions or requests).

| Platform       | Entrypoint         | Build script            |
| -------------- | ------------------ | ----------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   |

All three build scripts delegate to `../../scripts/build-midway.sh`. Run unit tests from this app's directory with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
