# Flock flight policy

A single Roc policy sets steering for every bird in a logical tick. Engines own position, velocity, neighborhood lookup, integration and rendering. The same 256-tick migration trace lets hosts compare their own movement and storage costs with identical inputs. Tick order is independent of render cadence.

Each ASCII line has seven space-separated fields ending in LF.

```text
FLOCK1 tick cohesion alignment separation wind_x wind_y
```

Ticks start at zero. Unitless gains range from 0 through 16. Both wind components range from -8 through 8 in host velocity increments per tick. The checked-in trace starts in dispersed flight, converges by tick 64, then disperses again. Alignment leads cohesion by 32 ticks. The rotating wind takes a full 256 ticks to repeat.

## Run and embed

Use the repository's Roc pin and Zig 0.16 on Linux x86-64.
From the repository root, build and export a migration cycle.

```sh
cd pkgs/id/examples/flock-roc
bash build.sh
awk 'BEGIN { for (i = 1; i < 256; i++) print "step" }' | ./flock-stdio > plan.flock
cmp migration.flock plan.flock
```

The initial view emits tick zero. Each regular command advances one tick.
Use `step` to continue or select `scatter`, `regroup`, `glide` or `migrate`.
A selection persists until changed. Unrecognized lines also continue with the
previous mode. Send EOF to finish without emitting another row. For example,

```sh
printf 'scatter\nstep\nregroup\nglide\nmigrate\n' | ./flock-stdio
```

The sample clock rolls over after tick 4294967295. The host owns session
epochs. Save the epoch, positions, velocities, spatial index inputs and random
seed separately if you need to resume the entire simulation. The guest
checkpoint contains the tick and preset, with the last applied observation
when feedback is active.

## One policy with two platform wrappers

Import [the package](core/main.roc) and call `Flight.policy(tick, mode)` for a
typed record or `Flight.line(tick, mode)` for the wire representation. The
[native adapter](main.roc) binds [roc-stdio](../roc-stdio/README.md)
(`--target=x64musl`, built by `build.sh` via `../roc-toolchain.sh` and
`../roc-stdio/build-host.sh`) and maps one input line to one tick. The
[WebAssembly adapter](web/main.roc) binds [roc-web-wasm ABI v1](../roc-web-wasm/ABI.md)
(`--target=wasm32 --wasm-memory=8454144`, 14 `web_*` exports plus `memory`,
built and validated by `verify.sh`), ignores participant-zero host events such
as resizing, exports state as JSON and supports checkpoint restore. A malformed checkpoint
starts the initial migration. Avoid interpreting an imported checkpoint as
permission to take over a world.

The simulation host can choose native parallel ECS storage, SIMD movement or
a simpler reference loop. To compare implementations fairly, load the same
plan before timing. Record plan-generation and interprocess overhead separately
when running live. Only field updates are shared here. A backend must compare
its own positions and velocities to establish motion parity.

## Adaptive flight

A host can replace a `step` with one aggregate observation of the current tick.

```text
observe:tick:birds:occupied_cells:largest_cell:unordered_pairs:sum_vx:sum_vy
```

A sample stamped _t_ changes only the controls for _t+1_. Same-cell pairs
count each unordered pair once. This is a crowding proxy, independent of the
wrapped neighborhood query. When twice the pair count reaches the number of
birds, separation increases by two. On each axis, if the absolute velocity
sum reaches the bird count, the wind moves one unit against the drift. The
usual bounds still apply. An empty population keeps the base row.

For the [six-bird fixture](../flock-lab/examples/feedback.rs), cells 0, 1, 3
and 15 hold 3, 1, 1 and 1 birds. The following command yields
`FLOCK1 32 8 16 10 -5 5`. A regular step yields `FLOCK1 32 8 16 8 -4 4`.

```sh
{ for i in {1..31}; do echo step; done; echo observe:31:6:4:3:3:8:-12; } | ./flock-stdio | tail -1
```

Only send observations produced by the current host. The guest checks the tick
and numeric bounds, including a population cap of one million and a maximum
speed of 40 per component. A rejected observation repeats the current row
without advancing. Validate the expected output tick before moving entities.
The host checks the epoch before dispatch and starts a new epoch before tick
rollover. The WebAssembly wrapper accepts legacy `flight1` checkpoints and
preserves the most recent observation in `flight2` for an exact redraw.

### Run the comparison

From this directory, with stable Rust and the verification prerequisites below,

```sh
bash verify.sh
cd ../flock-lab
RAYON_NUM_THREADS=4 nix develop ../../ --command cargo run --locked --release --features roc --example feedback
```

The headless example starts from a synthetic post-tick-31 world. It drives
the same compiled guest from Bevy ECS, hecs, packed arrays and parallel
packed arrays. Each transfer at tick 127 moves the in-memory guest, epoch
and pending observation to the new host before the next command. The
browser guest is separately tested for snapshot restore into a new instance.
The harness compares all samples, controls and complete stable-ID-ordered
states at transfer and tick 256 with an uninterrupted packed flight. It also
permutes the fixture and checks invalid IDs, dimensions, epochs and ticks.

Each 10,000- and 100,000-bird run reports total microseconds over 225 steps.
Reduction includes clearing cell counts. Policy time includes encoding the
observation, one update and reading and validating the view. Movement includes
the neighborhood grid. Transfer includes copying, ordering, validation and
rebuilding the destination, excluding the subsequent equality check.
Each switched run spans two backends. These totals measure an itinerary and
cannot rank individual engines. All samples stay in memory. In the [native window](../flock-lab/README.md), press **F** to enable
feedback between explicit preset commands.

## Verification

`bash verify.sh` also needs Python 3, Node.js, and `wasm-tools`. It tests Roc policy examples,
builds both targets and drives the real browser WebAssembly runtime from Node.
It checks the native trace byte for byte against the fixture, then compares
WebAssembly output with both the fixture and native output. The second scenario
changes presets, sends a resize and restores the policy in a fresh guest before
resuming. A Node run exercises the WebAssembly interface without a display.

## Package API, checkpoint formats, and observation bounds

Verified against `core/Flight.roc`, `main.roc`, `web/main.roc`, `build.sh`, and `verify.sh`:

- **`Flight` module exports (`core/Flight.roc`)**: types `State` (`Session`) and `Controls`
  (`Rules`), session callbacks `start`, `advance`, `render`, `snapshot`, `restore`, and
  `as_json`, plus pure helpers `policy(tick, mode)` and `line(tick, mode)`.
- **Web guest `records` & `wants` (`web/main.roc`)**: `records` calls `Flight.as_json` and
  returns `{"tick":<u64>,"mode":"<preset>","feedback":1}`; `wants` returns `"{}"` (no
  capabilities requested; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).
- **Checkpoint wire formats (`Flight.snapshot` / `Flight.restore`)**:
  - `flight1:<tick>:<mode>` when no feedback observation is active (`0 <= tick <= 4294967295`,
    `mode` in `migrate|scatter|regroup|glide`).
  - `flight2|<mode>|<observe:...>` when feedback is active (`restore` validates the embedded
    observation and sets `tick = next_tick(sample.tick)`).
- **`observe:` validation invariants (`core/Flight.roc`)**: requires 8 colon-separated fields
  with `tick <= 4294967295`, `n <= 1_000_000`, `occupied <= n`, `peak <= n`, `|vx| <= 40 * n`,
  `|vy| <= 40 * n`; when `peak == 0` or `occupied == 0`, requires `n == 0` and `pairs == 0`;
  otherwise requires `occupied + peak <= n + 1`, `occupied * peak >= n`, and
  `peak * (peak - 1) / 2 <= pairs <= n * (peak - 1) / 2`.
- **Script CLI guards (`build.sh` / `verify.sh`)**: both scripts accept no arguments and exit
  with code `2` if any arguments are supplied.

## Nightly CI schedule

The `web-wasm` job in [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml)
runs `nix develop ./pkgs/id --command bash pkgs/id/examples/flock-roc/verify.sh`
on the nightly `17 7 * * *` (`07:17 UTC`) schedule and on `workflow_dispatch`
(60 min timeout on `web-wasm`). This workflow is inventoried in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
under Surface 4.
