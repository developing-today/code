# Fleet Five

Bring home at least 14 cargo points across three voyages. Each ship needs a 6, a 5 and a 4 for the ship, captain and crew. Collect them in any order. The other two dice score their sum as cargo, including any duplicate sixes, fives or fours.

## Play

Inputs are matched as exact lowercase strings:

- The first roll of each voyage is automatic. Use `a` and `d` to move the cursor among the five dice.
- Use `x` to hold a die or release it. Holds persist until you release them or the voyage ends.
- Use `z` to reroll every free die, from left to right. At least one die must be free (`held < 31`). The third roll settles automatically.
- Use `b` to bank a complete ship early (`cargo > 0`). The next voyage starts with a fresh hand.
- Use `reset` to play the same starting seed (`seed % 6000`) again.
- Use `records` (`roc-stdio` wrapper only) to inspect the `Game.program.records` JSON instead of the board view.

Once all three voyages settle (`phase` becomes `"delivered"` or `"short"`), gameplay keys are ignored until `reset`.

A plus beside a role means the current hand includes it. You can still lose that die on a reroll unless you hold it. Missing any role at settlement scores zero for the voyage. The previous hand and its cargo stay visible when the next voyage opens.

## Seed-zero route

Send one key at a time. Each row begins with the cursor on the first die.

| Voyage | Keys        | Final hand    | Cargo |
| ------ | ----------- | ------------- | ----- |
| 1      | `dxzb`      | 2, 5, 6, 4, 1 | 3     |
| 2      | `dxdxzz`    | 1, 5, 4, 6, 3 | 4     |
| 3      | `ddxdxzdxz` | 6, 4, 4, 4, 5 | 8     |

All three ships arrive for 15 cargo and the outcome `delivered`. A final total below 14 gives `short`.

## Records, Wants, and Snapshots

- **`wants`**: Returns `{"v":1,"subscribe":[],"requests":[]}` (pure, no host clock or capability requests).
- **`records`**: Emits JSON with `voyages`, `ships`, `score`, `cargo` (current hand cargo), `roll`, and `app_result` (`app_id: "fleet-five"`, `result_kind: "completion"`, `players: ["skipper"]`, `score`, `outcome` in `"in_progress" | "delivered" | "short"`, `summary`).
- **Snapshots (`F1`)**: Seed values repeat every 6,000 starting positions (`seed % 6000`). A held die consumes no draw, so different holds change the dice available later. `snapshot` encodes `F1<seed+1000:4><path><pos:1><held+100:3>` (`10..=28` bytes, `len % 3 == 1`), where `<path>` holds up to six 3-digit action codes (`100..=130` for a reroll with 5-bit hold mask `0..30`, or `200` for an early bank), `<pos>` is `0..4`, and `<held+100>` is `100..=131`. `restore` replays the encoded actions and verifies exact round-trip equality with `snapshot`; any malformed save restarts at `init(0)`.

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `fleet-five` (`version = "0.1.0"`, web adapter route `/fleet-five`, `wasm_bundle = "web/fleet-five-web.wasm"`).
- **Platforms (8)**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "text"`, `line_mode = true`, `layout` delegates directly to `view`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

Build and test commands (from `pkgs/id/`):

- `roc test apps/fleet-five/game/main.roc` — runs the 34 inline `expect` tests in `game/Game.roc` covering initial rolls, hold locking, banking, `delivered`/`short` outcomes, `records`, `reset`, and `F1` snapshot round-trips/rejection.
- `apps/fleet-five/program/build.sh` — builds the `roc-world` target.
- `apps/fleet-five/web/build.sh` — builds `web/fleet-five-web.wasm`.
- `apps/fleet-five/stdio/build.sh` — builds the `roc-stdio` binary.
