# Flight recorder

Open [index.html](index.html) directly in a modern browser. The static viewer reads
a local recording through **Open file** or drag and drop. The first flight is a
deterministic synthetic illustration. Its performance says nothing about ECS tick rates.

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
