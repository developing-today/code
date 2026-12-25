# Summit Dice

Reach three peaks before nightfall while racing an AI rival up the mountain. Each of six numbered trails needs three steps. You have twelve pitches, ten stamina, and two starting ropes (up to four). Every pitch rolls a pair of dice showing which trails you can climb, while seeded weather fronts shift slip and avalanche risk across three alpine routes.

## Play

- `a` / `d` — take the left or right die to climb its trail. On doubles, either choice climbs two steps on that trail.
- `x` — spend a rope on a split roll (two different dice) to climb both trails in one pitch. Ropes also act as anchors, cutting slip risk by 20%.
- `c` — **Base camp / rest**: spends one pitch, locks all current trail progress against avalanches and falls, restores stamina to `10`, clears `1` slip, and grants `+1` rope (max `4`) if you banked at least two new steps since your last camp.
- `1` / `2` / `3` — switch routes before committing the next pitch (free action; changing your mind before climbing replaces the pending switch so saves stay compact).
- `reset` — restart with the same seed.

## Forked Alpine Routes

| Key | Route         | Stamina        | Progress                    | Slip Risk (Clear / Gusty / Blizzard) | Special                                                               |
| --- | ------------- | -------------- | --------------------------- | ------------------------------------ | --------------------------------------------------------------------- |
| `1` | **Sheltered** | 1              | +1 step (+2 doubles)        | 0% / 0% / 0%                         | Safe lower traverse; immune to slips and avalanches                   |
| `2` | **Glacier**   | 1 (+1 on slip) | +1 step (+2 doubles)        | 0% / 20% / 40%                       | Every 2nd safe pitch finds a gear cache (+1 rope, +2 pts)             |
| `3` | **Ridge**     | 2              | +2 steps (+1 spill on rope) | 10% / 40% / 70%                      | +2 exposure pts per safe pitch; Blizzard without rope risks avalanche |

## Weather, Stamina & Falls

- Seeded weather (`Clear`, `Gusty`, `Blizzard`) rotates in 2-pitch fronts independently of the dice stream, with the next pitch's forecast shown in the HUD.
- Reaching `3` slips or attempting a climb at `0` stamina triggers a **fall** (`fallen`): uncamped progress reverts to your locked base camp checkpoint.
- Avalanches (on `Ridge` in `Blizzard` without a rope anchor) drop one uncamped step on every trail above its locked camp height and cost 1 extra stamina.

## AI Rival Climber & Scoring

An AI rival climbs deterministically under the same weather front, choosing routes and base camps based on stamina and slip pressure. At `summited`, `nightfall`, or `fallen`, the view prints a side-by-side **score breakdown** (`Steps`, `Peaks ×5`, `Speed`, `Bonus`, `Camps`, `Lost`, and `TOTAL`) plus verdict (`VICTORY`, `TIE`, or `RIVAL LED`).

Scoring:

- **1 pt** per step kept
- **5 pts** per peak (3 steps on one trail)
- **2 pts** per unused pitch when `summited`
- **+2 pts** per safe `Ridge` climb and **+2 pts** per `Glacier` gear cache

## Seed-zero route

Send `xdxddddaa` one letter per input on the default `Sheltered` route. The result matches the classic oracle: `summited` with `12` steps, `3` peaks, `9` pitches, and `33` points (`M11000xdxddddaa`).

## Portability

This pure solo game (`id = "summit-dice"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`, 30 inline `expect` tests in `game/Game.roc`) runs on all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, web route `/summit-dice`, and `wasm_bundle = "web/summit-dice-web.wasm"`. Seeds repeat every 6,000 starting positions. The `M1` save format stores the 4-digit offset seed and up to 24 action characters (at most 30 bytes total: one optional route switch plus one pitch action per pitch). Loading replays the choices and verifies the exact canonical encoding; invalid data resets to seed `0`.

## Build and test

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Word/button aliases (`left`, `right`, `rope`, `camp`, `sheltered`,
`glacier`, `ridge`) canonicalise to the tape keys; `next` starts the next
mountain after a result, the view declares a button row, and two slips
raise a DANGER warning.
