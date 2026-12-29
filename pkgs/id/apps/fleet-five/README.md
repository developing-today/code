# Fleet Five

Bring home at least 14 cargo points across three voyages. Each ship needs a 6, a 5 and a 4 for the ship, captain and crew. Collect them in any order. The other two dice score their sum as cargo, including any duplicate sixes, fives or fours.

## Play

The board declares two button rows whose labels all work verbatim — `Buttons: [left] [right] [hold] [roll] [bank] [tack] [scout]` and `Buttons: [lock] [clear] [undo] [hint] [help] [mode] [reset] [next]` — plus a `Goal:` line (quota and voyages for the current charter), live feedback (`Need N more cargo (P/voyage)` pace, rolls left, missing ship/captain/crew roles), a bank preview (`Bank preview: +3 -> 3/14 (need 11 more after bank)`, or why banking is not available yet), and a `DANGER:` line (last roll with roles missing, all dice held, behind pace, or quota mathematically out of reach). Invalid commands — banking without a complete ship, rolling with all dice held, tacking a 6, spending a token you no longer have, unknown words, gameplay keys after the run ends — answer with a `NOTICE:` line and change no game state. Text input keeps working as before (host default controls, text box, or terminal).

Canonical keys are `a`/`d`/`x`/`z`/`b`, and aliases normalize to them before dispatch, so snapshots, restore, and replay are unchanged by alias use:

- The first roll of each voyage is automatic. Use `a`/`d`, `<`/`>`, or `left`/`right` to move the cursor among the five dice.
- Use `x`, `hold`, or `release` (or Space) to hold a die or release it. Holds persist until you release them or the voyage ends.
- Use `z`, `roll`, or `reroll` to reroll every free die, from left to right. At least one die must be free (`held < 31`). The third roll settles automatically.
- Use `b` or `bank` to bank a complete ship early (`cargo > 0`). The next voyage starts with a fresh hand.
- Any capitalisation works (`A`, `BaNk`, `MoDe:TeMpEsT`, ...): input is lower-cased and aliases canonicalise before dispatch, so path recording, snapshots, and replay never see the alias form.
- Use `reset` to play the same starting seed (`seed % 6000`) again.
- Use `next` (or `new`) to start a fresh game at `seed + 1` (mod 6000), keeping the current charter mode. This is the way onward after a run ends; no matches/wins tally is stored, so `F1` snapshot/restore equality is preserved exactly.
- Extra keys: `r`/`lock` auto-lock, `c`/`clear`, `t`/`tack`, `s`/`scout`, `u`/`undo`, `i`/`hint`, `h`/`help`, `l`/`legend`, `m`/`mode` cycles Harbor/Channel/Tempest (restarting the run at the same seed; `harbor`/`channel`/`tempest` select directly).
- `hint` is paid: it costs 1 Hint token (Harbor/Channel 2, Tempest 3) to open the tactical advisor; closing it is free, reopening costs again, and the board no longer leaks the advice for free. The spend is recorded in the action path (code `500`), so snapshot/restore cannot refund it, and `undo` refuses to refund a scout peek or a paid hint already seen (it still reverses rolls, banks, and tacks).
- Use `records` (`roc-stdio` wrapper only) to inspect the `Game.program.records` JSON instead of the board view.

Once all three voyages settle (`phase` becomes `"delivered"` or `"short"`), the board shows a `*** DELIVERED ***` or `*** SHORT ***` banner with the final cargo versus quota. Gameplay keys are then ignored, but `next` starts the next seed and `reset` replays the same seed — there is no dead end.

A plus beside a role means the current hand includes it. You can still lose that die on a reroll unless you hold it. Missing any role at settlement scores zero for the voyage. The previous hand and its cargo stay visible when the next voyage opens.

## Seed-zero route

Send one key at a time. Each row begins with the cursor on the first die.

| Voyage | Keys        | Final hand    | Cargo |
| ------ | ----------- | ------------- | ----- |
| 1      | `dxzb`      | 2, 5, 6, 4, 1 | 3     |
| 2      | `dxdxzz`    | 1, 5, 4, 6, 3 | 4     |
| 3      | `ddxdxzdxz` | 6, 4, 4, 4, 5 | 8     |

All three ships arrive for 15 cargo and the outcome `delivered`. A final total below 14 gives `short` — for example blind rerolls `zzzzzz` settle 0+5+0 = 5 cargo, `short`, and `next`/`reset` start again from there.

## Records, Wants, and Snapshots

- **`wants`**: Returns `"{}"` (pure, no host clock or capability requests).
- **`records`**: Emits JSON with `voyages`, `ships`, `score`, `bonus`, `rating`, `rank`, `grade`, `cargo` (current hand cargo), `roll`, `total_rolls`, `mode`, `quota`, `streak`, `best_streak`, `high_cargo`, `tacks_left`, `scouts_left`, `hints_left`, `undos_left`, `rival_score`, `rival_target`, `efficiency_x10`, and `app_result` (`app_id: "fleet-five"`, `result_kind: "completion"`, `players: ["skipper"]`, `score`, `outcome` in `"in_progress" | "delivered" | "short"`, `summary`).
- **Snapshots (`F1`/`F2`/`F3`)**: Seed values repeat every 6,000 starting positions (`seed % 6000`). A held die consumes no draw, so different holds change the dice available later. `snapshot` encodes `F1<seed+1000:4><path><pos:1><held+100:3>` (`10..=28` bytes, `len % 3 == 1`) for baseline Harbor runs, where `<path>` holds up to six 3-digit action codes (`100..=130` for a reroll with 5-bit hold mask `0..30`, or `200` for an early bank). Runs using Tack (`3xx`), Scout (`400`), or a non-Harbor charter emit `F2<mode:1><tail>`; runs that must also persist an active notice, open panel (`help`/`legend`/`hint`), undo count, or spent Hint token (`500`) emit `F3<mode:1><tail><notice_code:1><panel_code:1><undos:1>`. Legacy `F1` and `F2` saves still restore cleanly (`<pos>` is `0..4`, `<held+100>` is `100..=131`). `restore` replays the encoded actions and verifies round-trip equality; an empty save returns plain `init(0)`, while any non-empty malformed save restarts at seed `0` with `notice: "restore"`.

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `fleet-five` (`name = "Fleet Five"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/fleet-five"`, `wasm_bundle = "web/fleet-five-web.wasm"`).
- **Platforms (8)**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "text"`, `line_mode = true`, `layout` delegates directly to `view`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

Build and test commands (from `pkgs/id/`):

- `roc test apps/fleet-five/game/main.roc` — runs the 51 inline `expect` tests in `game/Game.roc` covering initial rolls, hold locking, banking, `delivered`/`short` outcomes played to completion, `records`, `reset`, `F1`/`F2`/`F3` snapshot round-trips/rejection, alias/mixed-case canonical equivalence, every declared button label verbatim, goal/danger/pace feedback, invalid-input notices, the paid hint (no undo/snapshot refund), `next`/`reset` preserving charter after a finished run, and the seed-zero route still delivering 15.
- `apps/fleet-five/program/build.sh` — builds the `roc-world` target.
- `apps/fleet-five/web/build.sh` — builds `web/fleet-five-web.wasm`.
- `apps/fleet-five/stdio/build.sh` — builds the `roc-stdio` binary.

## Host ABI & Platform Contracts

`fleet-five` targets three Roc platform bindings sharing `game/Game.roc` (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `route = "/fleet-five"`, `wasm_bundle = "web/fleet-five-web.wasm"`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`):

- **Server / multi-surface host (`program/main.roc` -> `Game.program`)**: implements the `roc-world` host ABI documented in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) for `roc-world`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.
- **Browser WebAssembly (`web/main.roc` -> `Game.program`)**: implements the `roc-web-wasm` browser ABI documented in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`mode = "adapter"`).
- **Line-oriented stdio (`stdio/main.roc` -> `Inspect.stdio(Game.program)`)**: exposes the [`roc-stdio`](../../examples/roc-stdio/README.md) interface backed by the same `game/Game.roc` state machine (plus the `records` inspection command).
- **Host subscriptions & capability requests**: `game/Game.roc` (lines 271–272) defines `wants = |_m| "{}"` under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (no host subscriptions or outbound requests), matching `purity = "pure"` and `permissions = []` in `app.toml`.
