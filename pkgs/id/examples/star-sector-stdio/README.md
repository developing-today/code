# Star Sector terminal trading

Buy low and sell high across Hub, Mine, and Garden. Your display shows
credits, fuel, shared hold capacity, local buy/sell quotes, and fuel
needed for each route. Refused actions do not consume fuel or credits.

Use go <port>, buy or sell <ore|food> <units>, and fuel <units>.
The starter milestone is to return to Hub with at least 80 credits.
Type market or routes to explain the display. Restart resets the voyage.

Build and check the actual host through Fleet using
pkgs/id-explorer/starter-tools.nix, bash build.sh, and
python3 -B smoke.py ./star-sector. No hosted market or registration.

Use save to print a local SS1 voyage token, and load <token> to resume.
Undo restores the prior accepted action and recalculates the milestone.
Failed commands are not recorded. A malformed token leaves the ship
unchanged. Practice history holds 256 accepted actions; undo or restart
at that limit. The token is not a public score certificate.

Use quote <port> <ore|food> <units> to preview an exact planned buy,
flight and sale without trading, moving, or changing undo history.
Margin subtracts the advisory cost of replacing burned fuel at the
departure port. Projected credits and fuel show the actual ship after
the sale, before buying any replacement fuel.

Use deals to list the profitable buy, fly, and sell plans the current
ship can actually make. Each entry shows its best quantity, net margin
after advisory fuel replacement, and fuel burned. It accounts for free
hold space and credits, and leaves existing cargo, ship, and checkpoint
unchanged. Use quote for the detailed arithmetic behind a listed deal.

Use ledger to see credits earned and spent, fuel bought and burned, and
action counts from the current voyage. Use audit <SS1 token> to replay
and report those totals without loading the other ship. Neither command
changes the local checkpoint or undo history. A valid result checks
local rules only; it does not certify a hosted or live run.

Use gauges for optional fuel and free-hold bars with plain-language levels
and exact amounts. They are read-only: you can inspect them after loading
or undoing a move without changing the displayed voyage or its checkpoint.

In the terminal, `trade garden ore 6` buys, flies, and sells in one step.
Use `quote` first to check the margin and fuel. If any leg would fail,
nothing is changed and no fuel is bought automatically. SS1 and the
ledger record the three ordinary actions. `undo` still rewinds one
ordinary action at a time.

For a two-step trade, use `review garden ore 6`, read the terms, then
type `confirm` or `cancel`. No purchase, flight, or sale occurs while
reviewing; the effective terms are checked again at confirmation.
Any successful ship change, undo, load, or restart drops the review.
SS1 stores ordinary actions only, not a review that hasn't been confirmed.

## Frame format, bounds, and wire replies

Implemented in [`main.roc`](main.roc):

- **Initialization**: `init : U64 -> Model` ignores the host `U64` seed/mode code and starts at `hub` with initial reply `Return to hub with 80 credits. Type help to see commands.`.
- **Frame layout**: Five lines per turn — `STAR SECTOR <hub|mine|garden> milestone=<open|complete>`, ship status (`credits=<c> fuel=<f>/9 ore=<o> food=<fd> hold=<used>/6`), `MARKET ore=<buy>/<sell> food=<buy>/<sell> fuel=<price>`, `ROUTES hub=<d> mine=<d> garden=<d>`, and a status reply line.
- **Additional commands**: `look` (`Current ship.`), `help` (prints the command summary), and `quit` (`BYE star-sector`). Blank lines leave state unchanged; unrecognized commands reply `Unknown command. Type help.`.
- **Unit and history bounds**: `read_amount` accepts a single ASCII digit `1`–`9` (`fuel <units>` replies `ERROR enter units 1 through 9.` on invalid input; `buy`/`sell` error replies state `1` through `6` matching the 6-unit hold, and the fuel tank caps at `9`). Single actions refuse at `>= 256` history entries (`Voyage limit reached. Undo or restart.`); `trade` and `review` require three history slots and refuse when history exceeds `253` entries (`Trade needs three voyage slots. Undo or restart.`).
- **`SS1` checkpoint format**: `save` emits `SS1|-` (empty history) or `SS1|<csv>` of action codes (`j:<port>`, `r:<units>`, `b:<ore|food>:<units>`, `s:<ore|food>:<units>`). `load <token>` and `audit <token>` enforce a `2307`-byte UTF-8 cap on `<token>`, replying `LOADED SS1`, `AUDIT ...`, or `ERROR invalid SS1 checkpoint.`.
- **Key replies and refusals**: `ARRIVED`, `REFUELED`, `BOUGHT`, `SOLD`, `UNDONE` / `No action to undo.`, `QUOTE ...`, `DEALS: ...` / `No profitable trades from this ship.`, `REVIEW <units> <goods> to <port>: QUOTE ...; type confirm or cancel.`, `TRADED: QUOTE ...`, `GAUGES ...` (`empty`, `critical`, `low`, `normal`, `full`), `LEDGER ...`, `Trade review cleared.`, `No reviewed trade to confirm.`, `Trade terms changed. Review again.`, syntax/runtime errors (`ERROR select hub, mine, or garden.`, `ERROR enter quote <port> <ore|food> <units>.`, `ERROR enter review <port> <ore|food> <units>.`, `ERROR enter trade <port> <ore|food> <units>.`, `ERROR enter buy ore/food and units 1 through 6.`, `ERROR enter sell ore/food and units 1 through 6.`, `ERROR invalid voyage history.`, `ERROR gauges unavailable.`, `ERROR unavailable trade review.`), and domain refusals (`Already docked there.`, `Not enough fuel.`, `Not enough credits.`, `Cargo hold is full.`, `Not enough cargo aboard.`, `Fuel would exceed tank capacity.`, `Sale would exceed the credit cap.`, `ERROR units outside bounds.`, `ERROR invalid ship state.`).

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the 8-callback Wasm host contracts in
  [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)
  (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md)
  (Web Wasm ABI v1): `roc-stdio` omits `layout`, `records`, `wants` (see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), `snapshot`,
  and `restore`.
- Standalone example with no `app.toml` manifest.
- [`smoke.py`](smoke.py) verifies all eight native transcript markers in order:
  `ID_STAR_SECTOR_NATIVE_OK`, `ID_STAR_SECTOR_CHECKPOINT_OK`,
  `ID_STAR_SECTOR_PREVIEW_NATIVE_OK`, `ID_STAR_SECTOR_DEALS_NATIVE_OK`,
  `ID_STAR_SECTOR_LEDGER_NATIVE_OK`, `ID_STAR_SECTOR_GAUGES_NATIVE_OK`,
  `ID_STAR_SECTOR_TRADE_NATIVE_OK`, and `ID_STAR_SECTOR_REVIEW_NATIVE_OK`.

## Scheduled CI coverage

Tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
under the `id` workspace CI workflow
([`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)).
