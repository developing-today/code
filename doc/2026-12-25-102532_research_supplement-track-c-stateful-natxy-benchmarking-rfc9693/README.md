# Research Supplement: Track C (Cells C892-C894) - Benchmarking Methodology for Stateful NATxy Gateways (RFC 9693)

- Batch: `21513-b674` (`offset-producer-seat`)
- Issue references: Refs #21513, Refs #18437, Refs #20785
- Primary source: [RFC 9693: Benchmarking Methodology for Stateful NATxy Gateways](https://www.rfc-editor.org/info/rfc9693/) (January 2025, Informational, BMWG, G. Lencse, K. Shima)
- Producer status: producer-complete (`compiled_by_producer: false`); awaiting landing verification

## 1. Cell C892 - Problem Statement and Two-Phase Stateful Test Architecture

RFC 9693 extends RFC 2544, RFC 5180, and RFC 8219 to solve the problem of applying RFC 4814 pseudorandom port numbers when benchmarking stateful NATxy gateways (NAT44, NAT64, and NAT66, where x, y are in {4, 6}). Naive RFC 4814 port ranges (`64,512` source ports x `49,151` destination ports = `3,170,829,312` combinations) act as a DoS attack against a stateful Device Under Test (DUT) by exhausting its connection tracking table in the client-to-server direction, while server-to-client packets not matching an existing four-tuple are dropped.

Core black-box methodology from Sections 3 and 4:

- Restricted flow space (Section 4.1): restrict source/destination port ranges (preferring larger source port ranges, e.g., tens of thousands, and smaller destination port ranges to mirror asymmetric Internet traffic and Linux routing hash behavior) and bound IP ranges when testing multiple addresses.
- Initiator / Responder split with Responder state table: the Initiator originates client-to-server UDP frames; the Responder records observed four-tuples into its local state table (round-robin write policy recommended; pseudorandom read policy recommended per Section 4.10) and only transmits server-to-client frames matching existing connections.
- Test Phase 1 (preliminary table fill, Section 4.2): Initiator-only traffic enumerating all four-tuples in pseudorandom order (Durstenfeld shuffle) at a rate safely below the maximum connection establishment rate, with DUT UDP timeout set longer than `phase 1 + gap + phase 2` so zero entries expire or get created during Phase 2.
- Test Phase 2 (measurement, Section 4.7): executes RFC 8219 throughput, frame loss, latency, and Packet Delay Variation (PDV) measurements over established connections in bidirectional or either unidirectional direction.

## 2. Cell C893 - Stateful Metrics, Validation, and Reporting Contract

RFC 9693 defines four stateful performance measurement procedures and a mandatory statistical reporting format:

- Maximum connection establishment rate (Sections 4.5-4.6): binary search over Phase 1 sending rate `R` where all `N` distinct four-tuples are translated, followed by Phase 2 validation where the Responder sends `N` frames back at reduced rate `r = R * alpha` (`alpha < 1`, e.g., `0.5` or `0.8`) to prove black-box connection creation.
- Connection tear-down rate (Section 4.8): load `N` connections, record `TimestampA`, delete the entire connection tracking table out-of-band, record `TimestampB`, and report `N / (TimestampB - TimestampA)` across multiple values of `N`.
- Connection tracking table capacity (Section 4.9): starting from safe baseline `(C0, R0)`, run an exponential search doubling `CS` until the DUT collapses or establishment rate drops below `RS * beta` (e.g., `beta = 0.1`), then refine with binary search down to error bound `E` using drop threshold `RS * gamma` (e.g., `gamma = 0.5`), accounting for no-eviction, LRU, and batch-K-LRU garbage-collection policies.
- Scalability and reporting (Sections 5, 6, 8): vary session count and active CPU cores (powers of two: 1, 2, 4, 8, 16), repeat runs, and report repetition count, median, 1st percentile, 99th percentile, binary search error bound, flow-space sizes, and implementation-specific table parameters (such as Linux `hashsize` and `nf_conntrack_max` or OpenBSD PF state limits). UDP is used for constant-rate frames (covering QUIC/HTTP/3 as UDP payload), while TCP/HTTP(S) behavior should be complemented with RFC 9411 testing.

## 3. Cell C894 - Mapping to `developing-today/code` (`pkgs/id`)

For `pkgs/id` stateful relay, session-table, and admission-gate benchmarking (Refs #21513, #18437):

- Two-phase stateful benchmarks: separating table-population (Phase 1) from steady-state forwarding/lookup measurement (Phase 2) prevents conflating connection-admission overhead with steady-state packet/message throughput in `id-sync` and relay benchmarks.
- Black-box state validation: Responder-side echo validation at safety factor `alpha * R` gives a reusable harness pattern for verifying that rate-limited or bounded caches actually retain admitted entries rather than silently dropping or evicting them.
- Capacity cliff detection: RFC 9693's exponential-then-binary search over `(capacity, rate)` with drop thresholds `beta` and `gamma` provides a principled method to measure table saturation and eviction cliffs in bounded session stores.
- Reproducible percentile reporting: reporting median plus 1st and 99th percentiles, repetition counts, hash-table sizing ratios, and exact flow-space bounds should be standard in `pkgs/id` performance regression reports.

## 4. Verification Notes

This is a docs-only research supplement (`compiled_by_producer: false`). Landing verification should confirm clean patch replay on `main`, Markdown formatting, strict ASCII encoding, and source URL resolution for [RFC 9693](https://www.rfc-editor.org/info/rfc9693/).
