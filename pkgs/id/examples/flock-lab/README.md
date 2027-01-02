# Flock Observatory

Run one [Roc steering policy](../flock-roc/README.md) on Bevy ECS, hecs, packed arrays or packed arrays with Rayon integration. Switch storage at a tick boundary while the flight continues. Open the same recorded session [offline in a browser](../flock-view/README.md).

## Fly it

Use stable Rust with the committed lockfile. Start in this directory. Linux windowed runs require an X11 display, keyboard support (libxkbcommon) and OpenGL. The comparison runner needs none of these.

```sh
nix develop ../../ --command cargo run --locked --release --features live -- --live --birds 10000 --ticks 256 --plan ../flock-roc/migration.flock
```

Press **1** for Bevy, **2** for hecs, **3** for packed or **4** for parallel. **Space** pauses. **Right** steps once while paused. **R** returns to the seed. **Esc** closes the window. It aims for 30 logical ticks per second, catches up at most four at a time, and loops the selected policy. Resizing and redraws leave the simulation clock independent. To bound drawing costs the window renders at most 24,000 stable IDs. The simulator moves every bird.

## Change engines while flying

Tap or click a numbered engine in the control strip or use the number keys. **Flat** is serial packed storage. **Par** runs packed motion in parallel. Add `ID_FLOCK_HANDOFF=prepared` to the launch command to prepare a spare engine in the background. The default `sync` path still constructs the destination on the display thread.

Watch the highlighted owner and the tick readout. The latest destination replaces any outstanding selection. Pick the highlighted owner to cancel. The pilot and controls stay on the current engine until the copy at a completed tick. Reset cancels the request. No movement or user command runs on the background worker.

The optional path estimates extra space as 4 MiB plus 192 bytes per bird and compares it to `ID_FLOCK_EXTRA_MIB` (default 256). This estimates admission cost only. The actual high-water mark includes the renderer, allocator and source. A preparation that takes more than eight simulation ticks or 750 ms leaves the original engine active. A slow allocation can finish and retire after refusal. Try a zero allowance to see the refusal without allocating a spare.

To compare the paths in a window after building the Wasm guest, run the following once each with `sync` and `prepared` at 10000, 100000 and 1000000 birds.

```sh
ID_FLOCK_TRACE=1 ID_FLOCK_HANDOFF=prepared nix develop ../../ --command cargo run --release --locked --features roc,cpu -- --live --workers 4 --backend packed --birds 10000 --wasm ../flock-roc/web/flock.wasm
```

The trace requests each of the twelve directed changes once. It exercises button coordinates, pauses, resizes and issues steering presets with feedback enabled. Each unpaused frame advances one tick to keep the scripts comparable. Times run to the next Macroquad frame return, including render and swap. Input times start at the frame that issues a preset. A switch frame is the interval ending with the new owner. Request latency includes intervening frames. Physical input delivery and display scan-out need separate tests. Peak Linux RSS is sampled before replaying every command on a serial reference and comparing every position and velocity.

## Steer the flight with the actual Roc guest

For live steering, build the [same browser module](../flock-roc/web/main.roc) with the pinned Roc and Zig tools, then open the window. From this directory on Linux x86-64 with the tools in the [Roc verification script](../flock-roc/verify.sh) available, run

```sh
bash ../flock-roc/verify.sh
nix develop ../../ --command cargo run --release --locked --features roc -- --live --birds 10000 --wasm ../flock-roc/web/flock.wasm
```

Press **S** to scatter, **C** to regroup, **G** to glide or **M** to migrate. The guest emits tick zero before it takes input. Later selections replace the pending command until the next logical step. A paused display can queue a command. Use **Right** to consume it on a single step. The new mode persists across storage switches. **R** rebuilds the guest and the flock from their initial state. Use a window at least 720 × 600 for the full key legend.

The optional `roc` feature shares the [Rust guest adapter](../roc-egui/src/guest.rs) with Study Cards and leaves its desktop widgets disabled. Each step calls the module once to update the model and reads one bounded `FLOCK1` view. Rust checks the expected tick and steering bounds before moving any entity. A trapped guest or invalid row stops the flight. The native window owns input, timing and presentation. The same Roc source owns the steering law on the terminal and web. A change of storage preserves the guest, with no serialization of individual birds through Wasm.

Use `--plan` for repeatable offline measurements and `--wasm` for interactive steering. The guest clock runs independently of the playback length, so omit `--ticks` with Wasm.

### React to the whole flock

Press **F** with the current Wasm module to toggle feedback. The switch
starts off. It appears only when the guest advertises `feedback: 1` in
its records. Older guests and recorded plans keep their usual controls.

Tick zero always uses the initial view. On subsequent logical steps,
the host counts all birds, including those outside the display budget.
Crowding increases separation and net drift steers the wind. An explicit
preset takes priority for that tick. Feedback resumes on the next step,
so turn it off if you want unassisted glide. Pausing holds the world still.
**Right** advances one step while paused. Storage switches preserve the
guest and toggle. **R** restarts with feedback off and clears pending input.

The [headless comparison](../flock-roc/README.md#adaptive-flight) uses the
same checked integer reduction and exercises the transfer boundary.

![The native flight at tick 140 with all 10,000 birds drawn and the parallel backend selected](evidence/roc-window.jpg)

[Captured on Fleet](https://github.com/dezren39/fleet/actions/runs/48912183832/job/150430129725) under Linux with software OpenGL. Keyboard input switched hosts, selected flight modes, paused and stepped. The paused frame shows the display refresh estimate. Use the headless timings below for movement throughput.

## Compare and replay

```sh
nix develop ../../ --command cargo test --locked
nix develop ../../ --command cargo run --locked --release -- --birds 100000 --ticks 256 --plan ../flock-roc/migration.flock
nix develop ../../ --command cargo run --locked --release -- --backend bevy --switch 60:hecs --birds 10000 --ticks 120 --plan ../flock-roc/migration.flock --record /tmp/demo.flock
```

The comparator checks every final position and velocity, ordered by stable ID. A fingerprint helps locate the right log. Tests additionally compare every tick through all 16 handoff pairs. A switch rebuilds the target store after 60 completed ticks in the example. It preserves the seed-derived trajectory. The time to copy and spawn is reported separately as `switch_us`. Large worlds may visibly pause.

Open [the viewer](../flock-view/index.html) from disk and select the new file. Existing files are never overwritten. The recording carries positions for display only. After ASCII `IDFLOCK1`, three little-endian u32 values give bird count, tick count and side. Each completed tick writes signed little-endian i32 x and y for each bird. Export is capped at 512 MiB. A simulation checkpoint also needs velocity and policy state.

The checked-in [migration trace](../flock-roc/migration.flock) works without a Roc installation. To author another flight, build `flock-stdio` as described in the policy directory and stream four decisions. The guest emits tick zero at startup and advances for each input line. The host validates the entire plan before stepping.

```sh
printf 'scatter\nstep\nregroup\nglide\n' | ../flock-roc/flock-stdio | nix develop ../../ --command cargo run --locked --release -- --ticks 5 --plan -
```

## How the comparison works

[Reynolds' flocking rules](https://www.red3d.com/cwr/boids/) inform a deliberately coarse approximation. Each 256-unit cell stores the previous tick's count, position sums and velocity sums. A wrapped 3×3 group supplies cohesion and alignment, including the observing bird. Separation pushes away from the occupied cell's own center. An isolated bird does not repel itself. Coincident birds can stay coincident. This model cannot resolve physical collisions.

Cell-relative integer coordinates keep sums bounded, even when a million birds share one cell. The two traversals and field resolution cost O(birds + cells) per tick. The [Bevy](https://docs.rs/bevy_ecs/0.19.1/bevy_ecs/world/struct.World.html) and [hecs](https://docs.rs/hecs/0.11.2/hecs/struct.World.html) paths use one archetype and single-threaded queries. Packed uses separate position and velocity arrays. Parallel distributes only the final integration pass. A full Bevy app, changes to archetypes, networking, graph lookups, rendering and guest startup are outside this comparison.

The lab owns a transient projection. One possible durable representation is a seed, versioned policy, ordered commands and occasional checkpoints. No per-bird writes, network service or account are needed here.

## Measurements

For equal CPU budgets and the optional live worker setting see [the matched comparison](MATCHED.md).

```sh
nix develop ../../ --command cargo build --release --locked
RAYON_NUM_THREADS=4 python3 -I measure.py
```

The script first checks equality at each scale, then rotates the starting backend over three runs. Each number below pairs median **million bird updates/s** with the median of three **p95 tick times in ms**. Timed sections include field clearing, accumulation, resolution and movement. They exclude process and host startup, plan loading, storage migration, recording, snapshots, checksums and display.

|     Birds | Ticks |       Bevy ECS |           hecs |         Packed |       Parallel |
| --------: | ----: | -------------: | -------------: | -------------: | -------------: |
|    10,000 |   120 |  47.65 / 0.222 |  49.01 / 0.216 |  51.65 / 0.206 |  53.79 / 0.208 |
|   100,000 |   120 |  44.66 / 2.292 |  44.87 / 2.273 |  47.26 / 2.161 |  54.94 / 1.895 |
| 1,000,000 |    48 | 25.89 / 40.308 | 26.41 / 39.373 | 27.12 / 37.997 | 41.06 / 24.737 |

The [first Fleet sample](https://github.com/dezren39/fleet/actions/runs/48910642822) ran on Intel(R) Xeon(R) 6975P-C, 4 logical CPUs, four Rayon threads and seed 7. See [all 36 samples and build identifiers](evidence/2026-12-12-a.ndjson). The measurement finished before that job stopped in a separate X11 smoke test due to a missing keyboard library.

The [second sample](evidence/2026-12-12-b.ndjson) on the same CPU model and four logical CPUs measured 26.45, 26.03, 27.32 and 40.69 million bird updates/s respectively at one million birds. Bevy and hecs traded places. The parallel path recorded 24.891 ms median p95. [Fleet](https://github.com/dezren39/fleet/actions/runs/48911355421) also opened the native window, migrated all four hosts, compared canonical state and read the displayed pixels. An independent repository-wide registry check later reported 11 uncovered suites outside this example.

At one million birds the parallel path was the only one whose median p95 in the first run fit a 33.33 ms simulation budget. A render loop and networking still need their own time. Treat these numbers as a starting point for [equal-thread comparisons](https://github.com/developing-today/code/issues/22796), [membership churn](https://github.com/developing-today/code/issues/22771) and [device qualification](https://github.com/developing-today/code/issues/21853). They apply to this model and runner.

## CLI flags, feature gates, and validation limits

Verified against `Cargo.toml` (`id-flock`, Rust edition 2024) and `src/main.rs`:

- **Cargo features**: `live` (`dep:macroquad`), `cpu`
  (`bevy_ecs/multi_threaded`, `dep:bevy_tasks`), and `roc` (`live`,
  `dep:id_roc_web_guest`).
- **Flags and defaults**:
  - `--help`: prints the CLI usage synopsis.
  - `--seed <U64>`: RNG seed (default `7`).
  - `--birds <N>`: bird count, default `10000` (valid range `1..=1_000_000`).
  - `--ticks <N>`: simulation ticks, default `120` (valid range `1..=65536`).
  - `--backend <NAME>`: selects a backend (`bevy`, `hecs`, `packed`,
    `parallel`, or `compare`).
  - `--workers <1|2|4>`: worker thread count (`1`, `2`, or `4` only);
    requires `--features live,cpu` with `--live`.
  - `--sample`: feature-gated on `cpu`; runs `hosts::matched::sample`.
  - `--wasm <FILE>`: requires `--features roc` with `--live` and cannot be
    combined with `--plan` or `--ticks`.
  - `--plan <FILE|->`: loads a plan file or stdin (`-`), capped at 4 MiB
    (`4_194_304` bytes).
  - `--switch <TICK:BACKEND>`: requires `0 < tick < ticks` and an explicit
    single `--backend` (not `compare`) in headless mode (not `--live`).
  - `--record <FILE>`: requires an explicit single `--backend` (not
    `compare`) in headless mode (not `--live`) and enforces a 512 MiB cap
    (`20 + 8 * birds * ticks <= 512 * 1024 * 1024`).

## Host ABI & Platform Contract

- With `--features roc`, `Pilot::open` (`src/pilot.rs`, enforcing a 16 MiB
  module byte limit) loads an import-free `wasm32` guest via the shared
  `id_roc_web_guest` adapter
  ([`../roc-egui/src/guest.rs`](../roc-egui/src/guest.rs)) targeting
  [`roc-web-wasm` ABI v1](../roc-web-wasm/ABI.md)
  ([`../roc-web-wasm/platform.roc`](../roc-web-wasm/platform.roc)).
- Binds the 9-export subset (`memory`, `web_abi_version`, `web_init`,
  `web_alloc`, `web_free`, `web_update`, `web_records`, `web_view`, and
  `web_out_len`) under `wasmi` limits of 64 MiB linear memory, 500 million fuel
  units per call group, 256 KiB input, and 1 MiB output caps; leaves
  `web_layout`, `web_wants` (governed by
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)),
  `web_snapshot`, `web_restore`, `web_error_ptr`, and `web_error_len` unbound.
- Offline `--plan` traces generated by `flock-stdio` instead target the native
  `x64musl` and `arm64musl` 3-callback stdio platform
  ([`../roc-stdio/platform.roc`](../roc-stdio/platform.roc),
  [`../roc-stdio/README.md`](../roc-stdio/README.md)), distinct from both Wasm
  ABI v1 contracts.

## Schedule Registry

Nightly CI runs `cargo test --locked --manifest-path ./pkgs/id/examples/flock-lab/Cargo.toml`
and `bash pkgs/id/examples/flock-lab/check-recordings.sh` via
[`.github/workflows/id-bench.yml`](../../../../.github/workflows/id-bench.yml)
(**Surface 4**, `17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`,
`60`–`90` min per-job timeouts with `60 min` on the default benchmark job, `#17379`). Tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
(with producer patch exchanges governed by [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md));
update the registry whenever the schedule or benchmark coverage changes.
