# IETF `qlog` `draft-16` (Dec 2026): Main Schema, QUIC & HTTP/3 Events, JSON-SEQ (`RFC 7464`), CDDL/URI Versioning, and `iroh-quinn` / `noq` / `tokio-quiche` Telemetry for `id` and `fleet`

- **Catalog lane**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Status**: Living research note (producer-side static audit; `Refs #20785`)
- **Last verified**: 2026-12-30
- **Primary standards & sources**:
  - [IETF Datatracker — `draft-ietf-quic-qlog-main-schema-16`: qlog: Structured Logging for Network Protocols](https://datatracker.ietf.org/doc/draft-ietf-quic-qlog-main-schema/) (published December 14, 2026; Standards Track / Proposed Standard; expires June 18, 2027; authors R. Marx, L. Niccolini, M. Seemann, L. Pardue; [HTML `draft-15` reference](https://datatracker.ietf.org/doc/html/draft-ietf-quic-qlog-main-schema))
  - [IETF Datatracker — `draft-ietf-quic-qlog-quic-events-16`: QUIC Event Definitions for qlog](https://datatracker.ietf.org/doc/draft-ietf-quic-qlog-quic-events/) (published December 14–15, 2026; expires June 18, 2027; WG milestone: _Qlog documents to IESG_)
  - [IETF Datatracker — `draft-ietf-quic-qlog-h3-events-16`: HTTP/3 qlog Event Definitions](https://datatracker.ietf.org/doc/html/draft-ietf-quic-qlog-h3-events-16) (published December 15, 2026; expires June 18, 2027; also defines the `http` Capsule Protocol namespace)
  - [`iroh-quinn` (`0.16.1`, Jan 2026) on Lib.rs](https://lib.rs/crates/iroh-quinn) & [`noq` / `iroh-quinn` Repository](https://github.com/zakura-core/iroh-quinn) (n0's `quinn` fork with expanded `qlog`, experimental Multipath `qlog`, `QAD`, and `QNT`)

---

## Executive Summary

Because QUIC encrypts almost all transport metadata (packet numbers, ACKs, congestion windows, path migration, NAT traversal, and HTTP/3/QPACK frames), passive `pcap` captures cannot diagnose P2P hole-punching failures, multipath stalls, or HTTP/3 head-of-line issues without SSLKEYLOG decryption and brittle out-of-band reconstruction.

On **December 14–15, 2026**, the IETF QUIC Working Group published the synchronized **`draft-16` triad** (`draft-ietf-quic-qlog-main-schema-16`, `draft-ietf-quic-qlog-quic-events-16`, and `draft-ietf-quic-qlog-h3-events-16`, targeting the _Qlog documents to IESG_ Proposed Standard milestone):

1. **CDDL-Defined, Serialization-Agnostic Core (`main-schema-16`)**: Schemas are authored in Concise Data Definition Language (CDDL) independently of wire encoding, with canonical mappings for JSON (`RFC 8259`), I-JSON (`RFC 7493`), and **streamable JSON Text Sequences (`JSON-SEQ`, `RFC 7464`)** via `QlogFileSeq` (`urn:ietf:params:qlog:file:sequential`) so production endpoints can append events incrementally without buffering an entire JSON array in memory.
2. **Strict Draft-vs-RFC URI Versioning**: Final RFC event schemas use `urn:ietf:params:qlog:events:quic`, `urn:ietf:params:qlog:events:http3`, and `urn:ietf:params:qlog:events:http` (Capsule Protocol), whereas **all draft implementations MUST append `-<NN>`** (e.g., `urn:ietf:params:qlog:events:quic-16`, `urn:ietf:params:qlog:events:http3-16`) so visualization and CI replay tools never silently misparse pre-RFC traces.
3. **Producer-Friendly Overhead Controls**: Hoisting shared metadata into `common_fields` (such as `group_id` for single-connection traces), explicit default-value omission rules, monotonic timestamp ordering, and three-tier **Event Importance Levels** (`Core`, `Base`, `Extra`) let operators keep low-overhead telemetry on in production and dial up `Extra` only for targeted debugging.
4. **Direct Rust / `iroh` / `noq` Alignment**: n0's `noq` / `iroh-quinn` (`0.16.1`, Rust 2024, MIT/Apache-2.0) already ships expanded `qlog` support — including **experimental Multipath QUIC `qlog`** alongside `QAD` (QUIC Address Discovery) and `QNT` (QUIC NAT Traversal) — while Cloudflare's `tokio-quiche` `0.23` integrates `qlog` with `h3i` replay.

---

## 1. The December 2026 `draft-16` Triad Architecture

| Document                               | Version & Date          | Intended Status   | Registered Namespace / Schema URI                                                                | Key Scope                                                                                                                                                                                                                        |
| :------------------------------------- | :---------------------- | :---------------- | :----------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`draft-ietf-quic-qlog-main-schema`** | `-16` (Dec 14, 2026)    | Proposed Standard | `urn:ietf:params:qlog:file:sequential` (`QlogFileSeq`) & `QlogFile`                              | CDDL framework, `VantagePoint`, `Trace`/`TraceSeq`, `common_fields`, `group_id`, `Core`/`Base`/`Extra` importance levels, generic loglevel/simulation events, JSON & JSON-SEQ (`RFC 7464`) mapping, `QLOGDIR` env destination    |
| **`draft-ietf-quic-qlog-quic-events`** | `-16` (Dec 14–15, 2026) | Proposed Standard | `urn:ietf:params:qlog:events:quic` (draft: `...-quic-16`)                                        | Core QUIC (`RFC 9000`–`9002`) connectivity (`server_listening`), transport packets/frames, recovery/congestion, Stateless Reset (`raw.payload_length = raw.length - 16`), unknown-connection server events                       |
| **`draft-ietf-quic-qlog-h3-events`**   | `-16` (Dec 15, 2026)    | Proposed Standard | `urn:ietf:params:qlog:events:http3` (draft: `...-http3-16`) & `urn:ietf:params:qlog:events:http` | HTTP/3 (`RFC 9114`), QPACK (`RFC 9204`), Extended CONNECT (`RFC 9220`), H3 Datagrams (`RFC 9297`), `parameters_set`/`parameters_restored` (0-RTT), `frame_created`/`frame_parsed`, `priority_updated`, and HTTP Capsule Protocol |

### Key Structural Design Decisions

1. **Streamable `QlogFileSeq` (`JSON-SEQ`, `RFC 7464`) over Monolithic `QlogFile`**:
   - Standard `QlogFile` wraps multiple traces inside one JSON object — useful for offline bundles combining client + server vantage points, but fragile for live processes (a crash leaves an unclosed JSON array).
   - `QlogFileSeq` writes one header record followed by newline/RS-delimited (`0x1E`) event records for a single trace. If a daemon or mobile peer crashes mid-connection, every event flushed before the crash remains 100% parseable.
2. **Event Importance Levels (`Core`, `Base`, `Extra`)**:
   - **`Core`**: Essential protocol state transitions (e.g., HTTP/3 `frame_created`, `frame_parsed`, QUIC packet sent/received) required for basic sequence diagrams and timing analysis.
   - **`Base`**: Connection-level parameters and settings (e.g., `parameters_set`, `parameters_restored` for 0-RTT).
   - **`Extra`**: Verbose or server-global lifecycle events (e.g., `server_listening`, detailed internal triggers).
3. **Clean Separation Between HTTP/3 Framing and QUIC Stream Movement**:
   - `draft-ietf-quic-qlog-h3-events-16` explicitly decouples HTTP/3 `frame_created` / `frame_parsed` from QUIC's `stream_data_moved` event, making it possible to distinguish application/QPACK buffering delays from QUIC flow-control or congestion-window stalls.
4. **Extensibility via CDDL Sockets**:
   - Extension drafts (like Multipath QUIC `RFC 10069`, WebTransport, or custom `iroh` relay/QNT diagnostics) plug into `$ProtocolEventData` and `$$http3-parametersset-extension` without forking the core schema.

---

## 2. Failure Modes, Operational Caveats & Privacy Boundaries

1. **Draft URI Drift Across Implementations**:
   - Because `draft-16` requires `-16` suffixes on draft URIs (`urn:ietf:params:qlog:events:quic-16`) while older tooling still emits `-02` or `-07` or unversioned URIs, ingestion pipelines must normalize or validate the `file_schema` / `event_schemas` header before indexing.
2. **High-Volume I/O Overhead Under Full `Core` Packet Logging**:
   - Logging every QUIC packet sent/received in JSON-SEQ at multi-Gbps throughput generates massive disk/CPU pressure. Production `fleet` and `id` nodes should enable `qlog` **selectively per connection / peer ID or via `QLOGDIR` on-demand** (filtering to `Base` + recovery/path-migration events by default, escalating to full `Core` packet traces only during active incident capture).
3. **Sensitive Metadata in Raw Payloads & IPs**:
   - `qlog` traces can contain peer IP/port tuples, SNI/ALPN, HTTP/3 headers (if `raw` payload fields are populated), and connection IDs. Never emit raw HTTP/3 payload bytes in shared diagnostic bundles; strip or hash peer IPs before uploading `qlog` captures from `id` mobile/desktop peers.

---

## 3. Concrete Recommendations for `developing-today/code` (`id`, `iroh`, `fleet`)

1. **Standardize `id` & `fleet` Transport Diagnostics on `QlogFileSeq` (`JSON-SEQ`, `RFC 7464`)**:
   - Use `iroh-quinn` / `noq`'s built-in `qlog` hooks (including its experimental Multipath `qlog` support) to emit crash-safe `.sqlog` (`JSON-SEQ`) files to a bounded ring-buffer directory (respecting `QLOGDIR` when set) during P2P hole-punching, relay-to-direct upgrade, and Wi-Fi/cellular handoff tests.
2. **Pin Draft Schema URIs & Validate in CI**:
   - Record the exact `event_schemas` URI emitted by `noq` / `tokio-quiche` in test fixtures so upgrades from `draft-16` to the final RFC URIs (`urn:ietf:params:qlog:events:quic` / `http3`) are caught cleanly by CI parsers.
3. **Correlate `qlog` with `h3i` / `Perfetto` Without Raw Payload Leakage**:
   - Keep `raw` payload logging disabled by default in production; pair `qlog` `group_id` (connection ID) with `id`/`fleet` structured `tracing` spans so developers can correlate application-level `iroh-blobs` / `WebTransport` stalls directly against QUIC congestion and path-migration events.

---

## Related Research Catalog Entries

- [`noq` QUIC Multipath `qlog` Diagnostics for `id` and `fleet` (Starter)](./noq-quic-multipath-qlog-diagnostics-for-id-and-fleet-starter.md)
- [`noq` QUIC & `iroh-blobs` 1.0 Modular P2P Transport Refresh](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
- [`tokio-quiche` `0.23`, `h3i` `qlog` Replay, and Cooperative Multipath MASQUE Scheduling](./tokio-quiche-023-h3i-qlog-replay-quiche-h3-bridge-and-anrw26-cooperative-multipath-masque-scheduling-2026.md)
- [`quinn-rs` (`quinn-proto`) QUIC Transport for `iroh` and HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
- [`RFC 10069`: Multiple Paths for QUIC (2026) — Path IDs, Per-Path PN Spaces, and Mobile Handoff](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
- [`ngtcp2` `1.22`–`1.26` & `nghttp3` `1.14`–`1.20` (Dec 2026): Sans-I/O C QUIC, QPACK, and `qmux`](./ngtcp2-122-to-126-and-nghttp3-114-to-120-dec-2026-sans-io-c-quic-qpack-header-accordions-enforcement-quictls-deprecation-x25519mlkem768-and-qmux-vs-quinn-quiche-and-h3-2026.md)
- [`wtransport` `0.6`–`0.7.2` (2025–2026): Rust WebTransport over HTTP/3 & Browser-to-Rust Streams](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- [WebTransport over HTTP/3 (`draft-17`), Safari 26.4, and `MoQT` (`draft-23`) vs. WHIP (`RFC 9725`)](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
