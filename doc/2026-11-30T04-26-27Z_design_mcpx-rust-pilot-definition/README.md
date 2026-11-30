# mcpx Rust pilot — definition packet (for #13669)

Lane 2207-I (charlie ADVANCE, 2026-11-29), bounded slice of #13669: the
pilot-definition detail the 2026-11-29 census follow-up pinned as owed
before any implementation or benchmarking has an oracle. This packet
records the three items; it does not start the pilot build.

## 1. Hot-slice choice (recorded)

**The aggregation/proxy path of the mcpx daemon** — the request path
that fans a client request out to upstream MCP servers and aggregates
their responses. Rationale, per the issue's own framing:

- It is the standing candidate named on #13669 itself.
- It is the daemon's hot path: every proxied call traverses it, so a
  language/runtime multiplier shows there first and largest.
- It is boundary-shaped: the standard/compatible choice (the MCP wire
  protocol and its serde-class serialization) stays at the boundary;
  only the in-binary hot path is re-implemented, matching Drew's
  evaluation doctrine recorded in #13669 (2026-11-23).

Out of scope for the pilot slice: the config surface (241 settings),
the CLI groups (75 commands), and the HTTP route surface (94 routes)
censused in #13264 — those are ported only if the pilot verdict says
the multiplier is real.

## 2. Replayable workload (recorded)

The benchmark replays a captured-shape workload against both daemons
(the Go daemon on current main, and the Rust pilot slice), same
machine, same upstream set:

- **Traffic shape:** MCP JSON-RPC over stdio and HTTP transports in
  the ratio the Go daemon's own logs show for a normal lane day;
  the workload is a fixed, versioned script of requests (tool list,
  tool call, resource read, prompt get) against a fixed set of stub
  upstream servers with recorded response payloads, so both daemons
  see byte-identical input.
- **Load points:** 1, 10, and 50 concurrent clients; 10,000 requests
  per load point after a 500-request warm-up.
- **Captured per run:** wall time, requests/sec, p50/p95/p99 latency
  per request class, peak RSS, and CPU seconds (from the process
  accounting of each daemon).
- **Replay rule:** the workload script and stub payloads are committed
  with the pilot's code; a result counts only if it names the script
  revision and the daemon commits it ran against.

## 3. Pre-registered decision thresholds

Decided from the numbers, per the spec — registered here *before* any
measurement exists, so they cannot be fitted to a result:

- **Adopt (pilot succeeds):** the Rust slice delivers ≥ 2× throughput
  at 50 concurrent clients **or** ≥ 40% lower p99 latency on the
  tool-call class, at no more than 1.25× the Go daemon's peak RSS,
  with identical responses on the full workload (byte-for-byte after
  canonical JSON sorting).
- **Reject (pilot fails):** under 1.25× throughput **and** under 15%
  p99 improvement — inside the band where boilerplate and maintenance
  costs dominate, per the doctrine's "significant multiplier" test.
- **Extend (between the bands):** one extension only, widening the
  slice to the next-hottest path (session/transport handling) and
  re-measuring under this same workload and these same thresholds;
  a second in-band result is a reject.

## What remains after this packet

The pilot implementation + benchmark run itself, as the next slice of
#13669, executed under the workload and thresholds above. Its report
lands as a new dated record citing this packet.

## Sources

- #13669 body (Drew's spec + evaluation doctrine, 2026-11-23) and its
  2026-11-30T01:53Z census follow-up pinning these three deliverables.
- #13264 (mcpx surface census: 241 settings, 75 commands, 94 routes).
