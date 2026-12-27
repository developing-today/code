# IETF DAP (`draft-ietf-ppm-dap-21`) & VDAF (`draft-irtf-cfrg-vdaf-22`) (2025–2026): `Prio3L1BoundSum`, `libprio-rs 0.18`, ISRG Divvi Up `janus`, and Cloudflare `daphne` for Privacy-Preserving Telemetry in `id`, `fleet`, and Workers

- **Status**: Living Research Reference (Verified December 2026)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Primary Issue Reference**: Refs #20785
- **Scope**: Multi-party privacy-preserving measurement using IETF Distributed Aggregation Protocol (DAP) and IRTF Verifiable Distributed Aggregation Functions (VDAFs), Rust implementations (`divviup/libprio-rs`, `divviup/janus`, `cloudflare/daphne`), Wasm/Android client integration, Sybil/collusion threat models, and synergy with OHTTP (`RFC 9458`), HPKE (`RFC 9180`), and Privacy Pass (`RFC 9576`) for `developing-today/code`.
- **Related Catalog Notes**:
  - [Oblivious HTTP (`RFC 9458`) and Binary HTTP (`RFC 9292`) Privacy Relays](./oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026.md)
  - [OHTTP Privacy Relay and Chunked OHTTP for `id` and `fleet` (Starter)](./ohttp-privacy-relay-and-chunked-ohttp-for-id-and-fleet-starter.md)
  - [Privacy Pass (`RFC 9576` to `RFC 9578`) Anonymous Tokens for Edge and MoQ](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)
  - [Privacy Pass Anonymous Rate Limiting on Cloudflare Workers (Starter)](./privacy-pass-anonymous-rate-limiting-on-cloudflare-workers-starter.md)
  - [IETF X-Wing (`draft-11`) and HPKE (`RFC 9180`) Hybrid KEM for `id` and `fleet`](./ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md)
  - [Cloudflare Cap'n Web (2025–2026): Promise-Pipelining Object-Capability RPC on Workers](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)

## 1. Executive Summary

Privacy-preserving measurement has crossed from academic cryptography into Internet-scale production infrastructure. By December 2026, ISRG's **Divvi Up** service (running its Rust **`janus`** aggregator) has operated in production for **more than three years**, processing **billions of real-user contributions** from Mozilla Firefox and partner applications ([2026 ISRG Annual Report, Dec 15, 2026](https://isrg.org/documents/2026-ISRG-Annual-Report.pdf)). On the standards track, both core specifications are at final pre-RFC maturity:

1. **VDAF (`draft-irtf-cfrg-vdaf-22`, Aug 14, 2026)** has completed its IRTF CFRG research-group process and entered final review ahead of RFC publication ([`draft-irtf-cfrg-vdaf-22`](https://datatracker.ietf.org/doc/draft-irtf-cfrg-vdaf/); [2026 ISRG Annual Report](https://isrg.org/documents/2026-ISRG-Annual-Report.pdf)).
2. **DAP (`draft-ietf-ppm-dap-21`, Dec 3, 2026)** is nearing IETF PPM completion, tracking `vdaf-20`+, adding verification key IDs to aggregation jobs (`#766`), collection job extensions, multi-report batch uploads (`#686`), truncated `time_precision` timestamps, and a companion **Attribution API** extension draft (`draft-ietf-ppm-dap-attribution-00`, Nov 26, 2026) ([`draft-ietf-ppm-dap-21`](https://datatracker.ietf.org/doc/draft-ietf-ppm-dap/); [`draft-ietf-ppm-dap-attribution-00`](https://www.ietf.org/archive/id/draft-ietf-ppm-dap-attribution-00.html)).
3. **Differential-Privacy-Ready VDAF (`Prio3L1BoundSum`)**: Jointly defined by Divvi Up and Mozilla and adopted by the IETF PPM WG, `Prio3L1BoundSum` enforces an $L_1$-norm bound on client vector inputs so aggregators can compose DAP directly with calibrated differential privacy noise ([2025 ISRG Annual Report](https://www.abetterinternet.org/documents/2025-ISRG-Annual-Report.pdf)).

For `developing-today/code`, DAP + VDAF unlocks **zero-trust product telemetry, crash/feature-usage counters, and federated health metrics** across `id` (Wasm/Android/desktop), `launchpad`, and `fleet` without ever collecting raw per-user event logs — provided we pair two genuinely independent administrative domains (for example, a self-hosted `janus` Leader on Talos + CloudNativePG paired with a `daphne` Helper on Cloudflare Workers/Durable Objects or ISRG Divvi Up) and layer **OHTTP (`RFC 9458`)** + **Privacy Pass (`RFC 9576`)** to close IP-linkage and Sybil gaps.

## 2. Protocol Architecture & Trust Model

DAP executes across four distinct roles:

| Role | Responsibility | What It Sees | Trust Assumption |
| :--- | :--- | :--- | :--- |
| **Client** (`id` app, browser Wasm, Android) | Encodes a measurement into two secret shares via a VDAF (`shard()`), encrypts each share under the respective Aggregator's HPKE (`RFC 9180`) public key, and uploads the report to the Leader. | Its own plaintext measurement. | Honest clients follow protocol; malicious clients may submit malformed/out-of-range shares (caught by VDAF zero-knowledge verification) or launch Sybil floods. |
| **Leader Aggregator** (e.g., `janus` on Talos or `daphne` on Workers) | Receives client reports, coordinates two-party VDAF verification (`ping-pong` verification jobs) with the Helper, accumulates valid shares into batch buckets, and delivers its aggregate share to the Collector. | Client IP/transport metadata (unless fronted by OHTTP), its own secret share, and verification transcript. | **Non-collusion**: Must not collude with the Helper. |
| **Helper Aggregator** (separate administrative domain) | Decrypts its HPKE-encrypted share, runs VDAF verification alongside the Leader, and returns its aggregate share (encrypted to the Collector's HPKE key). | Only its own secret share and verification transcript (never client IP). | **Non-collusion**: Operated by an independent organization/cloud account. |
| **Collector** (`fleet` analytics pipeline) | Issues collection jobs for a batch (`min_batch_size` enforced), decrypts both aggregate shares, and sums them to recover the final aggregate statistic. | Only the final aggregate over $\ge 	ext{min\_batch\_size}$ reports (plus optional DP noise). | Cannot reconstruct individual client measurements if at least one Aggregator is honest and batch size is sufficient. |

### 2.1 How VDAF Verification Prevents Poisoning

Plain additive secret sharing lets a single malicious client submit a share encoding `1,000,000,000` for a binary `0/1` counter, corrupting the entire batch without either server noticing. VDAFs (`Prio3`, `Poplar1`, `Prio3L1BoundSum`) pair secret sharing with **non-interactive zero-knowledge proofs (FLP — Fully Linear Proofs)** split across both Aggregators:

- In **`draft-irtf-cfrg-vdaf-15` to `-22`**, the 2-party verification flow was simplified into a clean **ping-pong API** (`prep_init()` computes the first verification share; state objects carry outbound messages), and DAP (`draft-ietf-ppm-dap-13`+) requires VDAFs whose aggregation is **order-insensitive** so Aggregators can stream and parallelize batch buckets ([`draft-irtf-cfrg-vdaf-22`](https://datatracker.ietf.org/doc/draft-irtf-cfrg-vdaf/); [`draft-ietf-ppm-dap-21`](https://datatracker.ietf.org/doc/draft-ietf-ppm-dap/)).
- In **`draft-ietf-ppm-dap-18` to `-21`**, the specification renamed VDAF "preparation" to **"verification"** (`#759`), simplified media types (`#752`), added **verification key IDs** to aggregation jobs (`#766`) to support clean key rotation, and standardized **multi-report uploads** (`#686`) so mobile/offline clients can flush queued measurements in a single HTTP request.

## 3. Rust Implementation Landscape (Late 2026)

| Project | Maintainer | License | Role & Runtime | Draft / Feature Highlights (2025–2026) |
| :--- | :--- | :--- | :--- | :--- |
| **[`divviup/libprio-rs`](https://github.com/divviup/libprio-rs)** (`prio` crate) | ISRG / Divvi Up | MPL-2.0 | Pure-Rust VDAF cryptography library (`Prio3`, `Poplar1`, `XofTurboShake128`) | `0.18` (`main`) targets `draft-irtf-cfrg-vdaf-18` (compatible with `dap-17+`). Supports `wasm-compat` (`getrandom/js` for `wasm32-unknown-unknown`), `multithreaded` (`rayon`), SemVer-checked public API (`cargo-check-external-types`), and Cloudflare/Armando Faz-Hernandez `Prio3` algorithmic speedups. |
| **[`divviup/janus`](https://github.com/divviup/janus)** | ISRG / Divvi Up | MPL-2.0 | Production Rust DAP Leader & Helper Aggregator (standard cloud/Kubernetes web service + PostgreSQL) | Powers ISRG Divvi Up in production for 3+ years across billions of Firefox contributions. Maintains versioned release branches per DAP draft; integrates OHTTP and Differential Privacy. |
| **[`cloudflare/daphne`](https://github.com/cloudflare/daphne)** | Cloudflare | BSD-3-Clause | Rust DAP Aggregator (`daphne_worker`) built on **Cloudflare Workers + Durable Objects** | Maps DAP batch buckets and replay protection onto Durable Objects; natural match for a serverless edge Helper or Leader alongside Cloudflare's OHTTP Relay/Gateway stack. |

*Note on `libprio-rs` SemVer & Draft Discipline*: `libprio-rs` maintains dedicated `release/x.y` branches per VDAF/DAP draft pair (`0.16` tracked `vdaf-13`/`dap-13` and was retired Aug 28, 2025; `0.18` tracks `vdaf-18`/`dap-17+`). Production adopters must pin exact `dap` / `vdaf` draft versions across Client, Leader, Helper, and Collector because minor draft bumps change HPKE domain-separation labels (`"dap-18"` -> `"dap-19"`).

## 4. Failure Modes, Security Boundaries & Sybil Mitigations

DAP's cryptographic privacy guarantee is narrow and explicit — violating surrounding operational boundaries breaks privacy even when the VDAF math is sound:

1. **Collusion Destroys Privacy Immediately**: If the same organization operates both Leader and Helper inside a single cloud account or Kubernetes cluster, DAP degrades to expensive plaintext telemetry. **Rule**: Never self-host both Aggregators for user-facing privacy claims; pair a self-hosted Aggregator (`janus` on Talos) with an independent Helper operator (e.g., ISRG Divvi Up or a separate Cloudflare account/partner running `daphne`).
2. **Transport Metadata Leakage (Leader Sees Client IP)**: Without a proxy, the Leader observes client IP addresses, timestamps, and upload cadence. Pair DAP uploads with **Oblivious HTTP (`RFC 9458`)** — e.g., Cloudflare OHTTP Relay/Gateway (`pvcli` open-sourced April 2026; self-serve OHTTP Gateway beta July/Sept 2026) — and honor DAP's mandatory `time_precision` timestamp truncation so timing correlation cannot link reports.
3. **Sybil & Replay Poisoning**: VDAF proofs verify that *each individual report* is within range (e.g., `0` or `1`), **not** that a single attacker hasn't forged 50,000 valid reports to skew an aggregate or isolate a single honest user in a small batch. Mitigate with:
   - **Anonymous client attestation** via **Privacy Pass (`RFC 9576`–`9578`)** tokens or platform attestation on Android/iOS before the Leader accepts a report.
   - **Strict `min_batch_size` enforcement** and **replay protection** (report ID deduplication across the batch window).
   - **Central or Distributed Differential Privacy** (`Prio3L1BoundSum` + noise) when publishing aggregates across overlapping cohorts or repeated queries (see also `draft-kale-agntcy-federated-privacy-02`, Jul 2026, on cross-round privacy budget accounting).
4. **Payload & CPU Overhead Under Matched Input Rules**: Recent December 2026 analysis ([Input Validation in Multi-server Private Aggregation, Dec 10, 2026](https://www.researchgate.net/publication/418620937_Input_Validation_in_Multi-server_Private_Aggregation_Security_Conditions_and_Payload_Costs_under_Matched_Input_Rules)) highlights that complex VDAF validity predicates increase client upload payload size and Aggregator verification CPU; keep `Prio3` vectors compact (`Prio3Count`, `Prio3Sum`, `Prio3Histogram`, `Prio3L1BoundSum`) for mobile/Android battery budgets.

## 5. Cross-Platform (`wasm32`, Android, Rust) & Relevance to `developing-today/code`

- **Browser / `id-web` (`wasm32-unknown-unknown`)**: `libprio-rs` (`prio` crate) ships first-class `wasm-compat` support (`getrandom/js`), allowing `id-web` to shard telemetry reports directly inside the browser before transmitting HPKE-encrypted shares over `fetch` (or through Cloudflare OHTTP Relay).
- **Android / `launchpad` & `id` Mobile**: The same pure-Rust `prio` crate compiles cleanly to `aarch64-linux-android` via UniFFI or JNI without OpenSSL/C dependencies (`crypto-dependencies` uses pure-Rust RustCrypto + `XofTurboShake128`). Multi-report batch upload (`draft-ietf-ppm-dap-16+`) lets Android clients buffer reports while offline and flush once when Wi-Fi/charging constraints permit (respecting Android Doze).
- **`fleet` & Cloudflare Workers Architecture**:
  - **Pattern A (Zero-Ops Helper)**: Run `divviup/janus` as a Leader on Talos + CloudNativePG (backed by our existing PostgreSQL 18 stack) and pair with an external Helper (ISRG Divvi Up or a partner `daphne` instance).
  - **Pattern B (Edge-Native Serverless)**: Deploy `cloudflare/daphne` on Cloudflare Workers + Durable Objects as one Aggregator, fronted by Cloudflare OHTTP Relay + Privacy Pass rate-limiting, paired with a Talos-hosted `janus` Aggregator in a separate administrative domain for internal/federated `fleet` benchmarks.
- **What DAP Does *Not* Replace**: DAP is strictly for **aggregate population statistics** (counts, sums, histograms, bounded vectors). Do not try to force per-user debugging logs, distributed traces, or interactive CRDT sync through DAP — keep those on local-first encrypted stores (`iroh`, `automerge`, `keyhive`) or opt-in support bundles.

## 6. Open Questions & Follow-Up Verification

1. **Wait for Final RFC Numbers (`dap` / `vdaf`) Before Freezing Wire Formats**: Both `draft-irtf-cfrg-vdaf-22` (in final review) and `draft-ietf-ppm-dap-21` (Dec 2026) are close to RFC publication. Prototype against `libprio-rs 0.18` now, but treat wire formats as versioned per-task configs until RFC publication stabilizes the final `"dap-*"` domain-separation tag.
2. **Measure `libprio-rs 0.18` Wasm Bundle Size & Android Shard Latency**: Benchmark `prio` (`wasm-compat`, `Prio3Count` and `Prio3L1BoundSum`) in `id-web` and on `aarch64-linux-android` to verify gzipped Wasm footprint and per-report sharding cost.
3. **Evaluate IETF SCITT (`RFC 9943` / `draft-ietf-scitt-scrapi-11`) & Chunked OHTTP (`draft-ietf-ohai-chunked-ohttp-08`)**: Queue dedicated Lane 2 articles covering SCITT transparency logs (complementing our `c2pa` / `sigstore` / `sigsum` notes) and Chunked OHTTP + Cloudflare OHTTP Gateway/`pvcli` (refreshing our earlier OHTTP note).

## 7. References

1. [IETF Datatracker — `draft-ietf-ppm-dap-21`: Distributed Aggregation Protocol for Privacy Preserving Measurement (Dec 3, 2026)](https://datatracker.ietf.org/doc/draft-ietf-ppm-dap/) — Core DAP protocol specification (`dap-19` version tag, verification key IDs `#766`, multi-report upload `#686`, Sybil considerations).
2. [IETF Datatracker — `draft-irtf-cfrg-vdaf-22`: Verifiable Distributed Aggregation Functions (Aug 14, 2026)](https://datatracker.ietf.org/doc/draft-irtf-cfrg-vdaf/) — VDAF specification (`Prio3`, `Poplar1`, ping-pong verification API, `RFC 9846` alignment).
3. [IETF Datatracker — `draft-ietf-ppm-dap-attribution-00`: DAP Extensions for the Attribution API (Nov 26, 2026)](https://www.ietf.org/archive/id/draft-ietf-ppm-dap-attribution-00.html) — Mozilla's DAP attribution extension referencing `vdaf-22`.
4. [ISRG 2026 Annual Report (Dec 15, 2026)](https://isrg.org/documents/2026-ISRG-Annual-Report.pdf) — Production status of Divvi Up (`janus`), 3+ years of operation across billions of Firefox contributions, and VDAF final-review milestone.
5. [ISRG 2025 Annual Report](https://www.abetterinternet.org/documents/2025-ISRG-Annual-Report.pdf) — `Prio3L1BoundSum` VDAF with Mozilla, Cloudflare/Armando Faz-Hernandez `Prio3` optimizations, OHTTP + Differential Privacy integration, and Late Report Binding Extensions.
6. [GitHub — `divviup/libprio-rs`](https://github.com/divviup/libprio-rs) — Pure-Rust MPL-2.0 VDAF crate (`0.18`, `wasm-compat`, `XofTurboShake128`, release-branch draft mapping).
7. [GitHub — `divviup/janus`](https://github.com/divviup/janus) — ISRG's Rust DAP Aggregator implementation.
8. [Cloudflare Blog — Privacy Tag (2025–2026)](https://blog.cloudflare.com/tag/privacy/) — Cloudflare OHTTP Gateway closed beta, OHTTP Relay rename (Jul/Sep 2026), `pvcli` open-source CLI (Apr 21, 2026), and Post-Quantum Privacy Pass (Nov 5, 2026).
9. [ResearchGate — Input Validation in Multi-server Private Aggregation (Dec 10, 2026)](https://www.researchgate.net/publication/418620937_Input_Validation_in_Multi-server_Private_Aggregation_Security_Conditions_and_Payload_Costs_under_Matched_Input_Rules) — Security conditions and payload cost analysis referencing `libprio-rs 0.18`.
10. [IETF Datatracker — `draft-kale-agntcy-federated-privacy-02`: Privacy-Preserving Federated Learning Architecture (Jul 2, 2026)](https://datatracker.ietf.org/doc/draft-kale-agntcy-federated-privacy/02/) — Contrast between one-shot DAP tasks and iterative cross-round differential-privacy accounting and Sybil controls.
