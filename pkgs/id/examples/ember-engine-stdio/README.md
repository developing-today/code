# Ember Engine terminal workshop

Run `gather` twice for enough ore and wood to build the `kiln` (`6 ore`,
`4 wood`). Then `gather` ore, `fuel` the kiln (`1 wood` -> `+4 fuel`,
capped at `999`), and advance time with `tick`, `work`, or `shift` (`1`,
`4`, or `20` game ticks). After `4` available ingots, buy `bellows` to
make two ingots per productive tick when possible. Reach `20` lifetime
ingots to hit the first milestone. Each screen shows available stored
(`ingots`) and lifetime (`total`) ingots separately.

Type `help` for the available commands, `look` (or a blank line) to
refresh, `restart` to reset the practice workshop, and `quit`
(`BYE ember-engine`). Time advances only on command, not while you're
away. This is a standalone terminal example with no hosted features or
offline economy.

Use Fleet with pkgs/id-explorer/starter-tools.nix to run the native
build and python3 -B smoke.py ./ember-engine.

Use save to print a portable local EE1 checkpoint, and load <token> to
restore your workshop. A rejected token does not change the game. The
checkpoint includes stored and lifetime ingots, upgrades, and elapsed
ticks; it is not a score proof or hosted backup.

Use `gather 8`, `fuel 3`, or `advance 12` to group repeated workshop
commands. Counts run from 1 to 60. A fuel batch uses one wood per load
and is refused without any changes if it would run out of wood or
discard fuel at full capacity. The original single commands and EE1
checkpoints still work.

Use `smelt <1-60>` to make at least that many additional ingots, stopping
as soon as the target is reached or `no kiln`, `ingot storage full`
(at `999`), `ore exhausted`, or `fuel exhausted` stops production.
A bellows can produce two ingots on the final tick, so the actual total
can exceed the requested amount by one. The command replies
`SMELTED <made> in <elapsed> ticks (<reason>)` without advancing idle
time; `EE1` format is unchanged.

Use `forecast <1-60>` to preview production (`FORECAST <n> ingots;
ore=<o> fuel=<f> after <count> ticks`) for an advance of that many ticks.
A forecast does not change the clock, inventory, upgrades, or save token.

Use `undo` (single-step; replies `UNDID last workshop action` or
`Nothing to undo.`) to reverse the most recent command that changed the
workshop, including a batch. Forecasts, saves and rejected commands do
not spend that undo. A successful load or restart clears it. Undo is
session-only; it is not stored in `EE1` or `EO1`.

Use `orders` to see the next commission and `deliver` to complete it with
available ingots. Deliveries progress through `Harbor lanterns` (`5`
ingots, merit `2`), `Village water pump` (`12` ingots, cumulative merit
`7`), and `Hilltop observatory` (`20` ingots, cumulative merit `16`).
Delivered ingots cannot be used again. An `undo` can reverse your last
delivery. Before any delivery, `save` still emits `EE1`. After a delivery
it emits `EO1/<1|2|3>/<EE1-token>`, which restores production and order
progress together (`load` enforces a `72`-byte UTF-8 cap and replies
`LOADED EE1` / `LOADED EO1` or `ERROR invalid EE1 checkpoint` /
`ERROR invalid EO1 checkpoint`). Delivered units count toward the
original workshop inventory ceiling; this is a local campaign, not an
online score.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py) (prints `ID_EMBER_ENGINE_NATIVE_OK`,
`ID_EMBER_ENGINE_CHECKPOINT_OK`, `ID_EMBER_ENGINE_BATCH_OK`,
`ID_EMBER_ENGINE_SMELT_OK`, `ID_EMBER_ENGINE_FORECAST_OK`,
`ID_EMBER_ENGINE_UNDO_OK`, and `ID_EMBER_ENGINE_ORDERS_OK`). Each `view` frame
prints four lines: `EMBER ENGINE milestone=<in-progress|complete> ticks=<T>`,
`ore=<O> wood=<W> fuel=<F> ingots=<I> total=<Tot>`, `kiln=<none|built>
bellows=<none|built>`, and the reply line. Startup prints `Build a workshop
and make 20 ingots. Type help.`, workshop actions reply `GATHERED ore and
wood`, `GATHERED batches=<N>`, `BUILT kiln`, `FUELED kiln`, `FUELED
batches=<N>`, `BUILT bellows`, `ADVANCED 1 tick`, or `ADVANCED <N> ticks`,
order commands reply `ORDER <label> needs <N> ingots; available=<A> merit=<M>`,
`ALL ORDERS COMPLETE; merit=<M>`, `DELIVERED <label>; available=<R> merit=<M>`,
or `NEED <N> more available ingots`, and validation/error replies include
`NEED 4 available ingots for bellows`, `NEED 6 ore for a kiln`, `NEED more
wood`, `NEED more wood for the entire batch`, `NEED fuel storage for the entire
batch`, `BUILD a kiln first`, `NEED 4 ingots for bellows`, `ALREADY BUILT`,
`ERROR batch count must be an integer from 1 to 60`, `ERROR forecast
unavailable`, and `Unknown command. Type help.`.

## Host ABI & Platform Contract

- Targets the native `x64musl` and `arm64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  with strict `ID_DISPLAY` validation (`auto` | `alternate` | `primary` | `text`)
  and escape-free stdout framing (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
  `init : U64 -> Model` ignores the host `U64` seed/mode code.
- Distinct from the 8-callback Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*`
  exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + `memory`, `web_abi_version() -> 1`): the 3-callback
  `roc-stdio` platform omits `layout`, `records`, `wants` (see
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  `snapshot`, and `restore`.
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running
  `bash build.sh` and `python3 -B smoke.py ./ember-engine`.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, `41 8 * * *` / daily `08:41 UTC` + manual `workflow_dispatch`, `5`–`60` minute per-job timeouts)
- Roc game CI check workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, `17 7 * * *` / daily `07:17 UTC` + manual `workflow_dispatch`, `5`–`180` minute per-job timeouts)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
