# Ohm, LED and Divider (ohms-led-divider)

An Ohm's law, LED resistor and voltage-divider calculator targeting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh` (#26013).

The app is pure and exact. Every quantity is a Roc `Dec`, so a third of a volt is 0.333333333333333333 V, not a float near it. Results are shown with a metric prefix and rounded half up to three decimals.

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

| Command                                   | Effect                                                                                                                            |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `ohm` with any two of `v=` `i=` `r=` `p=` | Work out the other two of voltage, current, resistance and power                                                                  |
| `led supply= vf= i= [count=]`             | Size the series resistor for one or more LEDs in series                                                                           |
| `divider vin= r1= r2= [load=]`            | A divider's output, with an optional load across `r2`; `div` is short for it                                                      |
| `save`                                    | Keep the current result in the saved list (50 at most)                                                                            |
| `clear`                                   | Forget the current result (`last_msg = "CLEARED"`, keeping saved entries; refuses when empty or during a run)                     |
| `challenge`                               | Start a Circuit Bench run, resume a paused one, or replay a finished level on fresh cases                                         |
| `restart`                                 | Restart an existing run fresh at the current level, on fresh cases (+10 debt if live/paused; refuses with no run)                 |
| `answer <ohms>`                           | Answer the bench round (exactly one value); a bare number also answers                                                            |
| `hint`                                    | Bench hint: the formula and the answer's magnitude, for 30 points once per round (unpaid part is capped debt; refused at the cap) |
| `next`                                    | After a win, start a harder run; after a loss, retry the same level on fresh cases                                                |
| `help`, `quit` / `exit`                   | Show the commands; `quit` pauses a live run, quits again to abandon it, leaves a finished run, or ends the session (`BYE ...`)    |

Values take an optional metric prefix (`u`, `m`, `k` or `K`, `M`) and unit (`V`, `A`, `W`, `ohm`, `ohms`, in either case): `15mA`, `6k`, `2.2kohm` and `5V` all read. Commands and parameter keys are case-insensitive (`OHM V=6 R=200` works); values are not (`15mA` differs from `15MA`). Extra words are refused rather than ignored: `quit now`, `hint now`, two answer values, an unknown key such as `ohm v=6 r=200 bogus=1`, or a duplicated key all error and change nothing, not even the step count.

The LED result names the smallest common resistor rating (1/8 W to 10 W) that is at least twice the power the resistor burns.

## Examples

Example values are deliberately not bench cases:

```text
led supply=6 vf=2.5 i=15mA    -> R=233.333 ohm P=52.5 mW rating=0.125 W
divider vin=8 r1=6k r2=3k     -> Vout=2.667 V I=888.889 uA
ohm v=6 r=200                 -> V=6 V I=30 mA R=200 ohm P=180 mW
```

A refused command changes nothing and says why, for example `ERROR: ohm needs exactly two of v= i= r= p=, got 1`, `ERROR: the LEDs drop 4 V, which leaves nothing for a resistor on 3 V`, `ERROR: nothing_to_save` (when saving with no current result) or `ERROR: saved_list_full 50` (when the saved list already has 50 entries).

## Circuit Bench challenge mode

`challenge` starts an arcade run. The calculator (`ohm`/`led`/`divider`), `save` and `clear` are locked while a run is live or paused, and the last result and saved entries are hidden in every view, so none of them can hand over the round's exact answer; they work again once the run is finished or abandoned. Each round asks for a resistor value: LED rounds give supply, forward voltage and current and want the series resistor; every third round is a divider round giving `vin`, `r1` and a wanted `Vout` and asking for `r2`. Answer with `answer <ohms>` or a bare number, within the round's tolerance (±10% at level 1, tightening every level — 7%, 5%, 3%, 2.5%, then 2% — and by a further point in the later rounds). Seed 0 deals the legacy set; other seeds are mixed so neighbouring seeds deal unrelated sets.

You get 3 tries per round — a wrong answer says too high or too low and counts as a miss at −25 off the round, even after running out of tries costs one of 3 lives and resets the tries, so burning lives cannot restore a perfect-round score. Correct answers score 100 points plus bonuses for tries left, streak and level, minus misses. `hint` costs 30 points once per round and gives the formula plus the answer's magnitude (tens/hundreds/thousands of ohms — deliberately not a symmetric range, which would average out to the exact value); if the score cannot cover the 30, the rest is debt deducted from cleared rounds. Debt is capped at 90, survives restart, abandoning and losing, and a hint the cap would make partly free is refused; restarting or abandoning a live/paused run adds 10 debt, so hint-then-reset and seed-shopping are not free. Clear all rounds (5 at level 1, one more per level up to 10) to win with an S/A/B/C/D/F grade by points per round (thresholds rise with the level bonus, and a sloppy win can grade F); lose all 3 lives and the run ends graded on the same scale but never above C, with a scoreless loss at F. `next` after a win starts a harder run, after a loss it retries the same level; either way the cases are fresh. `challenge` during a live run refuses (it never wipes one), `restart` with no run refuses, and replaying a finished level also deals fresh cases, so a memorised set cannot be farmed. `quit`/`exit` pauses a live run without discarding it — `challenge` resumes it exactly, score, lives, tries, misses and hint debt included — and a second `quit` abandons it (level kept, cases reshuffled, calculator freed, debt carried); quitting a finished run returns to the calculator keeping the level, and a final `quit` ends the session. Every state shows the goal and danger lines, a `DANGER` warning on the last life or last try, any debt due, and a state-aware verbatim `Buttons: [cmd] …` row listing only commands the parser accepts in that state (for example `Buttons: [hint] [restart] [quit] [help]` mid-run, `Buttons: [challenge] [help]` when idle with no result); the layout actions mirror that row. Refused commands say `ERROR: …` and change nothing but the message, not even the step count. Rounds are dealt deterministically from a seed in the state, so a run replays identically from a snapshot.

## Records and saves

`records` emits JSON with keys `app_id` (`"ohms-led-divider"`), `input`, `result`, `saved` (array of `{ input, result }` objects), `journal` (string array capped at `200`), `steps`, `last_msg`, and the Circuit Bench fields `game_on`, `game_over`, `game_won`, `game_level`, `game_round`, `game_score`, `game_lives`, `game_tries`, `game_streak`, `game_hint`, plus `game_debt`/`game_misses` only when non-zero (`game_on` is `0` off, `1` live, `2` paused; `game_hint` is `0` unused, `1` paid, or `1` plus unpaid hint debt). Records omit `game_seed`, which would let a reader deal every future case in advance.

`snapshot` emits JSON with keys `v` (`"OHMS1"`), `input`, `saved` (array of input strings only, never results), `journal`, `steps`, `last_msg`, and the same additive `game_*` fields plus `game_seed` (restore needs it); `game_debt`/`game_misses` are omitted at 0, so default-state encodes stay byte-identical to the legacy format.

`restore` requires valid JSON with `v == "OHMS1"`, `saved` length `<= 50`, and every `input` and `saved` entry recomputing cleanly via `compute(Line.parse_line(...))`. It trims `journal` to the last `200` entries and falls back to `init(0)` on any failure. Legacy snapshots without the `game_*` fields restore with the bench off at level 1, byte-identical idle format. Present `game_*` fields are validated as a run the game could actually have produced: a forged terminal state (a win before the final round, a loss with lives left) downgrades to a live run, an off bench carries no progress (but keeps carried debt and level), debt caps at 90, misses derive tries/lives/streak bounds (a legacy snapshot without misses derives them from tries left), a mid-run score cannot coexist with owed debt, terminal states carry no hint, a forged `WIN`/`LOSE` message inconsistent with the state is dropped, and the score is capped at the most the cleared rounds could have paid, so a tampered snapshot cannot bank an unearned score or grade.

## Manifest & Platforms

Declared in `app.toml` (`id = "ohms-led-divider"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/ohms-led-divider`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ohms-led-divider-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 72 `expect` checks)

## Build and test

From the repository root (`core/App.roc` contains 72 `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/ohms-led-divider/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/ohms-led-divider/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ohms-led-divider/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ohms-led-divider/stdio/build.sh
```

The `program/`, `web/` and `stdio/` adapters each wrap `core/App.roc` and produce `program/ohms-led-divider.wasm`, `web/ohms-led-divider-web.wasm` and `stdio/ohms-led-divider-stdio`.

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md#capability-protocol](../../examples/roc-world/ABI.md#capability-protocol) (Wasm32 8-callback Plaza guest ABI v1: `plaza_*`, `plaza_abi_version() -> 1`, compiled to `program/ohms-led-divider.wasm`), [roc-web-wasm/ABI.md#capability-protocol](../../examples/roc-web-wasm/ABI.md#capability-protocol) (browser Web Wasm ABI v1: `web_*`), and [roc-stdio/README.md](../../examples/roc-stdio/README.md) (stdio host adapter driven by [stdio_host.zig](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Capabilities (`wants`) protocol**: [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) — `wants` in [core/App.roc](core/App.roc) (`core/App.roc:127-128`, `wants = |_model| "{}"`) returns `"{}"` unconditionally, matching `purity = "pure"` and `permissions = []` in [app.toml](app.toml) (`app.toml:22-23`).
- **Platform bindings**:
  - [program/main.roc](program/main.roc) — binds `App.program` (`core/App.roc:65-75`) to [roc-world/platform.roc](../../examples/roc-world/platform.roc).
  - [web/main.roc](web/main.roc) — binds `App.program` (`core/App.roc:65-75`) to [roc-web-wasm/platform.roc](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/ohms-led-divider-web.wasm"`).
  - [stdio/main.roc](stdio/main.roc) — binds `App.stdio_program` (`core/App.roc:77-86`) to [roc-stdio/platform.roc](../../examples/roc-stdio/platform.roc).
- **Manifest parity ([app.toml](app.toml))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`app.toml:22-23`).
