# Territory

A multiplayer world for up to eight players on a 16x8 grid. Each player who
acts gets a seat (a mark A–H and a cursor). Move with arrows or `hjkl`, claim
the cell under the cursor with enter or space. The first claim may go anywhere
empty; after that a player may only claim empty cells next to their own
territory.

Seats persist. A seat keeps its cells when its player leaves, and a player who
rejoins under the same name takes the seat back. The journal replays the grid
and seats after a restart; everyone starts offline.

## Build

```bash
./build.sh
```

Requires the pinned `roc` from `../../nix/roc-version` (or `ROC=...`,
checked by `../roc-toolchain.sh`), Zig 0.16.0 (for `../roc-world/build-host.sh`),
Binaryen `wasm-opt` (or `WASM_OPT=...`), and `wasm-tools` (or `WASM_TOOLS=...`).
The build passes `--wasm-memory=8454144` (Roc's default initial memory is
64 MiB, above the sandbox's 16 MiB limit, and the module traps on instantiation
without it), optimizes with `wasm-opt -Os --all-features`, strips debug/custom
sections with `wasm-tools strip` (keeping the name section), and validates with
`wasm-tools validate`.

`territory.wasm` is checked in. Rebuild it after changing `main.roc`.

## Run

The module path must be absolute, because `serve` changes into its data
directory.

```bash
id serve --data-dir ./data --world --world-admin-token "$ADMIN" \
  --world-module "$PWD/examples/territory/territory.wasm" \
  --world-cap players --world-ssh-port 2223 --web --port 8787
```

`--world-cap players` grants the presence subscription the world asks for, so
joins and leaves name their seats. The server prints its node ID and its
`local_addr=0.0.0.0:<port>`.

Compiling this source on a host (`id world compile`) checks every imported
platform module (`pf.Key`, `pf.Screen`, `pf.RocJson`, `pf.RocGrid`) against the
world's granted capabilities, so grant all four:
`id world caps NODE --admin-token "$ADMIN" --grant Key --grant Screen --grant RocJson --grant RocGrid`.

Mint an invite and join from another machine:

```bash
id world invite NODE --admin-token "$ADMIN" --name ann
ID_WORLD_CAPABILITY=1.<token> id world join NODE
```

On one machine, point the client at the server's port and skip relays:

```bash
ID_WORLD_CAPABILITY=... id world join NODE --addr 127.0.0.1:<port> --no-relay
```

The CLI join prints server frames as JSON lines. Send input as hex: `/input 6c`
moves right (`l`), `/input 20` claims (space).

## Presentations

- **CLI:** `id world join` as above.
- **SSH:** `ssh -p 2223 lobby@HOST`. The password is the guest capability.
- **Web:** `http://HOST:8787/world`, paste the capability.
- **Records:** `id world records NODE --capability ...` prints the JSON
  projection (grid, seats, online flags). `id world mirror` replicates it over
  Iroh with an iroh-docs replica.

The view is a portable screen: a multi-player grid with box borders, one
distinct colour per seat, an inverted cursor, a free-cell count, and a
scoreboard line per seat. SSH and the browser render the same validated cell
grid; the guest never emits escape sequences or markup.

## Callback & Wire Contracts

Verified line-by-line against [`main.roc`](main.roc):

- **`init` / `update`** ([`main.roc`](main.roc):24-63, 141-210): `init` ignores `_seed` and allocates a `16`×`8` `RocGrid` filled with `'.'` (byte `46`) and empty `seats` (`max_seats = 8`, marks `A`–`H`). `update` enforces `pid == 0` for JSON presence events (`event == "joined"` / `"left"`, sanitizing `participant.name` to up to 16 ASCII `[0-9A-Za-z_-]` bytes) and parses non-zero `pid` input via `Key.parse` (auto-seating unnamed acting players as `"p<pid>"`).
- **`view` / `layout`** ([`main.roc`](main.roc):65-109): `view` renders via `Screen.render_rows_json(24, 19, rows)` (24 columns × 19 rows: boxed 16×8 grid with lowercase `a`–`h` cursor overlays, `free=<n> [hjkl/space]` status line, and per-seat `<mark> <name> <cells> <online|away>` lines); `layout` delegates identically to `view` regardless of `_width` and `_height`.
- **`records`** ([`main.roc`](main.roc):111-115, 268-272): emits compact JSON `{"width":16,"height":8,"cells":"<128-char grid>","seats":[...]}` where each seat object has `{"mark":"<A-H>","name":"<str>","cells":<U64>,"online":<bool>,"x":<U64>,"y":<U64>}`.
- **`wants`** ([`main.roc`](main.roc):118-119): emits `{"v":1,"subscribe":["players"],"requests":[]}`.
- **`snapshot` / `restore`** ([`main.roc`](main.roc):121-137): `utf8-text-v1` newline-delimited checkpoint — line 0 is the 128-byte grid cell string (`'.'` for empty), followed by one seat `name` per line; `restore` recreates up to `8` seats (`A`–`H`) with `pid: 0`, `x: 0`, `y: 0`, and `online: Bool.False`.

## Host ABI & Platform Contract

- Targets the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`:
  `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`,
  memory/length/error helpers, `plaza_abi_version() -> 1`, and paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) via
  [`../roc-world/platform.roc`](../roc-world/platform.roc).
- Capability protocol: `wants` (`main.roc:118-119`) emits
  `{"v":1,"subscribe":["players"],"requests":[]}` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol).
- Distinct from the Web Wasm contract in
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) and the
  native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc).

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Roc game CI workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + manual `workflow_dispatch`, per-job timeouts `5`–`180` min)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + manual `workflow_dispatch`, per-job timeouts `5`–`60` min)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
