# One Roc core across native GUIs and simulation engines

December 11, 2026 experiment plan · Results updated December 12

Can a learner review the same deck offline in a terminal, a browser and a native window? Can a flock switch to a faster engine or survive a network handoff without changing its next committed tick? The first question tests interaction semantics. The second tests state ownership. Both need an observable boundary between the Roc program and the platform.

The source baseline is [e5257225](https://github.com/developing-today/code/tree/e5257225e5c8dfe5d470f5b742504c83afbd6176/pkgs/id). The experiments below have separate work items. A proposed target needs a passing run before it can enter the [app witnesses](../reference/app-witnesses.md). Read this alongside [platform composition](research-platform-composition.md), [Roc programs](roc.md) and the [five-year roadmap](five-year-roadmap.md).

## December 12 results

Treat the original December 11 experiments below as hypotheses. Use these results to choose the next run. Keep each comparison conditional on the original workload and host.

| Decision | Measured result | Next experiment |
| --- | --- | --- |
| Which Rust GUI can host Study Cards? | [#22814](https://github.com/developing-today/code/pull/22814) switches between Study Cards and Checklist in egui. [#22791](https://github.com/developing-today/code/pull/22791) runs Study Cards in Iced. A Launchpad preview exercises a different host. | Review the [Slint branch](https://github.com/developing-today/code/issues/22770#issuecomment-7648319320) before repeating its font setup. Reuse the [#24341](https://github.com/developing-today/code/issues/24341) fixture. Check focus, a grade, a hidden answer and a restart across all three. |
| Which ECS should own a changing flock? | [#24325](https://github.com/developing-today/code/pull/24325) ran 96 processes. At 10,000 entities and 1% replacement Bevy and Shipyard ranges overlap. At 10% Shipyard had the lowest full tick cost and Flecs the quickest group query. | Review [#24351](https://github.com/developing-today/code/pull/24351) and [#24359](https://github.com/developing-today/code/pull/24359). Vary export interval and group cardinality separately. Restore off a checkpoint boundary. Measure sorting, cache rebuilds, mutation, query, rendering and total update independently. |
| Should an engine switch prepare in the background? | [#24330 results](https://github.com/developing-today/code/issues/22829#issuecomment-7658920769) matched replay across 72 switches. At one million birds the worst virtual frame gap fell from 102.176 to 56.979 ms, while median time from request to the new owner rose from 63.402 to 93.309 ms. | Neither maximum meets 33.3 ms. Keep synchronous switching as the default. Measure input to physical display, ownership delay and refusal under memory pressure in [#22829](https://github.com/developing-today/code/issues/22829). |
| Is WebGPU ready? | [#24322 results](https://github.com/developing-today/code/issues/22772#issuecomment-7658794780) matched all four integer components across eight cases and exercised device loss. At 50,000 birds and 128 lanes SwiftShader averaged 7.702 ms for the device interval and 3.987 ms for the CPU step. | The intervals overlap other work. Keep the CPU authoritative. Repeat on physical adapters under [#22772](https://github.com/developing-today/code/issues/22772) with transfer, drawing, memory limits and recovery included. |
| Should a typed component replace the core Wasm guest? | [#24332 results](https://github.com/developing-today/code/issues/22774#issuecomment-7659025187) matched 1,024 steering rows at 1, 64 and 256 rows per outer call. The adapter still calls the guest once per tick. Setup and compilation took 1.361 seconds on one debug host. | Keep the core path. In [#22774](https://github.com/developing-today/code/issues/22774) compare cold and cached startup, live control latency and offline throughput on an independent consumer. Reject unsupported geometry. |

Use [#23368](https://github.com/developing-today/code/pull/23368) for fixed-step contact tests. Compare each physics solver against its own continuation and explicitly refuse an unsupported transfer under [#22773](https://github.com/developing-today/code/issues/22773). For multiplayer, replay [#22088](https://github.com/developing-today/code/issues/22088) across a lost connection before assigning simulation authority to a peer. A local engine switch cannot establish that two machines agree about the current writer.

## Choose the smallest boundary that preserves the app

In `pkgs/id/apps/study`, the program, stdio and web entry points import `core.App` and use `App.State`. The first and third expose `App.program`. The terminal exposes `App.stdio_program`. The web Wasm platform requires `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot` and `restore`. That gives us a working example of the first approach and a concrete interface to test the second.

| Approach | What to keep identical | How to test the difference |
| --- | --- | --- |
| Shared Roc library, thin platform entries | Core sources, state schema, actions and transition results | Compile each entry with its own [platform](https://www.roc-lang.org/docs/main/langref/platforms/). Compare normalized results after each action and after a cross-host restore. |
| One packaged core Wasm module | Guest digest, action encoding and exported records | Load the web guest in a native Wasmi host. Run the browser oracle and the host against the same deck. Compare records before laying out widgets. |
| Optional host acceleration | Requested policy, logical ticks, identifiers and replay rules | Negotiate hardware limits and permissions at startup. Choose a kernel only from the granted set. Exercise denial, loss and recovery on a CPU-only run. |
| Build-selected specialization | Public action vocabulary and schema version | Select a small entry module and host features in the build manifest. Record both build digests. Test feature on, off and missing. This requires no new Roc conditional syntax. |
| Typed component adapter | Tick-plan values and rejection behavior | Compare a core module and a [WIT world](https://component-model.bytecodealliance.org/design/worlds.html) implemented by a wrapper. Measure the wrapper as a separate cost. |

The [component experiment](https://github.com/developing-today/code/issues/22774) follows the existing [guest boundary decision](https://github.com/developing-today/code/blob/e5257225e5c8dfe5d470f5b742504c83afbd6176/doc/2026-11-01_design_id788.md). Preserve the shell's `ClientFrame` and `ServerFrame` protocol. Give the wrapper one bounded export for up to 256 tick plans, with no ambient file or network imports. Reject unknown versions, invalid gains, noncontiguous ticks and oversized ranges before allocation or mutation. Use [Wasmtime's component runtime](https://docs.wasmtime.dev/api/wasmtime/component/index.html) as a separate test host. Measure cold start, warm calls, copies, memory and artifact size against core Wasm in the same runtime where possible. Only adopt a new packaging path if a second host needs the typed interface and its cost fits that host's budget.

## A useful GUI comparison

Start with [Study Cards in egui](https://github.com/developing-today/code/issues/22763). The [Rust adapter](https://github.com/developing-today/code/pull/22777) exposes `id_roc_web_guest` from package `id-study-egui`. Set `default-features = false` on that dependency to omit the windowing stack in [Iced and Slint](https://github.com/developing-today/code/issues/22770). A presenter reads `web_records` and sends action strings. Keep scheduling, grading, card selection and the day counter inside Roc.

1. Load the SI-prefix deck. Choose next, reveal, remember, next, reveal, miss, advance day and next. Save the ordered visible records and available actions at every step.
2. Move a snapshot after the first grade to another host. Replay the suffix. Compare the next card, due counts and available grades. Run a stale action twice and check the same rejection or transition as the reference.
3. Check keyboard-only navigation, focus after replacement, screen-reader labels, touch target size, text scaling, a long translation and a narrow window. Capture the accessibility tree and input trace separately from the record comparison.
4. Force software rendering, then deny the optional acceleration capability. Record startup to first usable card, p95 input to visible change, idle CPU, peak memory and installed size. Record headless and physical display evidence separately.

| Candidate | What it buys | First risk to isolate |
| --- | --- | --- |
| [egui](https://github.com/emilk/egui) | Immediate-mode card and engine inspector in Rust | A repaint must never issue another grade. |
| [Iced](https://docs.rs/iced/latest/iced/) | Messages, tasks and views map closely to an action loop | Cancel stale completions after switching decks or restoring a snapshot. |
| [Slint](https://docs.slint.dev/latest/docs/rust/slint/platform/software_renderer/) | Declarative widgets and a software rendering option | Measure dirty regions, font storage and display buffers before picking an ESP32 board. First replay a bounded projection from a phone or laptop on the board. |
| Existing Bevy reference shell | Scene-integrated UI for a running simulation | Reuse the field visibility and presentation-token rules in `crates/id-native-shell/src/form.rs`. Verify stale submission and rejection followed by re-presentation. |
| [Macroquad](https://docs.rs/macroquad/latest/macroquad/) | Lightweight 2D viewer with a game loop | Compare frame pacing and input latency at identical draw counts. Keep a text inspector for users who cannot see the animation. |
| [Rerun](https://rerun.io/docs/concepts/logging-and-ingestion/timelines) | Scrubbable engineering view over selected trajectories | Label samples by logical tick and separate wall-clock time. Confirm the observer can disconnect without slowing the simulation. |

### Earlier Roc ideas worth preserving

The [original survey](roc.md) records several distinct ideas. The repository pin here is `nightly-2026-10-04-130536d`. None of the following upstream projects has a compatibility receipt for that pin in this comparison.

* [Action-State GUI](https://lukewilliamboswell.github.io/roc-ray-experiment/) and the [ball physics example](https://lukewilliamboswell.github.io/roc-ray-ball-physics/) are historical Zig and raylib experiments. Recover the separation of frame input, state transition and drawing. Test a new [RocRay 0.14.0](https://github.com/lukewilliamboswell/roc-ray/releases/tag/0.14.0) viewer independently. Its 2D drawing path leaves collision and scene ownership to the app or another engine.
* [roc-gui](https://github.com/lukewilliamboswell/roc-gui) experiments with a GPUI host. Reuse its idea of timing the UI representation boundary. Measure parsing and widget reconciliation separately from Roc evaluation. The [legacy list](https://github.com/lukewilliamboswell/roc-awesome/blob/main/LEGACY_ROC.md) places roc-iced on an older compiler path. A modern Rust Iced presenter can consume records directly.
* [roc-signals](https://github.com/lukewilliamboswell/roc-signals) explores reactive browser updates and workers. Diff one changed card against a full record refresh. [roc-native-android](https://github.com/lukewilliamboswell/roc-native-android) explores Kotlin, JNI and native widgets. Verify pause, rotation, process loss and restore on hardware before claiming mobile support.
* [roc-tui](https://github.com/lukewilliamboswell/roc-tui) is archived in favor of roc-ansi. Preserve its keyboard interaction ideas in the existing terminal host. Compare the same semantic actions even when a narrow terminal needs extra navigation.

## Find where each engine wins

The [earlier ECS investigation](https://github.com/developing-today/code/blob/e5257225e5c8dfe5d470f5b742504c83afbd6176/doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md) recommends dense long-lived motion fields, sparse high-churn tags and separate relationship indexes. That is a workload hypothesis. The [signed performance profiles](../design/platform-performance-class.md) exercise 256 entities for 16 velocity updates. Those measurements cover neither neighbor search nor presentation and cannot rank ECS libraries.

Start with [Reynolds' local flocking rules](https://www.red3d.com/cwr/boids/). Let [Roc](https://github.com/developing-today/code/issues/22762) choose integer steering gains and wind once per tick. The [engine](https://github.com/developing-today/code/issues/22767) owns the hot arrays, grid, movement and wrapping. One call per tick or bounded batch keeps the guest crossing independent of population size. Record the policy digest and accepted tick plan so that a replay can distinguish a policy change from an engine error.

| Workload | Baselines and challengers | Failure that rules out an authoritative backend |
| --- | --- | --- |
| Uniform motion, then a single dense cluster | Serial and parallel packed arrays, hecs and Bevy ECS | Changing thread count or spawning order changes an entity's position or velocity. |
| [Changing groups](https://github.com/developing-today/code/issues/22771) | [Bevy tables and sparse sets](https://docs.rs/bevy_ecs/latest/bevy_ecs/component/enum.StorageType.html), [Shipyard](https://docs.rs/shipyard/latest/shipyard/) and [Flecs relationships](https://www.flecs.dev/flecs/Relationships.html) via [Rust](https://docs.rs/flecs_ecs/latest/flecs_ecs/) | A recycled ID retains an old relationship or a sorted-map oracle disagrees after restore. |
| [GPU compute](https://github.com/developing-today/code/issues/22772) | CPU oracle and [WebGPU](https://www.w3.org/TR/webgpu/) ping-pong buffers informed by the [boids sample](https://webgpu.github.io/webgpu-samples/?sample=computeBoids) | Device loss, order-dependent reductions or overflow change the next acknowledged tick. Keep a divergent kernel display-only. |
| [Contacts and sleep](https://github.com/developing-today/code/issues/22773) | [Rapier](https://rapier.rs/docs/user_guides/rust/determinism/) and [Avian](https://docs.rs/avian2d/latest/avian2d/) with fixed timesteps and the same impulses | A restored run diverges from an uninterrupted run of the same solver, including contacts, sleep and emitted events. Compare invariants across different solvers. |

### Run a comparison that can change a decision

1. Pin source, lockfile, compiler, release flags, CPU, worker count, memory limit, graphics adapter, driver and random seed. Check a tiny case with a simple reference implementation. Include zero agents, coincident agents, a wrap boundary and a velocity limit. Define integer widths, overflow behavior and tie-breaking before parallelizing.
2. Compare 10,000 and 100,000 entities, then one million where memory allows. Record the admitted population. Specify grid dimensions and bound work per occupied cell. An exact all-neighbor search can still become quadratic in a cluster. If using a capped sample, fix its order by stable identity and give the approximation a distinct ruleset.
3. Replay one input tape at 0%, 1% and 10% membership churn per tick. Measure initialization, spawn and removal, index maintenance, neighbor queries, updates and canonical export separately. Include binding calls and copies. For GPU runs check [adapter limits](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html) before allocation and include upload, synchronization and checkpoint readback.
4. Warm up, then shuffle backend order within each seed and repeat in fresh processes. Preserve raw samples and report median, p95 tick latency, peak memory and completed ticks per second. Separate the no-draw path from input-to-display measurements. At 60 Hz the whole tick has about 16.7 ms, including scheduling and I/O.
5. Compare canonical state ordered by stable identity, including velocities, after each small-case tick and at large-case checkpoints. Compare the next 100 ticks after migration. Reject a faster implementation on the first unexplained difference. If measurements overlap, keep the simplest working backend and publish the uncertainty.

### Inspect one flight two ways

Use a checkout that includes the [Roc migration trace](https://github.com/developing-today/code/pull/22776), the [Rust lab and optional Macroquad window](https://github.com/developing-today/code/pull/22780) and the [browser player](https://github.com/developing-today/code/pull/22775). The following commands start at the repository root. Run builds and headless comparisons through Fleet. The window needs an interactive graphical desktop.

```sh
cd pkgs/id/examples/flock-lab
plan=../flock-roc/migration.flock
cargo run --locked --release -- --backend compare --birds 10000 --ticks 256 --plan "$plan"
cargo run --locked --release -- --backend bevy --birds 10000 --ticks 256 --plan "$plan" --record flight.bin
cargo run --locked --release --features live -- --live --backend bevy --birds 10000 --ticks 256 --plan "$plan"
```

Choose an unused output path for each capture. Open `pkgs/id/examples/flock-view/index.html` and load `flight.bin` from the lab directory. Inspect a single bird before and after the flock converges. The initial synthetic preview is separate from the exported data. The live command runs the simulation again and requires `--live` first. Both paths use the same policy file. Omitting `--plan` selects the host's default rules.

## Separate the viewing stream from recovery

The [flock viewer](https://github.com/developing-today/code/issues/22765) needs only positions. Two 32-bit coordinates for one million birds cost 8 MB per frame, or 480 MB/s at 60 frames per second before headers. Prefer a bounded viewport, sampled trails or a lower display cadence. Continue every authoritative tick. A position recording cannot restore velocity, stable identity, the policy cursor or stochastic state.

The existing `crates/id-bevy-bridge` uses `IdEntityMap`, `BridgeSchema` and `JournalSet` to project session state while keeping local entities separate. Follow the [simulation and journal split](https://github.com/developing-today/code/issues/21542). Persist ordered inputs, durable outcomes and bounded checkpoints. Keep transient draw buffers local.

For [server and peer handoff](https://github.com/developing-today/code/issues/22766), inject a disconnect just before commit, just after commit and before the acknowledgement arrives. Transfer the last committed epoch, tick, state digest, policy and solver versions, pending ordered inputs and deduplication receipts. Require a committed authority change before accepting the successor's writes. Reject late writes from the old epoch. When a partition prevents that decision, show pending actions and keep local previews speculative. Rejoin the original server and assert one durable outcome per input. A missing solver cache may require replay from an earlier checkpoint or refusal to transfer.

Use [indexed Turso reads](https://github.com/developing-today/code/issues/22764) for authorized summaries and checkpoint cursors. A useful Atlas query would find runs that sustained 100,000 entities under a given memory budget on a comparable machine. Index only approved run metadata and a reference to the evidence. Keep private session payloads out of search. Measure rows read per page, writes per checkpoint, stale results after permission changes and writes during an idle session. A disconnected device must still open a local replay.

## Five decisions through 2031

| Target year | Decision and prerequisite | Stop or fall back when |
| --- | --- | --- |
| 2027 | Publish a Study Cards action corpus and a flock input tape. Qualify the first Rust GUI and a CPU reference on Fleet. | A host needs a fork of the grading rules or cannot reproduce a saved session. |
| 2028 | Add a second GUI and measure mutation-heavy worlds. Select by user task, accessible interaction, update latency and memory. | A dependency adds maintenance without a distinct capability or measured benefit. |
| 2029 | Test a typed component consumer and physical GPU recovery independently. | An adapter needs ambient privileges or falls outside the target's memory or latency budget. |
| 2030 | Exercise a real mobile device, a constrained display and a server-to-peer-to-server transfer under loss. | A platform cannot recover accepted actions or identify the current authority. Keep it a viewer. |
| 2031 | Replay archived inputs and snapshots against upgraded runtimes and solvers. Publish compatible combinations and a migration path per retired host. | An old fixture fails. Retain the last verified reader and isolate incompatible rules under a new version. |

These are review dates. Independent probes can start as soon as their input fixture exists. Attach the exact revision, Fleet command, raw output, hardware limitations and first divergent tick to the owning issue. Revisit the choice when the workload changes.
