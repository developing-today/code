# Summit Dice

**GOAL:** peak three of the six trails (three steps each) within the pitch limit — 12 pitches at level 1 — before a fall or nightfall, while racing an AI rival up the mountain and outscoring it. You have ten stamina and two starting ropes (up to four). Every pitch rolls a pair of dice showing which trails you can climb, while seeded weather fronts shift slip and avalanche risk across three alpine routes. Reaching three peaks is a **win** (`YOU WIN`); falling or running out of pitches at nightfall is a **loss** (`YOU LOSE`), with the points verdict (`VICTORY`, `TIE`, or `RIVAL LED`) shown alongside either way.

## Play

The view declares the controls verbatim:

```
Buttons: [Left] [Right] [Rope] [Camp] [Sheltered] [Glacier] [Ridge] [Hint] [Rematch] [Next]
```

Button labels, the text box, and the terminal all drive the same commands. Words are case-insensitive (and brackets/spaces are ignored), and they are normalised to the single-letter tape keys before anything is recorded, so `LEFT`, `[Left]`, and `a` are the same move and snapshots stay canonical. Unknown words are never split into letters — they get a notice and cost nothing.

- `Left` / `Right` (`a` / `d`, `<` / `>`) — take the left or right die to climb its trail. On doubles, either choice climbs two steps on that trail.
- `Rope` (`x`) — spend a rope on a split roll (two different dice) to climb both trails in one pitch. Ropes also act as anchors, cutting slip risk by 20%. With no ropes left, or on doubles, this is refused with a notice instead of silently doing nothing.
- `Camp` (`c`, `rest`) — **Base camp / rest**: spends one pitch, locks all current trail progress against avalanches and falls, restores stamina to `10`, clears `1` slip, and grants `+1` rope (max `4`) if you banked at least two new steps since your last camp.
- `Sheltered` / `Glacier` / `Ridge` (`1` / `2` / `3`) — switch routes before committing the next pitch (free action; changing your mind before climbing replaces the pending switch so saves stay compact). Re-selecting the current route gives a notice.
- `Hint` (`help`, `h`, `?`) — free advice from the visible state (exhaustion, slip danger, avalanche risk, doubles, near-peak trails, rope plays). It never peeks at future rolls, costs no pitch, and scores nothing, so it cannot be farmed.
- `Rematch` (`reset`, `restart`) — restart the same seed at the same level, preserving your setup.
- `Next` (`again`) — after a summit, fall, or nightfall, start the next mountain: seed + 1 and one level harder. Each level (up to 5) removes one pitch before nightfall (12 → 11 → 10 → 9 → 8). Pressing it mid-climb gives a notice instead of being ignored.

Every input gets feedback: an `Event:` line for what just happened, a `Notice:` line for refused or unknown commands, and `DANGER:` warnings for exhaustion, a second slip, Ridge-in-Blizzard avalanche risk, critical stamina, an incoming Blizzard front, and the last pitch before nightfall. After the expedition ends, further climb commands get an "expedition over" notice pointing at `[Next]` / `[Rematch]`.

## Forked Alpine Routes

| Key | Route         | Stamina        | Progress                    | Slip Risk (Clear / Gusty / Blizzard) | Special                                                               |
| --- | ------------- | -------------- | --------------------------- | ------------------------------------ | --------------------------------------------------------------------- |
| `1` | **Sheltered** | 1              | +1 step (+2 doubles)        | 0% / 0% / 0%                         | Safe lower traverse; immune to slips and avalanches                   |
| `2` | **Glacier**   | 1 (+1 on slip) | +1 step (+2 doubles)        | 0% / 20% / 40%                       | Every 2nd safe pitch that gains a step finds a gear cache (+1 rope, +2 pts) |
| `3` | **Ridge**     | 2              | +2 steps (+1 spill on rope) | 10% / 40% / 70%                      | +2 exposure pts per safe pitch that gains a step; Blizzard without rope risks avalanche |

Route bonuses and gear caches only pay out when the pitch actually gains a step — re-climbing an already-peaked trail spends the pitch for no progress and no bonus, so score cannot be farmed in place.

## Weather, Stamina & Falls

- Seeded weather (`Clear`, `Gusty`, `Blizzard`) rotates in 2-pitch fronts independently of the dice stream, with the next pitch's forecast shown in the HUD.
- Reaching `3` slips or attempting a climb at `0` stamina triggers a **fall** (`fallen`): uncamped progress reverts to your locked base camp checkpoint.
- Avalanches (on `Ridge` in `Blizzard` without a rope anchor) drop one uncamped step on every trail above its locked camp height and cost 1 extra stamina.
- Running out of pitches is `nightfall`. Both endings are losses; only `summited` (three peaks) wins.

## AI Rival Climber & Scoring

An AI rival climbs deterministically under the same weather front, choosing routes and base camps based on stamina and slip pressure. At `summited`, `nightfall`, or `fallen`, the view prints a side-by-side **score breakdown** (`Steps`, `Peaks ×5`, `Speed`, `Bonus`, `Camps`, `Lost`, and `TOTAL`) plus the win/lose banner and points verdict (`VICTORY`, `TIE`, or `RIVAL LED`), and prompts for `[Next]` (harder mountain) or `[Rematch]` (same seed and level).

Scoring:

- **1 pt** per step kept
- **5 pts** per peak (3 steps on one trail)
- **2 pts** per unused pitch when `summited`
- **+2 pts** per safe, progress-making `Ridge` climb and **+2 pts** per `Glacier` gear cache

## Seed-zero route

Send `xdxddddaa` one letter per input on the default `Sheltered` route. The result matches the classic oracle: `summited` with `12` steps, `3` peaks, `9` pitches, and `33` points (`M11000xdxddddaa`).

## Portability

This pure solo game (`id = "summit-dice"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`, 36 inline `expect` tests in `game/Game.roc`) runs on all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, web route `/summit-dice`, and `wasm_bundle = "web/summit-dice-web.wasm"`. Seeds repeat every 6,000 starting positions. The legacy `M1` save format stores the 4-digit offset seed and up to 24 action characters (at most 30 bytes total: one optional route switch plus one pitch action per pitch) and restores exactly as before. New state (level above 1, or a showing notice/hint) rides in an additive `~<level><notice>` suffix that only appears when needed, so level-1 notice-free snapshots stay byte-identical to the legacy format. Loading replays the choices and verifies the exact canonical encoding; invalid data resets to seed `0`.

## Build and test

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
