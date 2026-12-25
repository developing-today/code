# CHIP-8 Bytecode VM

A platform-agnostic Roc CHIP-8 virtual machine and debugger with 4 KB memory, built-in hex fontset (`0x050..0x09F`), 16 general-purpose registers `V0..VF`, 16-level call stack, 64x32 XOR sprite framebuffer, and clean halt diagnostics (`invalid_opcode`, `stack_overflow`, `stack_underflow`).

- Pure VM logic: `game/Game.roc` (`purity = "pure"`, `permissions = []`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (`web/chip8-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc`
- Line-mode gateway targets (`line_mode = true`, `default_surface = "screen"`): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

A debugger can advance the delay and sound timers independently of instructions with `{"kind":"Tick","count":N}` (elapsed 60 Hz ticks; omitted count means one) or the `tick` line command (one tick). Timer values stop at zero. The VM has no implicit wall clock; adapters can supply elapsed ticks without changing instruction-step timing.

## Manifest & Accessibility

`app.toml` declares app ID `chip8` (`name = "CHIP-8 VM"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/chip8` (`mode = "adapter"`, `wasm_bundle = "web/chip8-web.wasm"`), `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`[accessibility]` declares `input_modalities = ["keypad"]`, `timing_pressure = "blocking-wait"`, `colour_dependence = "none"`, and `text_alternatives = "full"`.

`game/Game.roc` emits the empty `wants` envelope `"{}"`.

## Arcade cartridges

No ROM file needed: `demo 1` (keypad digit — press `key <0-f>`, `keyup <0-f>` releases), `demo 2` (counting digit) or `demo 3` (bouncing block); `next` cycles cartridges. `run` executes a 60-instruction frame burst plus one timer tick, `step` one instruction. Records carry `demo_name`, `arcade_score` (lit pixels × 10 + cycles), the goal and the button row `[Demo demo] [Next next] [Run run] [Step step] [Tick tick] [Reset reset]`.

## Score-attack challenge

`challenge` starts a 6-round score-attack across the three cartridges. Targets are checked only at `step` / `run` / JSON `Step` / `answer` boundaries, never mid-burst, so a 60-step `run` can overshoot a target window; steps spent count against the round budget.

| Round | Cartridge | Target | Budget | One way through |
| --- | --- | --- | --- | --- |
| 1 | keypad-digit | `V0=10`, lit >= 14 | 180 | `key a`, `run` |
| 2 | counting-digit | >= 100 steps, `V0=1`, lit >= 14 | 180 | `run` x2 |
| 3 | bouncing-block | >= 150 steps, `V0>=50`, lit >= 14 | 240 | `run` x3 (lands `V0=58`) |
| 4 | keypad-digit | `V0=15`, lit >= 11 | 120 | `key f`, `run` |
| 5 | counting-digit | >= 40 steps, lit >= 15 | 90 | single-`step` 49 times (`run` overshoots) |
| 6 | bouncing-block | >= 300 steps, exactly `V0=54`, lit >= 14 | 420 | `run` x6 |

Clearing a round scores `(100*round + budget-left + streak*25) * run`, where streak counts consecutive clears before that round. You have 3 lives: a timeout (budget exceeded, or spent without meeting the target) or a VM halt costs a life and retries the round. At 30 or fewer steps left the records flag `challenge_danger` and the message reads `DANGER`. `hint` reveals the round's route for 25 points, once per round. `next` mid-challenge skips the round for a life; after the run is over, `next` banks your score into a harder run (2 lives, every budget shrunk by 30, scoring multiplied by the new run number). `quit` or `challenge off` exits the challenge, keeping the current VM state. `demo`, `load` and `reset` (text and JSON `LoadHex`/`Reset`) are blocked mid-challenge. Clearing at least 4 of 6 rounds wins, graded S (6), A (5) or B (4); running out of lives or finishing below 4 cleared is a `LOSE` (grade F).

Records carry `challenge_phase` (`idle`/`playing`/`over`), `challenge_round`, `challenge_score`, `challenge_lives`, `challenge_streak`, `challenge_cleared`, `challenge_run`, `challenge_used`, `challenge_budget`, `challenge_left`, `challenge_danger`, `challenge_hint_used`, `challenge_target`, `challenge_hint`, `challenge_msg`, `challenge_result` and `challenge_grade`, and the button row gains `[Challenge challenge] [Answer answer] [Hint hint] [Quit quit]`. Snapshots include `chal_*` keys only while a challenge is in progress or over, so idle snapshots stay byte-identical to the pre-challenge format and legacy snapshots restore idle.
