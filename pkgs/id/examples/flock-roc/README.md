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

The initial view emits tick zero. Each input line advances one tick.
Use `step` to continue or select `scatter`, `regroup`, `glide` or `migrate`.
A selection persists until changed. Unrecognized lines also continue with the
previous mode. Send EOF to finish without emitting another row. For example,

```sh
printf 'scatter\nstep\nregroup\nglide\nmigrate\n' | ./flock-stdio
```

The sample clock rolls over after tick 4294967295. The host owns session
epochs. Save the epoch, positions, velocities, spatial index inputs and random
seed separately if you need to resume the entire simulation. The guest
checkpoint contains only the tick and preset.

## One policy with two platform wrappers

Import [the package](core/main.roc) and call `Flight.policy(tick, mode)` for a
typed record or `Flight.line(tick, mode)` for the wire representation. The
[native adapter](main.roc) maps one input line to one tick. The [WebAssembly
adapter](web/main.roc) ignores participant-zero host events such as resizing,
exports state as JSON and supports checkpoint restore. A malformed checkpoint
starts the initial migration. Avoid interpreting an imported checkpoint as
permission to take over a world.

The simulation host can choose native parallel ECS storage, SIMD movement or
a simpler reference loop. To compare implementations fairly, load the same
plan before timing. Record plan-generation and interprocess overhead separately
when running live. Only field updates are shared here. A backend must compare
its own positions and velocities to establish motion parity.

## Verification

`bash verify.sh` also needs Node.js and wasm-tools. It tests Roc policy examples,
builds both targets and drives the real browser WebAssembly runtime from Node.
It checks the native trace byte for byte against the fixture, then compares
WebAssembly output with both the fixture and native output. The second scenario
changes presets, sends a resize and restores the policy in a fresh guest before
resuming. A Node run exercises the WebAssembly interface without a display.
