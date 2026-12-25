# Ohm, LED and Divider (ohms-led-divider)

An Ohm's law, LED resistor and voltage-divider calculator targeting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh` (#26013).

The app is pure and exact. Every quantity is a Roc `Dec`, so 5 V across 150 ohm is 33.333333333333333333 mA, not a float near it. Results are shown with a metric prefix and rounded half up to three decimals.

## Manifest and protocol contract

From `app.toml` and `core/App.roc`:

- **App ID / Name / Route**: `ohms-led-divider` / `Ohm, LED and Divider` / `/ohms-led-divider`
- **Mode & Surface**: `mode = "adapter"`, `default_surface = "semantic"`, `line_mode = true`
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web bundle**: `web/ohms-led-divider-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`
- **Wants**: `wants = |_model| "{}"` (no host capabilities requested)
- **Limits**: `max_saved = 50`, `max_journal = 200`, `max_value = 1000000000.0` (`10^9`)

## Commands

| Command                                   | Effect                                                                       |
| ----------------------------------------- | ---------------------------------------------------------------------------- |
| `ohm` with any two of `v=` `i=` `r=` `p=` | Work out the other two of voltage, current, resistance and power             |
| `led supply= vf= i= [count=]`             | Size the series resistor for one or more LEDs in series                      |
| `divider vin= r1= r2= [load=]`            | A divider's output, with an optional load across `r2`; `div` is short for it |
| `save`                                    | Keep the current result in the saved list (50 at most)                       |
| `clear`                                   | Forget the current result (`last_msg = "CLEARED"`, keeping saved entries)    |
| `challenge` / `restart`                   | Start (or restart) a Circuit Bench run at the current level                  |
| `answer <ohms>`                           | Answer the bench round; a bare number (e.g. `150`, `10k`) also answers       |
| `hint`                                    | Bench hint: the formula and a narrowed range, for 30 points, once per round  |
| `next`                                    | After a win or loss, start a harder run (more rounds, tighter tolerance)     |
| `help`, `quit`                            | Show the commands, or end the session (`BYE ...`); `quit`/`exit` in a run exits the bench first |

Values take an optional metric prefix (`u`, `m`, `k` or `K`, `M`) and unit (`V`, `A`, `W`, `ohm`, `ohms`, in either case): `20mA`, `10k`, `2.2kohm` and `5V` all read.

The LED result names the smallest common resistor rating (1/8 W to 10 W) that is at least twice the power the resistor burns.

## Examples

```text
led supply=5 vf=2 i=20mA      -> R=150 ohm P=60 mW rating=0.125 W
divider vin=9 r1=10k r2=10k   -> Vout=4.5 V I=450 uA
ohm v=5 i=0.02                -> V=5 V I=20 mA R=250 ohm P=100 mW
```

A refused command changes nothing and says why, for example `ERROR: ohm needs exactly two of v= i= r= p=, got 1`, `ERROR: the LEDs drop 4 V, which leaves nothing for a resistor on 3 V`, `ERROR: nothing_to_save` (when saving with no current result) or `ERROR: saved_list_full 50` (when the saved list already has 50 entries).

## Circuit Bench challenge mode

`challenge` starts an arcade run alongside the calculator (which keeps working during a run — handy for checking your maths). Each round asks for a resistor value: LED rounds give supply, forward voltage and current and want the series resistor; every third round is a divider round giving `vin`, `r1` and a wanted `Vout` and asking for `r2`. Answer with `answer <ohms>` or a bare number such as `150` or `10k`, within the round's tolerance (±10% at level 1, tightening by level and in the later rounds).

You get 3 tries per round — a wrong answer says too high or too low, and running out of tries costs one of 3 lives and resets the tries on the same round. Correct answers score 100 points plus bonuses for tries left, streak and level; `hint` costs 30 points (once per round) and narrows the range. Clear all rounds (5 at level 1, one more per level up to 10) to win with a grade of S/A/B/C by points per round; lose all 3 lives and the run ends at grade C. `next` after a win or loss starts a harder run, `challenge` restarts the current level, and `quit`/`exit` during a run returns to the calculator (a further `quit` ends the session as before). The view shows level, round, score, lives, streak and tries, a `DANGER` warning on the last life or last try, and a `[Challenge] [Hint] [Next] [Help]` button row. Rounds are dealt deterministically from a seed in the state, so a run replays identically from a snapshot.

## Records and saves

`records` emits JSON with keys `app_id` (`"ohms-led-divider"`), `input`, `result`, `saved` (array of `{ input, result }` objects), `journal` (string array capped at `200`), `steps`, `last_msg`, and the Circuit Bench fields `game_on`, `game_over`, `game_won`, `game_level`, `game_round`, `game_score`, `game_lives`, `game_tries`, `game_streak`, `game_seed`, `game_hint` (flags are `0`/`1`).

`snapshot` emits JSON with keys `v` (`"OHMS1"`), `input`, `saved` (array of input strings only, never results), `journal`, `steps`, `last_msg`, and the same additive `game_*` fields.

`restore` requires valid JSON with `v == "OHMS1"`, `saved` length `<= 50`, and every `input` and `saved` entry recomputing cleanly via `compute(Line.parse_line(...))`. It trims `journal` to the last `200` entries and falls back to `init(0)` on any failure. Legacy snapshots without the `game_*` fields restore with the bench off at level 1; present fields are clamped to a playable run.

## Manifest & Platforms

Declared in `app.toml` (`id = "ohms-led-divider"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/ohms-led-divider`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ohms-led-divider-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 57 `expect` checks)

## Build and test

From `pkgs/id`, inside `nix develop` (`core/App.roc` contains 57 `expect` tests):

```sh
roc test apps/ohms-led-divider/core/main.roc
bash apps/ohms-led-divider/program/build.sh
bash apps/ohms-led-divider/web/build.sh
bash apps/ohms-led-divider/stdio/build.sh
```

The `program/`, `web/` and `stdio/` adapters each wrap `core/App.roc` and produce `program/ohms-led-divider.wasm`, `web/ohms-led-divider-web.wasm` and `stdio/ohms-led-divider-stdio`.
