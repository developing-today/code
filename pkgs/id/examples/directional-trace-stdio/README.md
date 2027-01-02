# Directional trace terminal tool

Send line commands to trace the combined arcade directional axes and
the directions held by each source. For example:

    press key e
    press touch e
    release key e
    press pad w
    cancel touch
    blur

The third command still has an east input from touch. The fourth
cancels east and west without throwing away the underlying holds.
`cancel <key|pad|touch>` clears one source; `blur` clears all.
Valid sources are `key`, `pad`, and `touch`; valid directions are `n`,
`e`, `s`, and `w`. Also accepts `look` (or a blank line), `help`, and
`quit` (`BYE directional-trace`). Each command prints a 3-line frame:
`INPUT x=<x> y=<y>` (east and south are `+1`; west and north are `-1`),
`key=<NESW> pad=<NESW> touch=<NESW>` (held letter or `-`), and a reply.

The tool accepts deterministic text events, not raw operating-system
input. A transcript can reproduce a control issue without requiring
the same keyboard, controller, or touch device. This example does not
ship in the public arcade. Run the pinned native build and smoke transcript through Fleet:
`cd ../id/examples/directional-trace-stdio && bash build.sh &&
python3 -B smoke.py ./directional-trace` inside
`pkgs/id-explorer/starter-tools.nix` (prints
`ID_DIRECTIONAL_TRACE_NATIVE_OK` and `ID_DIRECTIONAL_TRACE_CONTACTS_OK`).

To trace finger ownership, use `contact <id> <n|e|s|w>` and `lift <id>`.
Repeating `contact` with the same ID simulates a drag and works even at
the 16-contact capacity limit (new IDs beyond 16 return
`ERROR too many contacts`). IDs are canonical unsigned 32-bit decimals
(`0`–`4294967295`, 1–10 ASCII digits with no leading zeros). Calling
`lift <id>` outside tracked-contact mode leaves state unchanged and
replies `No tracked contacts.`. Individual contact events replace
aggregate touch holds; a raw touch `press`/`release` switches back and
clears tracked contacts. Keyboard and pad holds survive either switch.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py). Startup prints `Type help for directional event
commands.`, and command replies are `PRESSED`, `RELEASED`, `CLEARED one
source`, `CLEARED all sources`, `CONTACT HELD`, `CONTACT RELEASED`, or
`ERROR ...` (`ERROR invalid contact ID or direction`, `ERROR invalid contact
ID`, `ERROR unknown source`, `ERROR unknown source or direction`, `ERROR
unknown command`).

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
  exports + `memory`, `plaza_abi_version() -> 1`, plus paired startup profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required exports
  plus 2 optional diagnostic exports `web_error_ptr`/`web_error_len`): the 3-callback
  `roc-stdio` platform omits `layout`, `records`, `wants` (see
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  `snapshot`, and `restore`.
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running
  `bash build.sh` and `python3 -B smoke.py ./directional-trace`.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *` + manual `workflow_dispatch`, `5`–`180` minute per-job timeouts)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *` + manual `workflow_dispatch`, `5`–`60` minute per-job timeouts)
- **Patch-series exchange contract:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
