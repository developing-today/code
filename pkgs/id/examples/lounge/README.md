# Roc lounge world

The example that uses the server's capability system. The program:

- subscribes to arrivals (`players`) and to a five-second tick
  (`time.tick:5000`);
- greets every arrival by committing a chat line through the `chat.say`
  request — which the world's grant policy may refuse, and the refusal is
  counted and shown in its view (`denied=N`);
- polls the clock through `time.now` on every tick.

It demonstrates the host-event contract (participant 0 delivers JSON), the
request/result loop, subscription refusals, and that grants are journaled.
The example imports `pf.RocJson` and `pf.RocCap` from the platform modules:
host events are decoded to typed values, pending capability requests and
result routing are tracked through `RocCap` (`issue`, `attach`, `answered`,
`done`, `requests`, `from_pending`), and capability requests and records are
encoded from values rather than assembled as JSON text.

## Build and run

`build.sh` checks the pinned Roc compiler (`../roc-toolchain.sh` /
`../../nix/roc-version`), builds the shared host via
`../roc-world/build-host.sh` (requiring Zig 0.16.0), compiles with
`--target=wasm32 --wasm-memory=8454144`, optimizes with
`wasm-opt -Os --all-features` (`WASM_OPT`), strips debug/custom sections
with `wasm-tools strip` (keeping the name section), and validates with
`wasm-tools validate`.

```sh
ROC=/path/to/roc ZIG=zig ./build.sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module lounge.wasm \
    --world-cap players --world-cap time.now
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN      # arrivals greet (after `--grant chat.say`)
id world caps HOST_NODE --capability TOKEN      # grants, wants and usage
```

To let the five-second `time.tick:5000` subscription fire and trigger
`time.now` polls (rather than demonstrating a subscription refusal), also
grant `time.tick` (via `--world-cap time.tick` or `id world caps --grant time.tick`).

## Callback & Wire Contracts

Verified line-by-line against [`main.roc`](main.roc):

- **`init` / `update`** ([`main.roc`](main.roc):29-66): `init` ignores `_seed` and starts with `joins: 0`, `denied: 0`, `cap: RocCap.empty`, and `last_now: ""`. `update` binds `_pid` without a guest-side `pid == 0` guard (relying on the host contract in [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol) to deliver capability/subscription JSON on participant `0`), decoding `cap == "players"` + `event == "joined"` (sanitizing participant `name` and issuing `chat.say`), `cap == "time.tick"` (issuing `time.now`), and `cap == "result"` (routing by `id` via `RocCap.answered` / `RocCap.done`).
- **`view` / `layout`** ([`main.roc`](main.roc):68-74): `view` emits `"lounge joins=<joins> denied=<denied> last=<last_now>"`; `layout` delegates identically to `view` regardless of `_width` and `_height`.
- **`records`** ([`main.roc`](main.roc):76-83): emits compact JSON `{"joins": <U64>, "denied": <U64>, "last_now": <U64>}` (`last_now` encodes as numeric `0` via `num_of` when `model.last_now` is empty).
- **`wants`** ([`main.roc`](main.roc):86-93): emits `{"v": 1, "subscribe": ["players", "time.tick:5000"], "requests": [...]}` with currently outstanding `RocCap.requests(model.cap)`.
- **`snapshot` / `restore`** ([`main.roc`](main.roc):96-122): `utf8-text-v1` newline-delimited checkpoint — line 0 is space-separated `"<joins> <denied> <counter> <last_now>"`, followed by one compact JSON line per pending `RocCap` request document; `restore` rebuilds via `RocCap.from_pending`, defaulting unparseable numeric fields to `0` and silently skipping invalid trailing JSON lines.

## Host ABI & Platform Contract

- Targets the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`:
  `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`,
  memory/length/error helpers, `plaza_abi_version() -> 1`, and paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) via
  [`../roc-world/platform.roc`](../roc-world/platform.roc).
- Uses the capability protocol (host delivers JSON on participant `0`; guest `update` binds `_pid` without a guest-side `pid == 0` guard; `wants` `"v": 1` envelope
  at [`main.roc`](main.roc):86-93 subscribing to `players` and `time.tick:5000` and issuing
  `chat.say` / `time.now` via `pf.RocCap`, with `utf8-text-v1` `snapshot`/`restore`
  preserving pending requests), specified in
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol).
- Distinct from the capability-free sibling platform
  [`../roc-world/platform-pure.roc`](../roc-world/platform-pure.roc) (7 callbacks,
  15 `plaza_*` exports omitting `plaza_wants`, while retaining all three v1 startup getters),
  the Web Wasm contract in
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports), and the
  native `x64musl` and `arm64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc).
- **Wasm32 linker stack globals (`roc-world` & `roc-web-wasm`, audited at `b29a74a6a808`):** Built Wasm32 guest modules export linker-managed stack globals (`__stack_pointer`, `__stack_low`, `__stack_high`) alongside linear `memory`, matching the `wasm32-freestanding` host build contract in [`roc-world/ABI.md`](../roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md).
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running `./build.sh`.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`): scheduled daily at `07:17 UTC` (`17 7 * * *`) plus manual `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`): scheduled daily at `08:41 UTC` (`41 8 * * *`) plus manual `workflow_dispatch` (per-job timeouts `5`–`60` min).
- [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md): flat `r3` Drive patch-series publication and verification contract.
