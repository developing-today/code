# IETF Roughtime (`RFC 10049`) & Rust `roughenough v2.2.0` (2025–2026): Authenticated Time, Merkle Batching, Malfeasance Proofs, Dec 2026 ECDSA P-384 & ML-DSA UDP Size Limits, and Trade-Offs vs. NTS & RFC 3161 for `id` and `fleet`

- **Catalog lane**: Decentralization & Protocols (Research Library Lane 2)
- **Last verified**: 2026-12-26
- **Status**: Active living reference (`RFC 10049` finalized 2026; `roughenough v2.2.0` Oct 2026; P-384 proposal Dec 2026)
- **Related issues**: `Refs #20785`
- **Primary targets**: `pkgs/id` (offline certificate/UCAN expiry & tamper-evident witness timestamps), `fleet` & Talos bare-metal nodes (clock-less TLS/SPIFFE bootstrap), and Cloudflare Nix cache / transparency logs

## 1. Executive Summary

In 2026, the IETF Network Time Protocols (NTP) Working Group finalized **Roughtime** — advancing from `draft-ietf-ntp-roughtime-15` (Dec 2025) and `-17` (Feb 2026) through IESG approval (Apr 2026) to **`RFC 10049`** ([draft-ietf-ntp-roughtime-17](https://www.ietf.org/archive/id/draft-ietf-ntp-roughtime-17.html); [IETF NTP WG Minutes Apr 2026](https://datatracker.ietf.org/doc/minutes-interim-2026-ntp-02-202604281430/); [Roughenough on crates.io](https://crates.io/crates/roughenough-common)). Unlike plain NTP (`RFC 5905`) or Network Time Security (`RFC 8915`), Roughtime solves two foundational distributed-systems problems simultaneously:

1. **Clock-less cryptographic bootstrapping**: Clients hold a static list of long-term server public keys (which can remain stable for 9–10+ years, as on `roughtime.int08h.com`) and can acquire authenticated rough time even after prolonged power-off when X.509 certificate validation would otherwise fail ([draft-ietf-ntp-roughtime-17](https://www.ietf.org/archive/id/draft-ietf-ntp-roughtime-17.html); [int08h Dec 2026](https://int08h.com/post/p384-roughtime/)).
2. **Third-party-verifiable proofs of malfeasance**: By chaining nonces across multiple independent Roughtime servers, a client produces cryptographic evidence that two trusted servers reported incompatible times — something neither NTS (`RFC 8915`) nor Khronos (`RFC 9523`) provides ([draft-ietf-ntp-roughtime-17](https://www.ietf.org/archive/id/draft-ietf-ntp-roughtime-17.html)).
3. **Production Rust implementation & Dec 2026 crypto stress test**: **`roughenough v2.2.0`** (Oct 11, 2026, MIT/Apache-2.0, Rust 2024 edition, MSRV `1.88`) delivers a full `RFC 10049` client/server workspace with `aws-lc-rs`, Linux Kernel Keyring, PKCS#11, SSH agent, and AWS/GCP KMS backends ([crates.io `roughenough-common`](https://crates.io/crates/roughenough-common)). In December 2026, its author also highlighted a stark post-quantum protocol constraint: **the smallest ML-DSA signature is more than twice the maximum Roughtime UDP response size on its own**, prompting an experimental **ECDSA P-384** variant rather than Ed448 or ML-DSA ([int08h: Roughtime on ECDSA P-384](https://int08h.com/post/p384-roughtime/)).

For **`id`** and **`fleet`**, Roughtime (`RFC 10049`) is an ideal lightweight complement to NTS and transparency logs: use **NTS** for millisecond-grade host clock discipline once booted, **Roughtime** to bootstrap clock-less embedded/homelab nodes and attach multi-server verifiable time proofs to offline receipts, and track the P-384 / post-quantum response-size evolution before baking long-lived Ed25519 pins into 10-year firmware.

## 2. Protocol Architecture & `RFC 10049` Mechanics

### 2.1 Merkle-Batched UDP Responses & Chained Nonces

- **Long-term root keys + delegated online keys**: Servers keep a long-term identity key (protected in HSM/KMS) and sign short-lived delegated online keys, while batching concurrent UDP client nonces into a **Merkle tree** (32-byte hashes) signed once with **Ed25519** per batch ([Netnod 2025](https://www.netnod.se/sites/default/files/2025-04/13.%20Dansarie%20-%20Roughtime%20Netnod%20Meeting%202025.pdf); [int08h Dec 2026](https://int08h.com/post/p384-roughtime/)).
- **Malfeasance chaining**: A client queries server A with a fresh nonce, then derives server B's request nonce by hashing server A's signed response together with a blind. If server B's signed timestamp contradicts server A's interval beyond their declared radii, the paired signed responses constitute a self-contained, externally verifiable **proof of malfeasance** that can trigger revocation of the misbehaving key ([draft-ietf-ntp-roughtime-17](https://www.ietf.org/archive/id/draft-ietf-ntp-roughtime-17.html)).
- **Explicit ecosystem boundary**: `RFC 10049` standardizes the on-wire protocol, server-list format, and malfeasance-report format, but deliberately leaves **server-list governance, distribution, and malfeasance processing** out of scope ([draft-ietf-ntp-roughtime-17](https://www.ietf.org/archive/id/draft-ietf-ntp-roughtime-17.html)).

### 2.2 Authenticated Time Protocol Comparison (2026)

| Protocol / Standard         | Primary Purpose                                                     | Clock-less Bootstrap?                                | Third-Party Malfeasance Proof?                                            | Crypto & Wire Constraints                                                                                                                                                                                                          |
| :-------------------------- | :------------------------------------------------------------------ | :--------------------------------------------------- | :------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Roughtime (`RFC 10049`)** | Coarse authenticated time & auditable server accountability         | **Yes** (static pinned long-term keys)               | **Yes** (chained multi-server responses)                                  | UDP + Ed25519 + 32-byte Merkle tree; ML-DSA exceeds 2x max response size ([draft-17](https://www.ietf.org/archive/id/draft-ietf-ntp-roughtime-17.html); [int08h](https://int08h.com/post/p384-roughtime/))                         |
| **NTS (`RFC 8915`)**        | High-precision authenticated NTP (and upcoming NTS for PTP / pools) | **No** (NTS-KE relies on TLS / X.509 clock validity) | **No** (authenticates server identity/integrity only)                     | TLS 1.3 NTS-KE + AEAD-authenticated NTP packets ([draft-17](https://www.ietf.org/archive/id/draft-ietf-ntp-roughtime-17.html); [IETF NTP WG Apr 2026](https://datatracker.ietf.org/doc/minutes-interim-2026-ntp-02-202604281430/)) |
| **Khronos (`RFC 9523`)**    | Attack-resilient NTP pool sampling                                  | Limited (NTP extension)                              | **No** (no external cryptographic evidence)                               | Extends NTP client sampling across pools ([draft-17](https://www.ietf.org/archive/id/draft-ietf-ntp-roughtime-17.html))                                                                                                            |
| **RFC 3161 TSA**            | Signed timestamp tokens binding an artifact digest to time          | **No** (relies on X.509 PKI & CA chains)             | **No** (single trusted authority unless combined with a transparency log) | CMS/ASN.1 over HTTP; used by Sigstore Rekor v2 for artifact signing time                                                                                                                                                           |

## 3. Rust Implementation: `roughenough v2.2.0` (Oct 2026)

`int08h/roughenough` (`v2.2.0`, published October 11, 2026; MIT / Apache-2.0) is the reference Rust `RFC 10049` implementation ([crates.io `roughenough-common`](https://crates.io/crates/roughenough-common); [GitHub Releases](https://github.com/int08h/roughenough/releases)):

- **Modular Cargo workspace**: `protocol` (wire format), `merkle` (Roughtime-tweaked Merkle tree), `server` (batching async UDP server), `client` (CLI + optional `--report` malfeasance reporting), `common`, `keys`, `reporting-server`, `integration`, and `fuzz` — targeting Rust 2024 edition with MSRV `1.88` and `aws-lc-rs` ([crates.io](https://crates.io/crates/roughenough-common)).
- **Version negotiation**: Defaults to `RFC 10049` version `1`, while `-P both` offers version `1` plus legacy draft `0x8000000c` (`"RoughTime v1 ..."` context strings) for interoperability with un-upgraded servers ([crates.io](https://crates.io/crates/roughenough-common)).
- **Defense-in-depth key storage**: Separates **online runtime protection** (`online-linux-krs` Linux Kernel Keyring default, `online-ssh-agent`, `online-pkcs11` for YubiKeys/HSMs) from **long-term seed wrapping** (`aws-kms://`, `gcp-kms://`, AWS/GCP Secret Manager), enforcing regular non-symlink seed files with `0400`/`0600` permissions ([crates.io](https://crates.io/crates/roughenough-common)).

## 4. December 2026 Cryptographic Crossroads: ECDSA P-384 vs. Ed448 vs. ML-DSA

In December 2026, following heightened debate over 256-bit elliptic-curve security margins, `int08h` prototyped **ECDSA P-384** for Roughtime and documented the concrete engineering trade-offs ([int08h: Roughtime on ECDSA P-384](https://int08h.com/post/p384-roughtime/)):

- **Why P-384 beat Ed448**: Roughtime server keys are pinned for a decade (`roughtime.int08h.com` has used the same key for 9 years). P-384 restores ~128-bit margin aligned with Roughtime's 32-byte Merkle hashes, is FIPS-validated inside `roughenough`'s existing `aws-lc-rs` dependency, and works across YubiKeys/PKCS#11 and cloud HSMs — whereas `aws-lc-rs`, PKCS#11 tokens, HSMs, and `ssh-agent` lack Ed448 support ([int08h](https://int08h.com/post/p384-roughtime/)).
- **Why there is no post-quantum Roughtime yet**: **ML-DSA's smallest signature exceeds 2x the maximum Roughtime UDP response size by itself**, breaking Roughtime's UDP anti-amplification / single-packet design. Falcon was noted as a future candidate, but no standardized PQ Roughtime wire format exists yet ([int08h](https://int08h.com/post/p384-roughtime/)).
- **Verified vs. speculative distinction**: `RFC 10049` (Ed25519) and `roughenough v2.2.0` are production-verified; the Dec 2026 P-384 variant is an author experiment (not yet an IETF RFC), and 256-bit ECC margin degradation concerns were explicitly framed by the author as unproven at time of writing ([int08h](https://int08h.com/post/p384-roughtime/)).

## 5. Failure Modes & Cross-Platform / Wasm / Android Implications

- **UDP blocking & browser/Wasm gap**: Roughtime runs over UDP, which browser Wasm cannot open directly (requiring a Cloudflare Worker / HTTP or WebTransport proxy if used from `id` web) and which some corporate/mobile networks throttle.
- **Ecosystem server-list freshness**: Because `RFC 10049` omits server-list distribution, hardcoding only 1–2 operators creates silent single-operator trust; clients need a quorum of independent operators (e.g., Cloudflare, Google, int08h, Netnod) refreshed via TUF or signed config bundles.
- **Android / `id` mobile**: Native Rust (`roughenough-protocol` / `roughenough-merkle`) can verify Roughtime chains over UDP via Kotlin/UniFFI on Android (avoiding reliance on unauthenticated device clocks when verifying short-lived UCANs or offline certificates), while `aws-lc-rs` requires standard NDK/CMake cross-compilation hygiene.

## 6. Actionable Takeaways for `id`, `fleet`, & `launchpad`

1. **Use Roughtime (`RFC 10049`) + NTS (`RFC 8915`) as a two-stage clock pipeline on Talos / `fleet`**: Bootstrap cold bare-metal nodes (or RTC-less embedded boards) with a multi-server Roughtime quorum so TLS/SPIFFE/ACME certificate validation cannot be bricked by a reset hardware clock, then hand off to NTS for continuous sub-millisecond drift discipline.
2. **Adopt `roughenough-protocol` + `roughenough-merkle` for verifiable offline time witnesses in `id`**: Chaining a local artifact/log-head digest into a Roughtime nonce produces a compact, multi-operator timestamp proof without standing up an X.509 RFC 3161 TSA.
3. **Distribute Roughtime server lists via TUF rather than hardcoded binaries**: Keep the server list and key-type field agile so `id` and `fleet` can transition cleanly if `RFC 10049` gains an ECDSA P-384 or Falcon/PQ profile in 2027+.
4. **Reuse `roughenough-keys` patterns for `fleet` signing daemons**: Defaulting online seeds to the Linux Kernel Keyring (`online-linux-krs`) or PKCS#11 with `gcp-kms://` long-term wrapping and strict non-symlink `0400` file checks is a clean template for our own Rust services.

## 7. Related Catalog Entries

- [Trillian Tessera & C2SP `tlog-tiles`: Transparent Keyservers & Static Object Storage](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md) — Append-only Merkle logs that benefit from decoupled time proofs.
- [Sigsum v2, C2SP `tlog-witness` v1.1, ML-DSA-44 & `tlog-tiles`](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md) — Witness cosigning architecture contrasting with Roughtime's malfeasance proofs.
- [IETF Merkle Tree Certificates (`plants-09`), Cloudflare CA & Chrome](./ietf-merkle-tree-certificates-plants-09-cloudflare-ca-chrome-and-lets-encrypt-2026.md) — Short-lived PQ certificate issuance where accurate client clocks are load-bearing.
- [`rustls 0.23`–`0.24` & ECH (`RFC 9849`): PQ `X25519MLKEM768` & ML-DSA](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md) — TLS/PKI post-quantum transition context alongside Roughtime's UDP signature-size constraint.
- [Hickory DNS `0.26.0`–`0.26.4`: DoQ/DoH3, `RFC 9539` & DNSSEC Hardening](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md) — Parallel UDP/DNSSEC time-sensitive bootstrap dependency.
- [UCAN `1.0` Delegation & Invocation: DAG-CBOR & Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md) — Offline capability expiration verification where Roughtime anchors rough clock bounds.
