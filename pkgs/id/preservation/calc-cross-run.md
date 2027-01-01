# Replay the archived Calculator in a separate Fleet job

This uses the [synthetic calc-basic fixture](fixtures/offline-recovery-v1/README.md).
The two jobs use the same source revision but separate GitHub-hosted runners.
Only the verified Wasm travels between the jobs. The recipient also needs the
checked-out fixture and JavaScript host, Python, and Node.

## Stage and replay

1. In the first Fleet job, use the pinned ID development shell. From the
   repository root, run `python3 -I pkgs/id/scripts/test-preservation-calc-plaza.py
--stage-wasm "$FLEET_OUTPUT_DIR/verified-calc.wasm"`. The script verifies the
   fixture, builds and tests the guest (capped at 16 MiB, emitting
   `ARCHIVED_CALC_PLAZA_WASM_RECOVERY_PASSED` from the Node oracle), stages it
   without overwriting an existing destination (`os.link`), and prints
   `ARCHIVED_CALC_STAGED_SHA256=<64-hex>`. Record the digest from authenticated
   run logs rather than trusting a digest shipped next to the artifact.
2. Launch a new Fleet job against the same source revision. Pass the first
   job's run ID and runner repository as `previous_run_id` and `previous_run_repo`.
   Fleet downloads `fleet-output` into `FLEET_PREVIOUS_OUTPUT_DIR`. Verify the
   Wasm against the recorded digest. Restrict the replay process's `PATH` to
   Python and Node, and check that `roc` is not on it.
3. Run `python3 -I pkgs/id/scripts/test-preservation-calc-plaza.py --staged-wasm
"$FLEET_PREVIOUS_OUTPUT_DIR/verified-calc.wasm" --sha256 "$EXPECTED_SHA256"`
   (`--staged-wasm` and 64-hex `--sha256` are required together and mutually
   exclusive with `--stage-wasm`; `--native-host PATH` optionally runs the
   `id-worlds` `archived_calc` binary too). Require both
   `ARCHIVED_CALC_PLAZA_WASM_RECOVERY_PASSED` and `ARCHIVED_CALC_STAGED_REPLAY_OK`
   from the script. The harness replays in a detached directory, compares the
   tape and the next result, and verifies that the original fixture still has
   the same bytes.

## December 13, 2026 receipt

- Source revision: `91a25fbd354e4d3576b836b15b54010f49045d1d`.
- Independently recorded Wasm SHA-256: `f5749e83a14fd81c2d15db3f3e04fa10d976c10261c2221c0b6b2920a596dc81`.
- [Staging job](https://github.com/dezren39/fleet/actions/runs/49088872747/job/151000605813):
  digest matched and Fleet published its `fleet-output` artifact.
- [Replay job](https://github.com/dezren39/fleet/actions/runs/49089714608/job/151003263607):
  downloaded the prior artifact, independently checked the digest, verified
  the fixture, and successfully replayed it with Roc absent from `PATH`.

This proves transfer and replay of this synthetic Wasm across two Fleet jobs.
It does not prove an air-gapped build, offline toolchain provisioning, or
recovery of a running ID service.

## Replay with sockets disabled on Linux

For the network-disabled check, first stage the verified Wasm and the pinned
tools as above. From the repository root, run the following in a fresh Linux
Fleet job that downloads the staging artifact. Set `EXPECTED_SHA256` to the
independently recorded digest, not a file supplied alongside the Wasm.

```bash
pinned=$(jq -er '(.nodes.root.inputs.nixpkgs) as $n | .nodes[$n].locked.rev' pkgs/id/flake.lock)
libdir=$(nix build --no-link --print-out-paths "github:NixOS/nixpkgs/$pinned#libseccomp^lib")
export ID_LIBSECCOMP="$libdir/lib/libseccomp.so.2"
nix shell "github:NixOS/nixpkgs/$pinned#nodejs" "github:NixOS/nixpkgs/$pinned#python3" \
  -c bash pkgs/id/preservation/verify-calc-network-off.sh \
  "$FLEET_PREVIOUS_OUTPUT_DIR/verified-calc.wasm" "$EXPECTED_SHA256"
```

Require `CALC_REPLAY_KERNEL_SOCKET_DENIAL_OK`,
`ARCHIVED_CALC_PLAZA_WASM_RECOVERY_PASSED`, and
`ARCHIVED_CALC_STAGED_REPLAY_OK`. The [launcher](verify-calc-network-off.sh)
checks the saved digest, drops to `nobody` (clearing supplemental groups) if
invoked as root, closes FDs `> 2` and rejects inherited stdio sockets, sets
`PR_SET_NO_NEW_PRIVS`, and installs a `libseccomp` `SCMP_ACT_ERRNO(EPERM)`
filter blocking 14 syscalls (`socket`, `connect`, `bind`, `listen`, `accept`,
`accept4`, `sendto`, `sendmsg`, `sendmmsg`, `recvfrom`, `recvmsg`, `recvmmsg`,
`io_uring_setup`, `pidfd_getfd`). It self-checks `EPERM` on `AF_INET`,
`AF_INET6`, and `AF_UNIX` sockets and verifies `roc` is absent from its
`env -i` `PATH` before invoking the harness. Linux
[passes those filters to child processes](https://kernel.org/doc/html/latest/userspace-api/seccomp_filter.html).
This does not create a network namespace or isolate the filesystem.

The [network-denied replay](https://github.com/dezren39/fleet/actions/runs/49118242186/job/151093402719)
used the same staged artifact on source revision
`d795f028f26d2fdfcc5578956d320f2afb308571`. It verified the independent
digest, reopened the saved tape, and checked the next result. Downloading
the Wasm and obtaining the tools happened before socket denial. Offline
tool provisioning and recovery of a live service remain unverified.

## Recover the saved tape without the entrypoint

When the app source entrypoint or runnable guest is missing, use
`python3 -I pkgs/id/scripts/preservation-fixture.py export-calc-save FIXTURE-DIR`.
The command checks the archive and reports missing components on standard error.
It can still render the independently pinned public Calculator fixture save
on standard output: answer, memory, saved step count and tape. An altered
save is refused. An export is not a successful full verification or replay,
does not run the guest, and does not require a network or account.

## Plaza, Web Wasm, and Stdio ABI Cross-References

The staged Calculator Wasm artifact replays against the pinned Plaza Wasm guest contract; all three Roc platform ABIs in `pkgs/id` are documented and wired at:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
