# `hyperium/h3` (`0.0.7`–`0.0.9`, 2025–Dec 2026): Pure-Rust HTTP/3, QPACK "Header Accordions" DoS (`#379`), Peer-Reachable Frame Panics (`#386`), and `h3-webtransport` Gaps vs. `quiche`, `neqo`, and `wtransport` for `id` and `fleet`

- **Catalog lane**: Research Library Lane 2 — Decentralization & Protocols
- **Captured**: 2026-12-26
- **Upstream project**: [`hyperium/h3`](https://github.com/hyperium/h3) (MIT license; maintainers Carl Lerche, Sean McArthur, and the `hyperium` organization)
- **Tracked releases**: `h3` `0.0.7` (2025-03-15), `0.0.8` (2025-05-06), `0.0.9` (2026-12-10)
- **Relevance to `developing-today/code`**: Direct architecture and security input for `id` (browser/edge WebTransport and HTTP/3 ingress) and `fleet` (HTTP/3 control-plane and QUIC transport selection)

## Executive Summary

`hyperium/h3` is the de facto pure-Rust HTTP/3 (`RFC 9114`) and QPACK (`RFC 9204`) crate in the `hyper` / `quinn` ecosystem—exceeding 1.02M monthly downloads and powering 421 downstream crates (`240` direct dependents) as of December 2026 ([lib.rs/crates/h3](https://lib.rs/crates/h3)). Despite that adoption, upstream still explicitly labels `h3` **experimental** (`0.0.9`, released December 10, 2026) with an eventual goal of folding it into `hyper` as an internal dependency ([crates.io/crates/h3/0.0.8](https://crates.io/crates/h3/0.0.8)).

Late-2026 security disclosures and open issue audits expose three concrete production blockers that matter directly for internet-facing `id` and `fleet` endpoints:

1. **QPACK "Header Accordions" memory-exhaustion DoS (`#379`)**: Disclosed October 20, 2026 by Sébastien Féry (FoxIO), small crafted QPACK header blocks could OOM or crash default-configured `h3` servers by exploiting `RFC 9204` / `RFC 9114` §4.2.2 decompression amplification ([Safeguard QPACK amplification write-up](https://safeguard.sh/resources/blog/qpack-amplification-http3-servers); [Hackaday security roundup](https://hackaday.com/2026/10/23/this-week-in-security-record-patch-tuesday-phps-bad-time-the-oldest-vuln-ai-armies-and-more/)).
2. **Peer-reachable frame panics and stream-lifecycle bugs (`#386`, `#372`, `#376`, `#338`, `#361`, `#262`)**: A truncated `DATA` frame leaving `remaining_data > 0` triggers an assertion panic in `poll_next` (`#386`); zero-length `DATA` frames cause premature EOF (`#372`); buffered bytes are discarded when a QUIC connection error arrives in the same receive batch (`#338`); and `h3-quinn` defers `STOP_SENDING` during an outstanding read until the read completes, sending error code `0` (`#361`) ([hyperium/h3 issues](https://github.com/hyperium/h3/issues)).
3. **`h3-webtransport` spec and enforcement gaps (`#388`, `#355`, `#354`, `#367`, `#349`, `#347`, `#327`)**: `session_id()` returns the `CONNECT` stream index instead of its stream ID (incorrect on any stream other than `0`), `max_webtransport_sessions` is advertised without being enforced, invalid `CONNECT` requests still yield `Ok(WebTransportSession)` after emitting HTTP 400, and Safari/`Network.framework` hybrid negotiation plus session-close APIs remain missing ([hyperium/h3 issues](https://github.com/hyperium/h3/issues)).

**Bottom-line guidance for `developing-today/code`**: Do **not** expose `h3` or `h3-webtransport` directly to untrusted public internet traffic without an edge terminator (Cloudflare / Envoy / `quiche`) or pinning past the QPACK amplification and `#386` panic fixes. For browser-facing WebTransport in `id`, prefer [`wtransport`](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md) or the [`moq-dev/web-transport` workspace](./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md) over `h3-webtransport`. For high-assurance HTTP/3 ingress or client stacks that require battle-tested memory and frame hardening today, compare against Cloudflare [`quiche`](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md) and Mozilla [`neqo`](./mozilla-neqo-020-to-037-2025-2026-sans-io-rust-quic-http3-nss-reset-stream-at-and-nesquic-qlog-overhead-vs-noq-quinn-quiche-and-s2n-quic-2026.md).

## Release Timeline & Ecosystem Footprint

| Metric / Milestone       | Verified Value                                                                                                     | Source                                                         |
| :----------------------- | :----------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------- |
| Latest release           | `0.0.9` (2026-12-10)                                                                                               | [lib.rs/crates/h3](https://lib.rs/crates/h3)                   |
| Prior 2024–2025 releases | `0.0.8` (2025-05-06), `0.0.7` (2025-03-15), `0.0.6` (2024-07-01), initial `0.0.0` (2019-03-06)                     | [lib.rs/crates/h3](https://lib.rs/crates/h3)                   |
| License                  | MIT                                                                                                                | [crates.io/crates/h3/0.0.8](https://crates.io/crates/h3/0.0.8) |
| Crate size & codebase    | ~16K SLoC, 720 KB crate                                                                                            | [lib.rs/crates/h3](https://lib.rs/crates/h3)                   |
| Ecosystem adoption       | `1,020,350` downloads/month; `421` dependent crates (`240` direct); `#6` in HTTP client                            | [lib.rs/crates/h3](https://lib.rs/crates/h3)                   |
| Core dependencies        | `bytes`, `fastrand`, `futures-util`, `http`, `pin-project-lite`, `tokio` (`sync` feature only), optional `tracing` | [lib.rs/crates/h3](https://lib.rs/crates/h3)                   |

## Architecture & Transport-Trait Abstraction

Unlike monolithic QUIC+HTTP/3 stacks, `hyperium/h3` separates HTTP/3 framing and QPACK from the underlying QUIC transport:

- **Runtime-independent async core**: `h3` does not spawn background tasks internally; callers drive client and server connection futures on their own executor (Tokio, smol, or custom runtimes), using only `tokio::sync` primitives inside the crate ([lib.rs/crates/h3](https://lib.rs/crates/h3)).
- **Generic `quic` module traits**: Transport adapters implement `h3::quic` traits rather than coupling HTTP/3 to a single QUIC engine. Known bindings include `h3-quinn` (for [`quinn`](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)), `s2n-quic-h3` (for AWS [`s2n-quic`](./aws-s2n-quic-193-2025-2026-rust-quic-kani-formal-verification-and-dec-2026-dos-advisories-2026.md)), and `h3-msquic-async` (for [`msquic`](./msquic-v25-to-v26-2025-2026-cross-platform-c-quic-windows-kernel-smb-over-quic-and-noms-2026-dpdk-2026.md)).
- **Companion crates**: `h3-datagram` (RFC 9297 HTTP Datagrams) and `h3-webtransport` (WebTransport over HTTP/3).
- **Spec-compliance & interop tooling**: Upstream tracks `RFC 9114` (HTTP/3) and `RFC 9204` (QPACK) requirement coverage using AWS `duvet` and validates wire interoperability via the `quic-interop-runner` matrix ([interop.seemann.io](https://interop.seemann.io/)).
- **Ongoing trait churn (`#298`)**: Upstream is refactoring `h3::quic` traits toward `Pin<&mut Self>` poll signatures, meaning custom transport adapters (for example, wrapping `iroh` or `noq` streams) should expect breaking trait changes prior to `0.1` ([hyperium/h3 issues](https://github.com/hyperium/h3/issues)).

## Late-2026 Security Advisories & Reliability Gaps

### 1. QPACK "Header Accordions" DoS (`#379`)

On October 20, 2026, Sébastien Féry of FoxIO disclosed the **Header Accordions** QPACK amplification attack affecting HTTP/3 servers, with `hyperium/h3` tracked under issue `#379` ([Safeguard blog](https://safeguard.sh/resources/blog/qpack-amplification-http3-servers); [Hackaday](https://hackaday.com/2026/10/23/this-week-in-security-record-patch-tuesday-phps-bad-time-the-oldest-vuln-ai-armies-and-more/)). By sending compact QPACK-encoded header blocks that expand dramatically upon decoding (`RFC 9204` / `RFC 9114` §4.2.2), a remote peer could force default-configured `h3` servers into memory exhaustion (OOM) or crash states from a small request payload.

A mitigation PR (`fix: mitigate QPACK header amplification attacks ("Header Accordions")`) was opened in `hyperium/h3` CI ([hyperium/h3 issues](https://github.com/hyperium/h3/issues)). Any deployment using `h3` must explicitly bound `max_field_section_size` and audit whether its pinned `h3` release includes the `#379` mitigation before accepting untrusted headers.

### 2. Peer-Reachable Frame Panics & Stream Lifecycle Defects

Audit of open `hyperium/h3` issues surfaces multiple frame-parsing and stream-lifecycle defects that affect adversarial robustness and graceful cancellation ([hyperium/h3 issues](https://github.com/hyperium/h3/issues)):

| Issue           | Defect                                                                                                                        | Operational Impact                                                                                                            |
| :-------------- | :---------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- |
| `#386`          | Truncated `DATA` frame leaves `remaining_data > 0` and triggers an assertion panic in `poll_next`                             | Remote peer can crash an `h3` task/worker unless panic isolation (`catch_unwind` / task abort) or a patched build is enforced |
| `#372`          | Zero-length `DATA` frames cause `recv_data()` to signal premature EOF                                                         | Interop failure against compliant HTTP/3 peers/proxies that emit empty `DATA` frames                                          |
| `#376`          | Unidirectional stream is not accepted until additional payload bytes arrive after the stream header                           | Stall/deadlock risk for control or custom uni-streams that open eagerly before sending payload                                |
| `#338`          | `FrameStream::poll_next` / `poll_data` discards buffered bytes when a QUIC connection error arrives in the same receive batch | Silent tail truncation when peers close connections immediately after sending a final response                                |
| `#361`          | `h3-quinn` defers `STOP_SENDING` during an outstanding read until the read completes, sending error code `0`                  | Delayed backpressure/cancellation and incorrect HTTP/3 error signaling                                                        |
| `#352` / `#350` | No independently pollable request-reset or peer `STOP_SENDING` notification                                                   | Streaming handlers cannot detect peer cancellation without actively attempting to write                                       |
| `#262`          | Underlying QUIC streams are not reset when `RequestStream` is dropped                                                         | Resource and flow-control credit leaks on early handler returns or timeouts                                                   |

### 3. `h3-webtransport` Spec & Security Gaps

For WebTransport workloads, `h3-webtransport` lags dedicated WebTransport crates across both correctness and security enforcement ([hyperium/h3 issues](https://github.com/hyperium/h3/issues)):

- **Incorrect session IDs (`#388`)**: `session_id()` returns the `CONNECT` stream index rather than its actual QUIC stream ID, producing wrong IDs on every session after stream `0`.
- **Unenforced session limits (`#355`)**: `max_webtransport_sessions` is advertised in HTTP/3 `SETTINGS` but not enforced on incoming `CONNECT` requests, weakening DoS bounding.
- **Post-400 session creation (`#354`) & missing validation hook (`#367`)**: Invalid WebTransport `CONNECT` requests can still return `Ok(WebTransportSession)` after responding with HTTP `400`, and there is no pre-accept user validation hook on `CONNECT` headers/origin/auth tokens.
- **Missing lifecycle & browser interop (`#349`, `#347`, `#327`)**: No session-close send/receive API (`#349`), missing Safari / `Network.framework` hybrid WebTransport negotiation and initial flow-control capsules (`#347`), and `WebTransportSession` consumes ownership of `Connection<C, B>` (`#327`), complicating multi-session multiplexing on one QUIC connection.

## Comparative Matrix: Rust HTTP/3 & WebTransport Stacks

| Stack                                                                                                                                                                    | Language / Crypto                   | Transport Coupling                                           | HTTP/3 & QPACK Maturity                                                  | WebTransport Readiness                                    | Best Fit in `developing-today/code`                                                                    |
| :----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------- | :----------------------------------------------------------- | :----------------------------------------------------------------------- | :-------------------------------------------------------- | :----------------------------------------------------------------------------------------------------- |
| **`hyperium/h3` (`0.0.9`)**                                                                                                                                              | Pure Rust (crypto via QUIC backend) | Trait-generic (`h3-quinn`, `s2n-quic-h3`, `h3-msquic-async`) | Experimental; `#379` QPACK DoS + `#386` panic + `#372`/`#338` frame bugs | Weak (`h3-webtransport` `#388`, `#355`, `#354`, `#347`)   | Internal/trusted-mesh HTTP/3 experiments or behind an edge proxy once `#379`/`#386` are verified fixed |
| **Cloudflare [`quiche`](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)**                                                      | Rust + BoringSSL (`boring5` PQ)     | Integrated sans-IO QUIC + HTTP/3                             | Production edge-hardened (Cloudflare fleet)                              | HTTP/3 datagrams + MASQUE                                 | Public internet edge ingress, MASQUE, and post-quantum TLS terminations                                |
| **Mozilla [`neqo`](./mozilla-neqo-020-to-037-2025-2026-sans-io-rust-quic-http3-nss-reset-stream-at-and-nesquic-qlog-overhead-vs-noq-quinn-quiche-and-s2n-quic-2026.md)** | Rust + NSS                          | Integrated sans-IO QUIC + HTTP/3                             | Production browser-hardened (Firefox)                                    | Browser-aligned WebTransport & `RESET_STREAM_AT`          | Strict RFC compliance benchmarks and client interop testing                                            |
| **[`wtransport`](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)**                          | Pure Rust (`rustls`)                | Built on `quinn`                                             | Purpose-built HTTP/3 subset for WebTransport                             | Production-ready (`accept_with_headers`, browser interop) | Standalone browser-to-Rust WebTransport servers in `id`                                                |
| **[`moq-dev/web-transport`](./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md)**                                     | Pure Rust                           | `iroh` / `noq` / `quinn` / `qmux`                            | Focused WebTransport framing                                             | Multi-backend + UniFFI bindings                           | `id` P2P/relay transport unification over `iroh`                                                       |

## Recommendations for `id` and `fleet`

1. **Keep `hyperium/h3` off direct public ingress until hardened**: If `fleet` adopts `h3` for pure-Rust HTTP/3 RPC or control-plane traffic, terminate untrusted public HTTP/3 at Cloudflare or Envoy ([HTTP/3 MASQUE & Envoy hardening](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)) or use `quiche`, and enforce explicit `max_field_section_size` plus per-connection task isolation so `#386`-class panics cannot bring down the process.
2. **Do not use `h3-webtransport` for `id` browser ingress**: Issues `#388` (broken `session_id()`), `#355` (unenforced session cap), `#354`/`#367` (missing `CONNECT` auth/validation), and `#347` (Safari hybrid negotiation) make `h3-webtransport` unsuitable for `id`. Standardize on `wtransport` for direct browser-to-Rust WebTransport or `moq-dev/web-transport` when unifying with `iroh`.
3. **Add a regression harness if `h3` is ever vendored**: Before enabling `h3` in any `fleet` service, add adversarial tests covering (a) high-expansion QPACK header blocks (`#379`), (b) truncated `DATA` frames (`#386`), (c) zero-length `DATA` frames (`#372`), and (d) `RequestStream` drop reset behavior (`#262`).

## Related Catalog Entries

- [`quinn-rs` QUIC Transport for Iroh and HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
- [Cloudflare `quiche` (`0.26`–`0.30.2`)](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
- [Mozilla `neqo` (`0.20`–`0.37`)](./mozilla-neqo-020-to-037-2025-2026-sans-io-rust-quic-http3-nss-reset-stream-at-and-nesquic-qlog-overhead-vs-noq-quinn-quiche-and-s2n-quic-2026.md)
- [AWS `s2n-quic` (`1.93`)](./aws-s2n-quic-193-2025-2026-rust-quic-kani-formal-verification-and-dec-2026-dos-advisories-2026.md)
- [`msquic` (`v2.5`–`v2.6`)](./msquic-v25-to-v26-2025-2026-cross-platform-c-quic-windows-kernel-smb-over-quic-and-noms-2026-dpdk-2026.md)
- [`wtransport` (`0.6`–`0.7.2`)](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- [`moq-dev/web-transport` Workspace](./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md)
- [HTTP/3 MASQUE, Cloudflare Privacy Proxy Mesh, and Envoy Hardening](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)

## References

- [`lib.rs/crates/h3`](https://lib.rs/crates/h3) — Release dates (`0.0.0`–`0.0.9`), download metrics, dependency list, and crate metadata
- [`crates.io/crates/h3/0.0.8`](https://crates.io/crates/h3/0.0.8) — License, experimental status, and `hyper` integration goal
- [`github.com/hyperium/h3/issues`](https://github.com/hyperium/h3/issues) — Open issues `#388`, `#386`, `#379`, `#376`, `#372`, `#367`, `#361`, `#355`, `#354`, `#352`, `#350`, `#349`, `#347`, `#338`, `#327`, `#298`, and `#262`
- [Safeguard: QPACK Amplification in HTTP/3 Servers](https://safeguard.sh/resources/blog/qpack-amplification-http3-servers) — FoxIO "Header Accordions" (`RFC 9204` / `RFC 9114` §4.2.2) technical analysis
- [Hackaday: This Week in Security (Oct 23, 2026)](https://hackaday.com/2026/10/23/this-week-in-security-record-patch-tuesday-phps-bad-time-the-oldest-vuln-ai-armies-and-more/) — October 2026 QPACK Header Accordions disclosure summary
- [QUIC Interop Runner](https://interop.seemann.io/) — Live HTTP/3 and QUIC interoperability matrix
