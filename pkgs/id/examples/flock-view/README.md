# Flight Simulator

Open [Flight Simulator](https://id-launchpad.developing-today.workers.dev/try/flight/) or the [offline HTML edition](https://id-launchpad.developing-today.workers.dev/try/flight.download). Both run the same simulation. Drag a center to change the flight path. Drag the flag to relaunch the selected flock. Choose **Positions** for exact coordinates. **Route** visits centers in order, **Split** distributes birds across them, and **Orbit** follows the selected radius. Flock behavior adjusts attraction, cohesion, alignment, separation and the initial spread.

Each scene supports up to 32 flocks, 32 centers per flock and one million birds overall. Those are input and memory limits. Throughput depends on the device. The engine advances all birds even when the Canvas fallback samples the drawing. A worker advances large flocks without blocking the controls, including a single paused step. Step is disabled until the in-flight frame is committed or discarded; editing, resuming playback or opening the save dialog discards a pending frame.

Birds in every flock share a single 2D airspace. If the next position would overlap a body, the bird slides around its neighbor or brakes. Wings can cross. **Separation** adjusts the flock's preferred spacing, while the body constraint stays active even at zero. Dense starts spread out to make room. Body size scales with the scene population. In very large flights, several bodies can share one display pixel. Contacts are resolved at tick boundaries, so a very fast bird can pass through another between samples.

Use **Save** for a named local snapshot and **Flights** to load it. Recovery snapshots are automatic. Browser file export and import use the .idsky format with positions, velocities, settings, phase and checksum. The Android in-app player supports local saves. Browser and app storage are separate.

For the Fleet check, run `node stage-flight.mjs built/try` from `pkgs/id-explorer` with the starter toolchain. Use `node --test ../id/examples/flock-view/simulator/*.test.mjs` for the physics and save tests. With Chromium and playwright-core available, run `node ../id/examples/flock-view/simulator/check-flight.mjs "$PWD/built/try"` to check touch, animation, reload, and offline resumption.

# Flight recorder

Open [index.html](index.html) directly in a modern browser. The static viewer reads
a local recording through **Open file** or drag and drop. The first flight is a
deterministic synthetic illustration. Its performance says nothing about ECS tick rates.

## One portable HTML file

From this directory, build the Roc guest as described below. Then use Bun
to bundle the guest, live flight, and player into a new file.

```sh
bash ../flock-roc/verify.sh
bun standalone.mjs /tmp/Flight.html
```

Open **Flight.html** directly in a recent browser with WebAssembly enabled.
There is no server or installation requirement for the recipient. Use **Save**
before switching to **Open player**, then select the downloaded recording.
Use **Fly live** to start a fresh flight. Mobile file previews can suppress
JavaScript. Open the file in a browser that supports local HTML execution.

`bash verify-live.sh` checks both the staged site and the single file with
the same native reference. It uses offline Chromium with a desktop viewport
and an emulated phone for the file. Real phone download behavior depends on
the browser and the operating system.

## Fly live in a browser

[Live flight](live.html) runs the same compiled [Roc policy](../flock-roc/web/main.roc)
as the [native window](../flock-lab/README.md). Serve the multi-file version over HTTP. The recording
player still works from disk without Wasm or a web server.

From this directory, use the pinned [Roc toolchain](../flock-roc/README.md),
Zig 0.16, Node, wasm-tools and Python 3 on x86-64 Linux. The staging script
creates a new directory containing only the static browser assets.

```sh
bash ../flock-roc/verify.sh
bash stage.sh /tmp/id-flight
python3 -m http.server --bind 127.0.0.1 --directory /tmp/id-flight 8080
```

Open [Live flight](http://127.0.0.1:8080/flock-view/live.html).
On a touch device, use the same buttons or tap the sky to pause and resume.
To host on another device, serve the staged directory from a static server
with JavaScript MIME types for `.mjs`. Flights stay on the device.

- **M** migrates, **S** scatters, **C** regroups and **G** glides.
  The last selection takes effect on the next command. The first movement
  always uses the initial migration row from Roc.
- **F** or **Feedback** lets Roc adapt steering to crowding and net velocity.
  It starts off and resets off. A preset takes priority for one tick. On
  other steps the host sends [one aggregate observation](../flock-roc/README.md#adaptive-flight)
  of the last completed movement. The control is disabled for older guests.
- **Space** toggles flight when the sky has focus. **→** steps when paused.
  **R** resets the guest, the seed and the recording. Changing the bird
  count also resets. The page starts paused with reduced motion and pauses
  when hidden. The clock targets 30 ticks per second, up to four per redraw.
- **Save** downloads up to 120 recent ticks as IDFLOCK1. **Open player**
  navigates away from the live simulation. Save first to keep the flight.

The browser implements the integer movement in [model.rs](../flock-lab/src/model.rs)
using typed arrays on the main thread. Roc generates one bounded steering row per
tick. Every bird moves and is drawn. At 50,000 birds trails sample every fifth
bird and the ring of previous positions takes 48 MB before download. Select
1,000 birds for slower devices. Throughput depends on rendering and device.

### Check native and browser agreement

After building the guest and installing the browser tools below, run
`bash verify-live.sh` with stable Rust and Bun. The script compares every
position and the entire file header from Chromium with a native Bevy-to-hecs
recording over 120 steps at 10,000 birds. The inputs cover all four presets.
It also checks rolling export, touch, keyboard, the player round trip and a
missing module. The recording omits velocities, so the comparison covers
positions only.

## A flight across two engines

![The final frame of a 10,000-bird flight after a Bevy to hecs switch](bevy-hecs.jpg)

This is the final frame of a recorded run with seed 7. The
[Roc steering plan](https://github.com/developing-today/code/blob/5519bd12bd0160c9bc5d2125e22f92a278a66c2b/pkgs/id/examples/flock-roc/migration.flock)
drives the [Rust simulator](https://github.com/developing-today/code/tree/770d475df25399fa6f04522ae04425ebe9023257/pkgs/id/examples/flock-lab).
Bevy ECS executes the first 60 ticks and hecs executes the next 60.
The [Chromium run](https://github.com/dezren39/fleet/actions/runs/48910194868/job/150423322018)
checked bird 1's X and Y against the recorded bytes on frames 1, 60, 61 and 120.
The screenshot comes directly from that run.

From a checkout containing all three examples, choose a new output path.
The recorder refuses to replace an existing file.

```sh
cd pkgs/id/examples/flock-lab
cargo run --release -- --birds 10000 --ticks 120 --seed 7 \
  --plan ../flock-roc/migration.flock --backend bevy --switch 60:hecs \
  --record /tmp/demo.flock
```

Open the file, choose **Long** flight trails and scrub to frame 120. At the pinned revisions,
the 9,600,020-byte recording had SHA-256
`9237ec3c23f74f3be12ab5b088b2aa40654b49c702691b37a966d37c3c43613e`.

## Inspect a flight

- Press Space to play or pause. Step with the arrow keys or drag the timeline.
  The frame and bird numbers start at one. Playback wraps and defaults to 30
  frames per second at 1×. A capture carries no time base.
- Tap a bird or type its number. The inspector displays its original integer
  coordinates. The amber path covers up to 36 previous frames and breaks at
  toroidal boundaries. A stable bird index must identify the same entity across frames.
- Every bird is drawn at its current position. For dense flights the viewer
  samples historical trails to bound drawing work. At high density multiple
  birds can share a pixel. Use numeric selection to disambiguate them.
- New files open paused. The synthetic preview respects reduced motion.
  A malformed recording leaves the previous flight intact.

## Recording layout

The eight ASCII bytes `IDFLOCK1` precede three unsigned little-endian 32-bit
values for bird count, frame count and square world width. Each frame stores
a signed little-endian 32-bit X and Y for each bird in stable index order.
Coordinates are in the half-open interval from zero to the world width.
The origin is top left. The viewer accepts at most 512 MiB, one million birds,
one million frames and a width of 2³¹. All dimensions must be positive.
The browser retains the whole file in memory to support random access.
For memory-constrained devices, record a shorter flight.

## Verification

On a Fleet runner from the repository root, use the existing pinned browser tools.

```sh
cd pkgs/id/e2e
bun install --frozen-lockfile
bun ./node_modules/@playwright/test/cli.js install --with-deps chromium
cd ../examples/flock-view
bun check-browser.cjs
```

Set `FLOCK_CAPTURE` to the absolute path of a real recording to exercise it
alongside the synthetic fixtures. The Chromium scenario checks the rendered
pixels, a 100,000-bird input, playback, seeking, selection and narrow layout.
It writes desktop and phone screenshots to the runner's temporary directory.

## `.idsky` save layout and live browser bounds

Verified against `simulator/saves.mjs` and `flock.mjs`:

- **`.idsky` binary format (`simulator/saves.mjs`)**: 16-byte header
  consisting of the 8-byte ASCII signature `IDSKY001`, a little-endian
  `u32` CRC32 of bytes `[12..]` at offset 8, and a little-endian `u32`
  4-byte-padded UTF-8 JSON metadata length at offset 12 (capped at
  `128 * 1024` bytes / 128 KiB). Space-padded JSON (`flocks`, `selected`,
  `rate` in `{0.25, 0.5, 1, 2}`, `trails`, `guides`, `tick`) precedes
  little-endian `f32` `(x, y, vx, vy)` tuples (16 bytes per bird,
  `|vx|, |vy| <= 1000`), with total file size capped at
  `MAX_BYTES = 16 + 128 * 1024 + MAX_BIRDS * 16`.
- **Live browser engine (`flock.mjs`)**: `Flock(count, seed = 7n)`
  enforces integer bird counts in `1..=50000` (`CELL = 256`, initial
  velocities in `-20..=20`, speed clamped to `40`). `parseRow(line, tick)`
  requires `line.length <= 96`, exact `FLOCK1 <stamp> <cohesion>
<alignment> <separation> <windX> <windY>` syntax with
  `stamp === (tick >>> 0)`, steering weights `<= 16`, and
  `|windX|, |windY| <= 8`. `observation(stamp)` formats
  `observe:<stamp>:<birds>:<occupied>:<peak>:<pairs>:<vx>:<vy>`.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
