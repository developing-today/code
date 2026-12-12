# Opt-in flight compute probe

Use this probe to decide whether a WebGPU device can reproduce one integer
flock step. The [browser flight](../README.md) keeps its CPU default. This
separate page replays the checked-in [Roc plan](../../flock-roc/migration.flock).
No guest, package dependency or CLI path changes.

Serve the examples directory on localhost and open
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

Compare the candidate with [Flock.step](../flock.mjs) after each tick. On a
mismatch, failure or device loss, discard the candidate. The same command is
committed once on CPU. A new device always starts with a complete upload.
Reject out-of-order input before it can move the checkpoint.

The run has no drawing. Timings use the browser clock except the optional
GPU timestamp interval. This is an end-to-end parity probe with full readback
each tick. It cannot establish display cadence, throughput with resident
state or a hardware advantage from a software adapter.

Design references for [#22772](https://github.com/developing-today/code/issues/22772)
include [WebGPU](https://www.w3.org/TR/webgpu/) and [WGSL](https://www.w3.org/TR/WGSL/).
