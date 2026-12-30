# Bloom Commons rules

The game uses the same tile rule at all 1,048,576 locations. The release
host reads the Roc program’s table of 108 transitions once per isolate. Each
batch applies that table in order to one authoritative SQLite plot. The
host owns the UTC day, request limits and persistence.

The tile number is the flower value plus nine if today’s nectar has been
collected. Zero means soil. Species 1 through 4 grow into flowers 5 through 8. Tools 1 through 4 sow matching seeds, 5 waters a seed, and 6 collects
available nectar. Water and harvest never replace an existing flower.
At midnight UTC a plot’s harvest mask clears on its next read or write.
The nectar total persists.

The program binds [roc-web-wasm ABI v1](../roc-web-wasm/ABI.md)
(`../roc-web-wasm/platform.roc`, 8-callback `program` exporting the 14 `web_*`
symbols plus `memory`) and accepts individual tool numbers as text commands.
Its `records` contain the versioned transition table in row-major order, with
six entries per tile; `wants` returns `"{}"` (declaring no host capabilities
under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)); and
`snapshot`/`restore` encode the canonical decimal tile value `0..17` (falling
back to `init(0)` on invalid or leading-zero inputs such as `"19"` or `"07"`).

`build.sh` sources `../roc-toolchain.sh` (enforcing `../../nix/roc-version`),
ensures `../roc-web-wasm/targets/wasm32/host.wasm` is built via
`../roc-web-wasm/build-host.sh`, compiles `main.roc` with
`--target=wasm32 --wasm-memory=8454144 --output=rules.wasm`, shrinks with
`wasm-opt -Os --all-features` and `wasm-tools strip`, and validates
`rules.wasm` with `wasm-tools validate`.

Run the `6` inline `expect` assertions in [`main.roc`](main.roc) from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/examples/bloom-commons/main.roc
```

Fleet verification from the ID starter toolchain runs the following commands
from this directory:

```sh
nix develop ../../ --command roc test main.roc
bash build.sh
node ../../../id-explorer/test/garden-roc.mjs
```

For an optional full-world exercise install the dependencies in
`pkgs/id-explorer` on the Fleet runner and run `node full-world.mjs`
after the steps above. This invokes the public request router with the
compiled Roc rules in isolated Miniflare objects. It uses 1,024 simulated
guests to fill every plot with 64 requests in flight, then schedules all
1,024 guests to contend for one flower and replay their requests. A passing
run must preserve every seed and grant one harvest. The measured latencies
include the harness and its connection pool. They do not predict network
latency or production concurrency.

## Related CI Schedules & Registry

Nightly Roc WebAssembly game checks and `pkgs/id` flake validation run via
[`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml)
(`17 7 * * *` daily 07:17 UTC + `workflow_dispatch`, 5–180 min per-job timeout; `#14939`) and
[`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
(`41 8 * * *` daily 08:41 UTC + `workflow_dispatch`, 5–60 min per-job timeout).
The canonical inventory of repository and fleet schedules is maintained in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
(`#17379`).
