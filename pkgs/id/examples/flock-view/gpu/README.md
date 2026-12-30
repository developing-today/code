# Opt-in flight compute probe

Use this probe to decide whether a WebGPU device can reproduce one integer
flock step. The [browser flight](../README.md) keeps its CPU default. This
separate page replays the checked-in [Roc plan](../../flock-roc/migration.flock).
No guest, package dependency or CLI path changes.

For a single offline page, run `bun standalone.mjs /tmp/Flight-Bench.html`
from this directory with a fresh `.html` output path. `standalone.mjs`
requires a `.html` extension, writes with `{ flag: "wx" }` (refusing to
overwrite existing files), injects a SHA-256 CSP (`default-src 'none';
script-src 'sha256-<digest>'; style-src 'unsafe-inline'; connect-src blob:`),
and prints `<sha256_hex> <file>` to stdout. Open the result in a browser
that permits local scripts. It embeds the trace, kernel and benchmark host.
The default run uses no graphics. Enable **Draw one tick per frame** for a
separate paced run. The report includes browser frame gaps between draws
and draw call time. The first draw has no previous timestamp. Intervals
include browser scheduling and simulation. They do not measure scanout.

For a multi-file run, serve the examples directory on localhost and open
[the probe](http://127.0.0.1:8080/flock-view/gpu/). A regular browser may
decline WebGPU. The same run then completes on the CPU with a reason.

```sh
cd pkgs/id/examples
python3 -m http.server --bind 127.0.0.1 8080
```

## Contract

The CPU owns the acknowledged tick and all four signed components per stable
bird index. Upload this state and the next numbered command to two storage
bindings (birds and cell sums) plus a uniform. Clear the grid, accumulate
integer moments, then start a new pass to update independent birds. The old
positions of other birds are never read in the second pass. A filled grid
cell holds at most 50,000 birds. With local coordinates below 256, 3×3
neighborhood sums stay within signed i32 even at an edge.

`new Probe(count, lanes = 64, seed = 7n)` allocates `readback = birds + 16`
(adding 16 bytes for two optional 8-byte timestamps) and rejects devices
where `Math.max(readback, grid, 32) > limits.maxBufferSize`.

Compare the candidate with [Flock.step](../flock.mjs) after each tick. On a
mismatch, failure or device loss, discard the candidate. The same command is
committed once on CPU. A new device always starts with a complete upload.
Reject out-of-order input before it can move the checkpoint.

The unpaced run has no drawing. Timings use the browser clock except the optional
GPU timestamp interval. This is an end-to-end parity probe with full readback
each tick. It cannot establish physical display latency, throughput with resident
state or a hardware advantage from a software adapter.

Design references for [#22772](https://github.com/developing-today/code/issues/22772)
include [WebGPU](https://www.w3.org/TR/webgpu/) and [WGSL](https://www.w3.org/TR/WGSL/).

## Reproduce on Fleet

From a clean checkout on an x86-64 Linux runner with Bun, run the existing
Playwright Chromium toolchain. Only the test browser requests a software
adapter and enables the Chromium testing flags. Do not change your daily
browser configuration.

```sh
cd pkgs/id/e2e
bun install --frozen-lockfile
bun ./node_modules/@playwright/test/cli.js install --with-deps chromium
cd ../examples/flock-view/gpu
bun check.cjs "$(mktemp -d)/Flight-Bench.html"
```

`check.cjs` launches Chromium with `--enable-unsafe-webgpu`,
`--use-angle=swiftshader`, and `--enable-unsafe-swiftshader` and runs the
4×2 matrix `count` in `[1, 1000, 10000, 50000]` × `lanes` in `[64, 128]`.
The runner must produce eight `GPU_SAMPLE` lines, a `GPU_REPLAY_OK` line
and four `GPU_UI_OK` lines. Each sample averages eight ticks with seed 7
across eight timing keys: `prepare`, `uploadWait`, `submit`, `gpu`,
`queueWait`, `readback`, `cpu`, and `total`. It includes the first tick
and excludes adapter and pipeline setup. `prepare` covers input packing
and command preparation before upload; `uploadWait` includes the wait
after both queue writes; `submit` covers command encoding and queue
submission; `queueWait` can overlap the optional `gpu` timer, which spans
the first pass start to the second pass end; `readback` includes
validation, the copy, mapping and the snapshot; `cpu` measures just the
reference step; `total` spans the full tick including packing and
comparison. The report uses milliseconds and records an
unavailable device timer as null. Save measurements on the probe page for
per-tick results. Include the adapter, browser version and commit with any
hardware report.

The cases include nonmultiples of both workgroup sizes, a crowded wrapped
boundary, a 4 KiB simulated buffer limit, explicit device destruction before a
tick and during upload, a corrupted velocity and rejection of gaps, duplicates
and overlapping requests. The suite checks both HTTP and the offline file in desktop Chromium
and on an emulated touch screen with WebGPU absent. The latter must still
finish and produce an all-CPU report. The file tests also check frame timing
and actual bird pixels.

## ABI and buffer layout boundary

Verified against [`probe.mjs`](probe.mjs):

- **Non-Wasm execution boundary**: `probe.mjs` compares WebGPU readback against the CPU `Flock` model on checked-in `FLOCK1` steering rows parsed by [`../flock.mjs`](../flock.mjs); it invokes no `wasm32` guest ABI exports from [`../../roc-web-wasm/ABI.md`](../../roc-web-wasm/ABI.md) (`web_*` ABI v1) or [`../../roc-world/ABI.md`](../../roc-world/ABI.md) (`plaza_*` ABI v1) and no native stdio callbacks from [`../../roc-stdio/platform.roc`](../../roc-stdio/platform.roc).
- **Verified `layout(flock, lanes, limits)` bounds**: accepts only `lanes` in `{64, 128}`, computes `birds = count * 16`, `grid = flock.width ** 2 * 20`, `groups = Math.ceil(count / lanes)`, and `readback = birds + 16`, and throws `RangeError` before allocation if workgroup, storage-buffer (`>= 2`), binding-size, or `maxBufferSize` limits are exceeded.

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [ID CI Check Workflow](../../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts.
- [Patch Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
