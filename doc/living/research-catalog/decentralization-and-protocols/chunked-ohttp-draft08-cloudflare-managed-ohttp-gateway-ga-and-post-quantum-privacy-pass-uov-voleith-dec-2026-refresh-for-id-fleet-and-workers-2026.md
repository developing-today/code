# Chunked OHTTP (`draft-ietf-ohai-chunked-ohttp-08`), Cloudflare Managed OHTTP Gateway GA & Post-Quantum Privacy Pass (UOV + VOLEitH): Late-2026 Refresh for `id`, `Fleet` & Cloudflare Workers

- **Status**: Living Research Refresh (Producer-complete, statically audited)
- **Category**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Last Verified**: 2026-12-27
- **Related Issues**: `Refs #20785`
- **Refreshes & Extends**:
  - [Oblivious HTTP (RFC 9458) & Binary HTTP (RFC 9292) Privacy Relays](./oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026.md)
  - [OHTTP Privacy Relay & Chunked OHTTP Starter for `id` and `Fleet`](./ohttp-privacy-relay-and-chunked-ohttp-for-id-and-fleet-starter.md)
  - [Privacy Pass (RFC 9576–9578) Anonymous Tokens for Edge & MoQ](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)
  - [Privacy Pass Anonymous Rate Limiting on Cloudflare Workers Starter](./privacy-pass-anonymous-rate-limiting-on-cloudflare-workers-starter.md)
- **Companion Entries**:
  - [IETF X-Wing (`draft-11`) & HPKE (RFC 9180) ML-KEM-768 + X25519 Hybrid KEM](./ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md)
  - [IETF DAP (`-21`) & VDAF (`-22`): `libprio-rs 0.18`, Divvi Up `janus` & Cloudflare `daphne`](./ietf-dap-21-and-vdaf-22-2025-2026-prio3l1boundsum-libprio-rs-018-divviup-janus-and-cloudflare-daphne-privacy-preserving-telemetry-for-id-fleet-and-workers-2026.md)
  - [IETF Merkle Tree Certificates (`plants-09`), Cloudflare CA, Chrome & Let's Encrypt](./ietf-merkle-tree-certificates-plants-09-cloudflare-ca-chrome-and-lets-encrypt-2026.md)

## Executive Summary

Between July and December 2026, three major milestones reshaped the practical deployment and post-quantum roadmap for **Oblivious HTTP (OHTTP)** and **Privacy Pass**—the two IETF privacy-preserving edge primitives most directly applicable to `id`, `Fleet`, `Launchpad`, and Cloudflare Workers:

1. **Chunked OHTTP Reached the RFC Editor Queue (`draft-ietf-ohai-chunked-ohttp-08`, Dec 15, 2026)**: Authored by Tommy Pauly (Apple) and Martin Thomson, `draft-ietf-ohai-chunked-ohttp-08` entered **IESG RFC Editor Queue 296** (`Awaiting Formatting, Awaiting Reference Checker`) as a Proposed Standard ([IETF Datatracker `draft-ietf-ohai-chunked-ohttp-08`](https://datatracker.ietf.org/doc/draft-ietf-ohai-chunked-ohttp/); [OHAI WG Page](https://datatracker.ietf.org/wg/ohai/)). It removes RFC 9458's full-body buffering requirement by enabling progressive HPKE chunk encryption/decryption, **Informational (`1xx`) responses**, and streaming over Indeterminate-Length Binary HTTP (`RFC 9292` §3.2). Alongside the spec, Rust [`bhttp 0.8.0`](https://lib.rs/crates/bhttp) (Jul 15, 2026) adopted Rust 2024 edition while [`martinthomson/ohttp`](https://github.com/martinthomson/ohttp) exposes experimental `stream` chunked-OHTTP reading with `rust-hpke` or `nss` backends.
2. **Cloudflare Managed OHTTP Gateway Hit General Availability (Dec 10–18, 2026)**: Following its October 2, 2026 closed beta (which also renamed Privacy Gateway to **Cloudflare OHTTP Relay**), Cloudflare launched **Cloudflare OHTTP Gateway** as a self-serve add-on across Pro, Business, and Enterprise CDN plans at **\$5 per million requests** with a **1 million requests/month free tier**, configurable via Dashboard or API (`Zone Settings Write`) ([Cloudflare Changelog, Dec 18, 2026](https://developers.cloudflare.com/changelog/post/2026-12-10-ohttp-gateway-launch/); [Cloudflare OHTTP Gateway Announcement, Oct 2, 2026](https://blog.cloudflare.com/announcing-cloudflare-ohttp-gateway)).
3. **Post-Quantum Privacy Pass Moved from Theory to Millisecond Prototypes (Nov 6, 2026)**: Cloudflare Research ([`blog.cloudflare.com/vole-mole`](https://blog.cloudflare.com/vole-mole)) and [`appliedpqc.io`](https://appliedpqc.io/blog-privacy-pass-post-quantum.html) demonstrated that combining **UOV (`uov-Ip`)** multivariate signatures with **VOLE-in-the-head (VOLEitH / FAEST-EM-128s)** zero-knowledge proofs yields three post-quantum anonymous credential schemes—**PoMFRIT** (`< 1 KB` issuance / `4.3 KB` presentation), **VOLE-IHAT** (issuer-hiding, `5.6 KB` / `6.5 KB`), and **VOLE-ACT** (hidden-balance credit tokens, `5.4 KB` / `12.0 KB`)—all running in milliseconds, framed within Cloudflare's **Project Quantum Leap** (Dec 3, 2026), which pulled Cloudflare's full post-quantum deadline forward from 2029 to **2027** ([Cloudflare Project Quantum Leap](https://blog.cloudflare.com/project-quantum-leap/)).

## 1. Chunked OHTTP (`draft-ietf-ohai-chunked-ohttp-08`) & Rust `bhttp`/`ohttp`

### Architectural Delta vs. RFC 9458

Standard OHTTP (`RFC 9458`) encapsulates an entire Binary HTTP (`RFC 9292`) request or response in a single HPKE message, forcing both gateway and client to buffer the entire payload before decrypting byte 0. That works for DNS-over-OHTTP or small DAP telemetry reports, but breaks latency-sensitive or large payloads (LLM/AI streaming, progressive asset fetches, `103 Early Hints` / `1xx` responses).

[`draft-ietf-ohai-chunked-ohttp-08`](https://datatracker.ietf.org/doc/html/draft-ietf-ohai-chunked-ohttp-08) introduces new media types and incremental chunk encryption with four explicit design constraints:

| Dimension                | RFC 9458 (Single-Shot OHTTP)                                     | `draft-ietf-ohai-chunked-ohttp-08` (RFC Ed Queue 296)                                                                                        |
| :----------------------- | :--------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------- |
| **Decryption Latency**   | Full-message buffering required before first plaintext byte      | Progressive chunk-by-chunk encryption and decryption                                                                                         |
| **HTTP `1xx` Responses** | Not supported                                                    | Supported via incremental gateway response chunks                                                                                            |
| **Inner Framing**        | Known-Length or Indeterminate-Length BHTTP (`RFC 9292`)          | Decoupled chunk boundaries (OHTTP chunks need not align with BHTTP chunks); Indeterminate-Length BHTTP (§3.2) enables streaming construction |
| **Truncation Semantics** | Atomic fail-closed (message either decrypts completely or fails) | **Partial plaintext may be emitted before transport truncation**; applications must handle incomplete/truncated messages safely (§7)         |
| **Session Scope**        | Stateless single request/response                                | Still **non-session**—explicitly not for long-lived stateful sessions or as a replacement for proxied TLS                                    |

### Rust Implementation State (`martinthomson/ohttp` & `bhttp 0.8.0`)

- **`bhttp 0.8.0`** (released July 15, 2026, 17 releases total) migrated to **Rust 2024 edition** ([`lib.rs/crates/bhttp`](https://lib.rs/crates/bhttp)), providing `http` (parsing/generation) and `stream` (incremental reading, opt-in while stabilizing) features.
- **`ohttp`** ([`github.com/martinthomson/ohttp`](https://github.com/martinthomson/ohttp)) exposes `client` and `server` defaults, mutually exclusive `rust-hpke` (default, pure Rust—Wasm/Android friendly) vs. `nss` backends, and an experimental `stream` feature for reading chunked OHTTP messages. Both `rust-bhttp` and `rust-ohttp` also saw fresh Debian/Ubuntu universe packaging updates on December 8, 2026.
- **Cross-platform / Wasm / Android gap**: Pure-Rust `rust-hpke` + `bhttp` compiles cleanly to `wasm32` and Android targets, but because the `stream` feature in `ohttp` currently focuses on incremental reading and remains flagged as stabilizing, production `id` / `Launchpad` services should gate chunked-OHTTP streaming behind a feature flag and validate truncation handling before enabling it on untrusted networks.

## 2. Cloudflare Managed OHTTP Gateway GA & Relay Split (Oct–Dec 2026)

Previously, running an OHTTP deployment required operating both an independent **Oblivious Relay** (which sees client IPs but not plaintext) and an **Oblivious Gateway** (which holds HPKE keys and decrypts to plaintext, but never sees client IPs—e.g., Apple Private Cloud Compute or Flo Health Anonymous Mode).

On **December 10–18, 2026**, Cloudflare made **Cloudflare OHTTP Gateway** generally available ([Cloudflare Changelog](https://developers.cloudflare.com/changelog/post/2026-12-10-ohttp-gateway-launch/); [Oct 2 Announcement](https://blog.cloudflare.com/announcing-cloudflare-ohttp-gateway)):

- **Role Separation Warning (Critical Trust Boundary)**: Cloudflare now offers _both_ **Cloudflare OHTTP Relay** (renamed from Privacy Gateway) and **Cloudflare OHTTP Gateway**. To preserve OHTTP's non-collusion unlinkability guarantee, a deployment **must not** run both the Relay and the Gateway under the same operator (Cloudflare); pair Cloudflare OHTTP Gateway with an independent relay (e.g., Fastly, a self-hosted `Fleet` relay, or an `iroh`/partner relay), or pair Cloudflare OHTTP Relay with a self-hosted `ohttp` Rust gateway on your origin.
- **Commercial Economics**: **\$5 / million requests** with a **1 million requests/month free tier** on Pro, Business, and Enterprise CDN plans, enabled via Dashboard or API (`Zone Settings Write`). Origins receive plain HTTP with client IP addresses stripped.
- **Scope Limitation**: The December 2026 GA launch explicitly cites **RFC 9458** (single-shot OHTTP); Chunked OHTTP (`draft-ietf-ohai-chunked-ohttp-08`) support in the managed gateway is not yet announced and should be treated as unverified until documented.

## 3. Post-Quantum Privacy Pass: UOV + VOLEitH & Project Quantum Leap (Nov–Dec 2026)

### Threat Model: Forgery Breaks, Unlinkability Holds

Cloudflare's November 6, 2026 post ([`blog.cloudflare.com/vole-mole`](https://blog.cloudflare.com/vole-mole)) and independent technical analysis ([`appliedpqc.io`](https://appliedpqc.io/blog-privacy-pass-post-quantum.html)) draw a sharp cryptographic distinction for `RFC 9576`–`9578` Privacy Pass:

- **Unlinkability is unconditionally private**: Even a cryptographically relevant quantum computer cannot link already-issued RSA blind-signature tokens back to their issuance sessions.
- **Unforgeability fails under Shor's algorithm**: A quantum attacker could mint arbitrary valid tokens and bypass anonymous rate limits. Separately, a **classical** 2026 result from UC San Diego and Inria (`ePrint 2026/2131`) forged a **1024-bit** RSA signature by using a Privacy Pass issuer as a signing oracle—reinforcing why production deployments require at least **2048-bit RSA** today.

### Why UOV + VOLEitH Instead of Naive ML-DSA Blind Signatures

While NIST's **ML-DSA-44** (`2,420`-byte signatures vs. `64`-byte ECDSA-P256) is Cloudflare's production signature choice today (already rolled out for 1.1.1.1 DNSSEC on Sep 10, 2026 and opt-in in Cloudflare Workers alongside ML-KEM on Oct 1, 2026; [Cloudflare Post-Quantum Tag](https://blog.cloudflare.com/tag/post-quantum/)), proving ML-DSA verification inside a zero-knowledge proof for blind credentials is expensive over prime fields.

Instead, Cloudflare Research pairs **Unbalanced Oil and Vinegar (`uov-Ip`, Round-3 parameters)**—a multivariate quadratic signature over binary fields with a **135-byte signature**, **46,591-byte compressed public key** (cached once per issuer), and verification consisting of just **45 quadratic equations (952-bit witness)**—with **VOLE-in-the-head (VOLEitH, FAEST-EM-128s parameters)**, which proves degree-2 binary-field equations compactly:

| Construction           | Capability                                                                          | Issuance Overhead | Presentation Overhead             | Cryptographic Basis & Caveats                                                                   |
| :--------------------- | :---------------------------------------------------------------------------------- | :---------------- | :-------------------------------- | :---------------------------------------------------------------------------------------------- |
| **PoMFRIT (with UOV)** | Post-quantum blind signature (Baum et al., USENIX Security 2026, `ePrint 2026/109`) | `< 1 KB`          | `4.3 KB` (vs. `6.7 KB` with MAYO) | UOV + VOLEitH; optional hash-removal preimage masking relies on newer _one-more-UOV_ assumption |
| **VOLE-IHAT**          | Issuer-hiding anonymous token (hides which issuer signed)                           | `5.6 KB`          | `6.5 KB`                          | UOV + VOLEitH; prevents verifier from learning issuer identity                                  |
| **VOLE-ACT**           | Anonymous credit token with hidden balance                                          | `5.4 KB`          | `12.0 KB`                         | UOV + VOLEitH; supports private rate-limit/credit accounting                                    |

_Empirical vs. research status_: The authors report that all three constructions run in **milliseconds** and compare replacing RSA blind signatures with PoMFRIT to replacing ECDSA with ML-DSA ([`appliedpqc.io`](https://appliedpqc.io/blog-privacy-pass-post-quantum.html)). However, the implementation is explicitly **experimental, unaudited research code** with unstable APIs and wire formats—not ready for production deployment. Meanwhile, Cloudflare's **Project Quantum Leap** (Dec 3, 2026) accelerated its full post-quantum migration target from 2029 to **2027** (73% of human connections PQ-encrypted today; Q1 2027 PQ Merkle Tree Certificates; Q2 2027 PQ JWTs and PQ-authenticated TLS/SSH) ([`blog.cloudflare.com/project-quantum-leap/`](https://blog.cloudflare.com/project-quantum-leap/)).

## Concrete Relevance to `developing-today/code`

1. **`id`, `Launchpad` & `Fleet` Privacy Architecture**:
   - **Zero-ops OHTTP Gateway for small/medium traffic**: Cloudflare Managed OHTTP Gateway's **1M requests/month free tier** (and \$5/M thereafter) lets `id` or `Launchpad` strip client IP addresses from telemetry, relay discovery, or `DAP` (`draft-ietf-ppm-dap-21`) report uploads without maintaining custom HPKE gateway infrastructure—**provided** the Oblivious Relay is operated by an independent party (e.g., self-hosted `Fleet` relay or separate cloud provider).
   - **Chunked OHTTP readiness**: Use `bhttp 0.8.0` (Rust 2024) + `ohttp` (`rust-hpke`) for Rust/Wasm/Android clients, and design `id` request handlers to treat partial chunked payloads as untrusted/truncatable (`draft-ietf-ohai-chunked-ohttp-08` §7) rather than assuming atomic delivery.
2. **Cloudflare Workers & Post-Quantum Migration (`2027` Horizon)**:
   - Cloudflare Workers' opt-in **ML-KEM** and **ML-DSA** support (Oct 1, 2026) can be adopted immediately for `id` / `Fleet` control-plane tokens and authenticated origin pulls, aligning with Cloudflare's 2027 deadline.
   - Keep **Privacy Pass** on `RFC 9576`–`9578` with `>= 2048`-bit RSA for now (rejecting any 1024-bit RSA issuer keys per `ePrint 2026/2131`), while tracking **PoMFRIT / VOLE-IHAT / VOLE-ACT** for post-2027 anonymous rate-limiting and hidden-balance credit tokens (`VOLE-ACT` is a particularly strong fit for anonymous `Fleet`/relay quota metering).

## Primary Sources & References

- [IETF Datatracker: `draft-ietf-ohai-chunked-ohttp-08` (RFC Editor Queue 296, Dec 15, 2026)](https://datatracker.ietf.org/doc/draft-ietf-ohai-chunked-ohttp/)
- [IETF HTML Spec: `draft-ietf-ohai-chunked-ohttp-08`](https://datatracker.ietf.org/doc/html/draft-ietf-ohai-chunked-ohttp-08)
- [IETF OHAI Working Group Status](https://datatracker.ietf.org/wg/ohai/)
- [GitHub `martinthomson/ohttp` (Rust `ohttp` & `bhttp`)](https://github.com/martinthomson/ohttp)
- [Lib.rs `bhttp 0.8.0` (Jul 15, 2026, Rust 2024)](https://lib.rs/crates/bhttp)
- [Cloudflare Changelog: Managed OHTTP Gateway GA (Dec 10–18, 2026)](https://developers.cloudflare.com/changelog/post/2026-12-10-ohttp-gateway-launch/)
- [Cloudflare Blog: Announcing Cloudflare OHTTP Gateway & OHTTP Relay Rename (Oct 2, 2026)](https://blog.cloudflare.com/announcing-cloudflare-ohttp-gateway)
- [Cloudflare Blog: The Post-Quantum Future of Web Privacy (`vole-mole`, Nov 6, 2026)](https://blog.cloudflare.com/vole-mole)
- [AppliedPQC: Post-Quantum Privacy Pass — Anonymous Credentials from UOV and VOLE-in-the-Head (Nov 6, 2026)](https://appliedpqc.io/blog-privacy-pass-post-quantum.html)
- [Cloudflare Blog: Project Quantum Leap — Fully Post-Quantum in 2027 (Dec 3, 2026)](https://blog.cloudflare.com/project-quantum-leap/)
- [Cloudflare Blog: Post-Quantum Tag (Workers ML-KEM/ML-DSA, DNSSEC ML-DSA-44, PQ Origin Auth)](https://blog.cloudflare.com/tag/post-quantum/)
