# mcpx aggregation/proxy Rust pilot

This is a pilot-only comparison for #13669. The Go side uses the production
`internal/mcpserver` (`Server`) protocol handler with a deterministic HTTP stub
backend; the Rust side implements the same JSON-RPC boundary, per-client
allowlist, stub fan-out, resource read, and prompt get. Both read one generated
config and call the same loopback stubs. This isolates the protocol/aggregation
hot path; it does not include the full daemon lifecycle, production config
loading, or a production cutover.

## Contract and workload

`../scripts/rust-pilot/workload-v1.json` fixes the request classes, payload
sizes, per-client policy, transport coverage and 1/10/50-client load points.
`replay.py` compares outer JSON with key-order canonicalization while preserving
all string values exactly, then runs 500 warmup and 10,000 measured requests per
load point against Go and Rust separately on the same host. Throughput timing
starts only after every client finishes warmup. The tool-call p99 oracle pools
all `tool-*` request classes; per-class p50/p95/p99 remain in the report.

The pilot now serves HTTP and newline JSON stdio in **one process** per
implementation. The replay multiplexes unique wire IDs over the shared pipe;
logical clients do not spawn extra daemons. Even corpus request IDs use stdio,
odd IDs HTTP. The fixed upstream pool also mixes HTTP (stub/alpha) and stdio
(beta), with the same generated config and stub response bytes on both sides.

The 50:50 client-transport schedule is **provisional, not measured**. A query of
2026-12-04 structured logs found empty-event 341, daemon.start 336, diagnose.run
6 and no transport-attributed request events. No normal-lane-day ratio can be
inferred. Reports remain `not-evaluable-requirement-gap` until that evidence
exists; implemented transport coverage alone cannot authorize accept/reject.
The report records idle VmRSS separately from peak VmHWM, CPU time, cold start,
binary hashes/build mode, source commits and the workload hash.

The decision uses the thresholds registered in
[`doc/2026-11-30T04-26-27Z_design_mcpx-rust-pilot-definition/README.md`](../../../doc/2026-11-30T04-26-27Z_design_mcpx-rust-pilot-definition/README.md):
adopt at 2x throughput or 40% lower tool-call p99 with RSS <=1.25x; reject
below 1.25x throughput and below 15% p99 improvement; otherwise permit one
extension only.

## Remote verification

From `pkgs/mcpx`, build both binaries and run the contract replay on one Fleet
Actions runner:

```sh
go test ./rust-pilot/go-reference -count=1
go build -o target/rust-pilot-go-reference ./rust-pilot/go-reference
cargo test --locked --manifest-path rust-pilot/rust/Cargo.toml
cargo build --locked --release --manifest-path rust-pilot/rust/Cargo.toml
python3 -I scripts/rust-pilot/tests/test_replay_contract.py
python3 -I scripts/rust-pilot/replay.py --go-bin target/rust-pilot-go-reference \
  --rust-bin rust-pilot/rust/target/release/mcpx-rust-pilot --contract-only
```

The full pre-registered comparison uses the same binaries and replay command
without `--contract-only`; it runs 500 warm-up and 10,000 measured requests at
each of 1, 10 and 50 clients.

The replay has no external credentials and starts only loopback stub servers.
Its test-only client identity and policy do not alter mcpx production config.

## Scheduled verification & fleet registry

- **On-demand pilot vs. scheduled CI:** The Rust pilot replay is invoked on demand on a Fleet Actions runner and does not run on a cron schedule. For scheduled `pkgs/mcpx` verification, see [`.github/workflows/mcpx.yml`](../../../.github/workflows/mcpx.yml) (`23 3 * * *` / daily `03:23 UTC` + `workflow_dispatch`, `5–90 min` per-job timeouts) and [`.github/workflows/mcpx-test.yml`](../../../.github/workflows/mcpx-test.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `5–75 min` per-job timeouts).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
