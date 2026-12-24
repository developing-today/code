# AWS `s2n-quic` (`1.93.0`, 2025–2026): Pure-Rust QUIC, Kani Formal Verification & Dec 2026 High-Severity DoS Advisories

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Kani: A Model Checker for Rust (ASE 2026 / `arXiv:2607.01504v1`, Jul 1, 2026)](https://arxiv.org/html/2607.01504v1)
  - [ENISA EUVD — `EUVD-2026-154242` / `CVE-2026-150127` (`s2n-quic < 1.93.0`, Dec 11, 2026)](https://euvd.enisa.europa.eu/vulnerability/EUVD-2026-154242)
  - [ENISA EUVD — `EUVD-2026-154241` / `CVE-2026-149916` (`s2n-quic` FIPS, Dec 11, 2026)](https://euvd.enisa.europa.eu/vulnerability/EUVD-2026-154241)
  - [AWS Security Bulletin `2026-213-AWS` (`s2n-quic 1.93.0`, Dec 11, 2026)](https://aws.amazon.com/security/security-bulletins/rss/2026-213-aws/)
  - [AWS Networking Blog — QUIC-LB Support on Network Load Balancer (Nov 13, 2025)](https://aws.amazon.com/blogs/networking-and-content-delivery/introducing-quic-protocol-support-for-network-load-balancer-accelerating-mobile-first-applications/)

## Executive Summary

**AWS `s2n-quic`** (Apache 2.0) is Amazon's production pure-Rust implementation of IETF QUIC (`RFC 9000`), distinguishing itself from `quinn-rs` and `cloudflare/quiche` by integrating **Kani bounded model checking directly into CI** alongside fuzzing. As AWS expanded QUIC into managed infrastructure (e.g., Network Load Balancer QUIC-LB support in Nov 2025 cutting mobile latency by 25–30%), `s2n-quic` reached **`v1.93.0` on December 11, 2026**—a mandatory security release remediating two **CVSS 4.0 `8.7` (High)** remote unauthenticated denial-of-service advisories (`CVE-2026-150127` and `CVE-2026-149916`).

## Formal Verification in Production CI (ASE 2026 Findings)

In its July/October 2026 ASE paper (_Kani: A Model Checker for Rust_), AWS documented how `s2n-quic` runs **102 Kani proof harnesses in 23 minutes** on every code change using CBMC + SAT/SMT backends (MiniSat, Kissat, CaDiCaL, Z3, cvc5, Bitwuzla):

- **Catching Encoding-Boundary Bugs Fuzzers Miss**: Kani caught subtle `try_fit` encoding-boundary assertion failures in `s2n-quic` that had survived unit tests and **16 million fuzzing iterations**.
- **Scope Boundary**: Kani proves panic-freedom and postconditions for sequential code within harness input bounds—it does **not** verify multi-connection resource-exhaustion budgets or async/FIPS-provider state-machine DoS paths, which is precisely where December 2026's two advisories surfaced.

## December 11, 2026 Security Advisories (Fixed in `v1.93.0`)

| Advisory                                                                            | CVSS 4.0       | Affected Versions                                                                     | Impact & Remediation                                                                                                                                                                                                 |
| :---------------------------------------------------------------------------------- | :------------- | :------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`CVE-2026-150127`** / `EUVD-2026-154242`                                          | **8.7 (High)** | `s2n-quic < 1.93.0`                                                                   | Remote unauthenticated peer sends crafted QUIC frames to exhaust memory and CPU on a QUIC endpoint, causing DoS across all connections; upgrade to **`v1.93.0+`**                                                    |
| **`CVE-2026-149916`** / `EUVD-2026-154241` / `GHSA-phqj-4v6c-p78g` / `2026-213-AWS` | **8.7 (High)** | `s2n-quic 1.38.0–1.92.0` (`s2n-quic-crypto 0.38.0–0.92.0`) with **FIPS TLS provider** | Remote unauthenticated peer triggering a key update or retry causes FIPS-enabled server to drop all QUIC connections and stop accepting new ones until restart; upgrade to **`v1.93.0+`** (`s2n-quic-crypto 0.93.0`) |

## Positioning vs. `quinn-rs` and `cloudflare/quiche`

- **`quinn-rs`**: Remains the ecosystem default for **Iroh** and pure-Rust P2P/HTTP3 stacks due to ergonomic `quinn-proto` sans-IO separation and broad community adoption.
- **`cloudflare/quiche 0.30.2`**: Pairs natively with `boring-rs 5.x` and Cloudflare Pingora `0.9.0` for C-FFI/BoringSSL edge proxies.
- **`s2n-quic 1.93.0`**: Strongest choice for **AWS/FIPS-regulated environments** and as a blueprint for applying **Kani proof harnesses** to binary wire-codec parsers in `developing-today/code` (`id`, `fleet`).

## Related Research

- Starter synthesis: [AWS `s2n-quic 1.93` Kani Harnesses vs. `quinn-rs` & `cloudflare/quiche` for `id` & `fleet`](./aws-s2n-quic-193-kani-harnesses-vs-quinn-rs-and-cloudflare-quiche-for-id-and-fleet-2026.md)
- Companion QUIC stacks: [`quinn-rs` QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md) and [Cloudflare `quiche` (`0.26`–`0.30.2`)](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
