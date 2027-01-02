# Dragon Inn terminal restoration

Earn four renown to open the cellar. Each day gives three turns for
`forage` (+2 wood, +1 herb, space permitting), `batch` (1 herb -> +4 coins),
`repair` (2 wood -> +3 coins, +2 renown), or `story` (2 coins -> +1 renown).
`repair` and `story` can each happen only once per day. Type `tomorrow` when
your turns run out. Failed commands leave supplies and turns untouched.

Type `cellar` to check the first restoration milestone, `look` (`Current inn.`),
`help` for commands, `restart` for a fresh inn, and `quit` (`BYE dragon-inn`).
This standalone example does not use a real-time clock, account, or hosted
BBS service.

Build through Fleet using pkgs/id-explorer/starter-tools.nix, then run
bash build.sh and python3 -B smoke.py ./dragon-inn.

Use `save` to print a local `DI1` checkpoint and `load <token>` to restore it
(replies `LOADED DI1` and clears counter focus, or `ERROR invalid DI1 checkpoint.`).
Loading preserves the current day, remaining turns, supplies and daily
action limits. An invalid token leaves the inn unchanged. The token is
a local practice save, not public score proof or a hosted backup.

When the cellar opens, `orders` shows three commissions with their stock
costs and payouts: `provisions` (`2 wood + 1 herbs -> 7 coins`),
`preserves` (`0 wood + 2 herbs -> 9 coins`), and `crates`
(`3 wood + 0 herbs -> 6 coins`). Use `dispatch provisions`,
`dispatch preserves`, or `dispatch crates` (`ORDER SENT.`). A completed
order uses one turn. Looking at the board or attempting an order that
cannot be filled never consumes supplies.

Use journal for a read-only run summary: cellar renown, today's repair
and story, and the number of commissions currently possible. Commissions
are hidden until the cellar opens. The same action rules decide whether
something is ready, including the turn budget and stock. Reading the
journal does not advance a turn or change the DI1 checkpoint.

At the counter, use `talk` to see today's repair and story-night options.
`talk next` / `talk previous` cycle available choices; `talk choose` applies
the focused action if it is still available. Disabled choices explain why
and can't be selected. Browsing doesn't spend a turn. Counter focus isn't
saved in DI1; the existing direct commands still work.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py) (prints `ID_DRAGON_INN_NATIVE_OK`,
`ID_DRAGON_INN_CHECKPOINT_OK`, `ID_DRAGON_INN_CELLAR_NATIVE_OK`,
`ID_DRAGON_INN_JOURNAL_NATIVE_OK`, and `ID_DRAGON_INN_DIALOGUE_NATIVE_OK`).

## Host ABI & Platform Contract

- Targets the native `x64musl` and `arm64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*`
  exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + linear `memory`, `web_abi_version() -> 1`), and
  omits guest capability `wants` negotiation (`plaza_wants` / `web_wants`; see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running
  `bash build.sh` and `python3 -B smoke.py ./dragon-inn`.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), governed for producer patch exchanges by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md), and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`).
