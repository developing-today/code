# mcpx Rust pilot — measurement and decision (slice 2 of #13669)

This note records the pre-registered decision for slice 2 from
[the definition packet](../2026-11-30T04-26-27Z_design_mcpx-rust-pilot-definition/README.md),
from a run on the pilot's committed workload against the Go reference.

## Run identity

| Field | Value |
| --- | --- |
| Workload | `pkgs/mcpx/scripts/rust-pilot/workload-v1.json` |
| Workload SHA-256 | `ebdb59e9beb347ad5cb1ec4a22e748f61e10ab7de6ea6f7f0e1236a79061bdab` |
| Go `mcpserver` source commit | `cddd7aca1befc9d17c93c8ef68189b2c0f9aa240` |
| Go reference harness commit | `020394e81533ce58aa1afc708ef28dae6fb5fdd6` (`fix(mcpx): make Rust pilot workload protocol-equivalent`) |
| Rust pilot commit | `020394e81533ce58aa1afc708ef28dae6fb5fdd6` (same pilot branch commit) |
| Load points | 1, 10, 50 concurrent clients; 500 warm-up + 10,000 measured requests each |
| Contract equivalence | 20/20 corpus cases byte-identical after canonical JSON sorting |

The Go side runs the production `internal/mcpserver.Server` protocol
handler over a deterministic loopback stub backend; the Rust side
implements the same JSON-RPC boundary, per-client allowlist, stub
fan-out, resource read and prompt get. Both read one generated config
and call the same loopback stubs, isolating the protocol/aggregation hot
path. No production cutover is performed.

## Measurements at 50 clients

| | Go reference | Rust pilot |
| --- | --- | --- |
| Throughput (req/s) | 2001.4 | 1818.4 |
| tool-call p99 (ms) | 54.47 | 51.88 |
| Peak RSS | 34.1 MB | 21.9 MB |
| Correct contract responses | yes | yes |

Ratios (Rust ÷ Go): throughput **0.909×**, tool-call p99 improvement
**4.75%**, peak RSS **0.641×**.

## Decision

**Reject**, per the pre-registered thresholds: the Rust pilot is under
1.25× throughput and under 15% p99 improvement on the tool-call class,
which is the band where boilerplate and maintenance costs dominate. Peak
memory is lower (0.64×), but memory was never the adopt trigger. The full
per-class metrics (including CPU, cold start and binary size), response
digests and run metadata are preserved in [`measurement.json`](measurement.json).

This does not authorise a production cutover or a full mcpx rewrite.
