# Supplement — Quantitative Latency Budgets, Real-Time Ticks & Tail-Latency Measurement Harnesses

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track E record, §3 (`3.2`–`3.5`, `IDEA-0454`) — [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
- **Cells covered:** `E19`–`E21` (batch `21513-b18`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §5 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track E §3 (`IDEA-0454`) draws a hard engineering line between **turn-based apps** (where a `150–500 ms` REST round-trip is completely acceptable) and **real-time interactive apps** (`20 Hz` = `50 ms` tick; `60 Hz` = `16.67 ms` frame budget), and requires a reproducible latency harness ("Benchmarks or It Didn't Happen"). This supplement anchors those transport-latency envelopes and measurement rules in five primary IETF and benchmarking specifications.

## 2. Head-of-line blocking vs. unreliable datagrams — HTTP/3, QUIC & WebRTC (`E19`)

- **HTTP/3 over QUIC (RFC 9114, source S3):** Maps each HTTP request/response onto an independent QUIC bidirectional stream. A lost UDP packet stalls only the specific stream carrying that packet, eliminating TCP-level cross-stream head-of-line blocking that plagues HTTP/2 and WebSocket-over-TCP on lossy wireless links.
- **QUIC Loss Detection & Congestion Control (RFC 9002, source S1):** Uses monotonically increasing packet numbers (never reused on retransmission), removing TCP's retransmission ambiguity so RTT samples stay accurate during packet loss, and triggers Probe Timeout (PTO) recovery without collapsing unrelated streams.
- **WebRTC Data Channels (RFC 8831, source S2):** Runs over SCTP-over-DTLS-over-UDP and exposes configurable per-channel reliability (`maxRetransmits = 0` or `maxPacketLifeTime`) and ordering (`ordered = false`). For `20–60 Hz` action-game state snapshots where a newer tick immediately supersedes a dropped older tick, unreliable/unordered delivery avoids the stall-and-catchup spikes inherent in reliable TCP streams.

## 3. Stream prioritization for mixed-traffic worlds (`E20`)

- **Extensible Prioritization Scheme for HTTP (RFC 9218, source S4):** Defines urgency levels (`u=0..7`, default `3`) and an `incremental` (`i`) boolean flag so a server multiplexes urgent interactive state deltas ahead of bulk asset/blob transfers on the same connection.
- **Inference for ID:** When a world streams both `60 Hz` entity transforms and multi-megabyte tileset blobs over one QUIC/HTTP3 session, tagging interactive input/delta streams at `u=0` and blob fetches at `u=6, i` prevents background asset loads from inflating p99 input latency.

## 4. Tail-latency measurement discipline — HdrHistogram (`E21`)

- **HdrHistogram (source S5):** Records latency distributions across wide dynamic ranges (microseconds to minutes) with constant memory and configurable significant-digit precision, explicitly addressing **coordinated omission** (when a closed-loop load generator slows down during a stall and hides the very p99/p99.9 tail spikes users feel).
- **Benchmark harness contract for ID (inference):**
  1. Run open-loop arrival-rate generators for `20 Hz` and `60 Hz` tick workloads rather than closed-loop request-after-reply loops.
  2. Report `p50`, `p95`, `p99`, and `p99.9` end-to-end input-to-render latencies via HdrHistogram under injected `0%`, `1%`, and `3%` packet loss so `app.toml` transport guidance (Track E §3.4) reflects measured p99 budgets rather than averages.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** IETF RFC 9002 — _QUIC Loss Detection and Congestion Control_: <https://datatracker.ietf.org/doc/html/rfc9002>
- **S2:** IETF RFC 8831 — _WebRTC Data Channels_: <https://datatracker.ietf.org/doc/html/rfc8831>
- **S3:** IETF RFC 9114 — _HTTP/3_: <https://datatracker.ietf.org/doc/html/rfc9114>
- **S4:** IETF RFC 9218 — _Extensible Prioritization Scheme for HTTP_: <https://datatracker.ietf.org/doc/html/rfc9218>
- **S5:** Gil Tene — _HdrHistogram (High Dynamic Range Histogram)_: <https://hdrhistogram.github.io/HdrHistogram/>
- **S1:** IETF RFC 9002 — _QUIC Loss Detection and Congestion Control_: <https://datatracker.ietf.org/doc/html/rfc9002>
- **S2:** IETF RFC 8831 — _WebRTC Data Channels_: <https://datatracker.ietf.org/doc/html/rfc8831>
- **S3:** IETF RFC 9114 — _HTTP/3_: <https://datatracker.ietf.org/doc/html/rfc9114>
- **S4:** IETF RFC 9218 — _Extensible Prioritization Scheme for HTTP_: <https://datatracker.ietf.org/doc/html/rfc9218>
- **S5:** Gil Tene — _HdrHistogram (High Dynamic Range Histogram)_: <https://hdrhistogram.github.io/HdrHistogram/>
