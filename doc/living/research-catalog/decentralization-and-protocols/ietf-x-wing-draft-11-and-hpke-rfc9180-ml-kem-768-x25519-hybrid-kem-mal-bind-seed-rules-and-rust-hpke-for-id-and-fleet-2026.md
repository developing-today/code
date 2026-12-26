# IETF X-Wing (`draft-connolly-cfrg-xwing-kem-11`, Sep 2026) & HPKE (`RFC 9180`): ML-KEM-768 + X25519 Hybrid KEM, `MAL-BIND` Seed Rules, and `rust-hpke` vs. TLS `X25519MLKEM768` for `id` and `fleet`

- **Catalog lane**: Research Library Lane 2 — Decentralization & Protocols
- **Captured**: 2026-12-26
- **Upstream specification**: [`draft-connolly-cfrg-xwing-kem-11`](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/) (published 2026-09-23, expires 2027-03-27; authors Deirdre Connolly, Peter Schwabe, Bas Westerbaan); referenced by [`RFC 10042`](https://www.rfc-editor.org/info/rfc10042/) (2026-08-31)
- **Key Rust implementations**: [`rozbb/rust-hpke`](https://github.com/rozbb/rust-hpke) (`MLKEM768-X25519` / `XWingRejectNonContrib`) and RustCrypto `x-wing`
- **Relevance to `developing-today/code`**: Canonical non-TLS hybrid post-quantum key encapsulation primitive for `id` (encrypted sync envelopes, store-and-forward key wrapping, offline invite blobs) and `fleet` (aligning with [NATS Server 2.15.4 X-Wing + ML-DSA-44](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md) and [Iroh 1.7 `X25519MLKEM768`](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md))

## Executive Summary

**X-Wing** (`draft-connolly-cfrg-xwing-kem-11`, September 23, 2026) is the converging general-purpose **post-quantum hybrid Key Encapsulation Mechanism (KEM)** combining **FIPS 203 ML-KEM-768** and **X25519 (`RFC 7748`)** via a single-block **SHA3-256** combiner and **SHAKE256** seed expansion (`FIPS 202`) ([IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-connolly-cfrg-xwing-kem)). Informally, X-Wing remains secure as long as SHA-3 holds and *either* X25519 *or* ML-KEM-768 remains unbroken—delivering immediate harvest-now-decrypt-later (HNDL) protection without betting solely on lattice assumptions.

By late 2026, X-Wing has crossed from academic proposal to cross-ecosystem default:
- **`rozbb/rust-hpke`** enables `MLKEM768-X25519` (X-Wing) in its default feature set (`x25519`, `mlkem`) alongside `XWingRejectNonContrib` ([rozbb/rust-hpke](https://github.com/rozbb/rust-hpke)).
- **libsodium / PHP 8.6** (released November 19, 2026) exposes X-Wing as `sodium_crypto_kem_*` and calls it libsodium's recommended KEM ([php[architect] Dec 2026](https://phparch.com/index.php/blog/post-quantum-cryptography-in-php-what-works-today-what-needs-php-86-and-what-to-check-this-week)).
- **NATS Server `2.15.4`** adopts X-Wing alongside ML-DSA-44 for post-quantum messaging ([NATS 2.15.4 catalog entry](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md)).

**Bottom-line guidance for `developing-today/code`**: Use **X-Wing + HPKE (`RFC 9180`)** via `rust-hpke` (or RustCrypto `x-wing`) for all *application-layer* asynchronous/store-and-forward encryption in `id` and `fleet` (such as encrypted CRDT/blob envelopes, offline device invites, and secret backup wrapping). Never reuse TLS's `X25519MLKEM768` simple-concatenation combiner outside TLS, and always store/transmit **32-byte X-Wing seeds** rather than expanded ML-KEM decapsulation keys to preserve `MAL-BIND-K-PK` and `MAL-BIND-K-CT` binding guarantees.

## Specification Architecture (`draft-11`)

| Property | X-Wing (`draft-connolly-cfrg-xwing-kem-11`) | Why It Matters |
| :--- | :--- | :--- |
| **Constituent KEMs** | Final FIPS 203 `ML-KEM-768` + `X25519` (`RFC 7748`) | Targets 128-bit security (NIST PQC Level 1) with ML-KEM-768 chosen over ML-KEM-512 as a cryptanalytic hedge ([draft-11 §1.2](https://datatracker.ietf.org/doc/html/draft-connolly-cfrg-xwing-kem)) |
| **Symmetric primitives** | `SHA3-256` combiner + `SHAKE256` seed expansion (`FIPS 202`) | No HMAC required; all inputs fit in a single SHA3-256 block (`draft-11` changelog, label moved to end) ([draft-11](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/)) |
| **Shared secret & key encoding** | Fixed 32-byte shared secret; fixed-length public key (`1,184` B ML-KEM-768 + `32` B X25519 = `1,216` B); 32-byte seed private key | Zero length-prefix parsing; HPKE `SerializePublicKey`, `SerializePrivateKey`, and `DeserializePrivateKey` are identity functions ([draft-11 §5.6](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/); [arXiv:2605.17061](https://arxiv.org/pdf/2605.17061)) |
| **Binding guarantees** | `MAL-BIND-K-PK` and `MAL-BIND-K-CT` (under QROM) | Prevents key-substitution and ciphertext-retargeting attacks **only** when using seed-based decapsulation keys ([draft-11 §5.5, §6.1](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/)) |
| **X.509 / PKCS#8 encoding** | OID `id-XWing`, `XWingPublicKey` with absent `parameters`; `OneAsymmetricKey` with absent `publicKey` | Clean PKI/envelope interoperability without ambiguous optional ASN.1 fields ([draft-11 §5.8](https://datatracker.ietf.org/doc/html/draft-connolly-cfrg-xwing-kem)) |
| **Derandomized keygen** | `GenerateKeyPairDerand(sk)` expands 32-byte seed `sk` deterministically | Simplifies deterministic KATs, key-backup derivation from root identity seeds, and reproducible Wasm tests ([draft-11 §5.2.1](https://datatracker.ietf.org/doc/html/draft-connolly-cfrg-xwing-kem)) |

## Design Trade-Offs & Critical Failure Modes

1. **Do NOT confuse X-Wing with TLS `X25519MLKEM768` (`RFC 10024`)**: TLS 1.3's `X25519MLKEM768` (and older `X25519Kyber768Draft00` in TLS) uses simple secret concatenation and explicitly relies on the TLS handshake transcript for non-malleability. As both `draft-11` (§1.5.1) and `cloudflare/circl` documentation warn, that TLS combiner **must not** be used outside TLS ([draft-11](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/); [arXiv:2605.17061](https://arxiv.org/pdf/2605.17061)). X-Wing hashes the shared secrets and flattens `DHKEM(X25519)` directly into SHA3-256 so it is safe standalone and inside HPKE (`RFC 9180`).
2. **Do NOT generalize the X-Wing combiner to other PQ KEMs**: X-Wing omits the ML-KEM-768 ciphertext from the SHA3-256 combiner for speed. `draft-11` (§6) explicitly cautions that this optimization relies on ML-KEM-768's specific Fujisaki-Okamoto transform and **cannot** be assumed secure if swapped with another PQ KEM ([draft-11 §6](https://datatracker.ietf.org/doc/html/draft-connolly-cfrg-xwing-kem)).
3. **Never serialize expanded ML-KEM decapsulation keys**: Transmitting or persisting a raw expanded ML-KEM-768 decapsulation key instead of the 32-byte X-Wing seed breaks X-Wing's `MAL-BIND-K-PK` and `MAL-BIND-K-CT` binding properties ([draft-11 §5.5](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/)). Keeping the expanded key in ephemeral process memory for decapsulation performance is fine; wire/storage formats must carry the seed.
4. **Contributory X25519 check (`XWingRejectNonContrib`)**: In `rozbb/rust-hpke`, consider `XWingRejectNonContrib` when protocol invariants require rejecting low-order/all-zero X25519 shared secrets ([rozbb/rust-hpke](https://github.com/rozbb/rust-hpke)). Also note `rust-hpke`'s migration from `generic-array` to `hybrid-array` and X25519 private-key clamping on serialization (pre-`0.15` keys re-serialize to an equivalent but distinct bytestring).
5. **CNSA 2.0 scope limit**: X-Wing (`ML-KEM-768` + `X25519`) targets commercial 128-bit security and does **not** satisfy US CNSA 2.0 (which requires ML-KEM-1024); for CNSA-regulated workloads, use `MLKEM1024-P384` ([Quantum Security Defence](https://quantumsecuritydefence.com/quantum-news/ml-kem-vs-x25519-comparative-performance-analysis/)).
6. **Internet-Draft status**: `draft-connolly-cfrg-xwing-kem-11` is an active CFRG Internet-Draft expiring March 27, 2027 (not yet a final RFC); version-tag all persisted envelopes so future RFC finalization changes can be migrated cleanly.

## Performance & Bandwidth Profile

- **CPU latency**: On modern AVX2 x86-64 CPUs, ML-KEM-768 is fast enough that CPU is rarely the bottleneck; a published benchmark of a full X25519 + ML-KEM-768 handshake (keygen + encapsulate + decapsulate) measured a median of **231 µs** (95% CI 218–250 µs, ~0.46–2.3% of a typical TLS 1.3 RTT) ([arXiv:2605.17061](https://arxiv.org/pdf/2605.17061)).
- **Bandwidth overhead**: Public keys grow from 32 bytes (X25519) to 1,216 bytes (X-Wing), and hybrid TLS handshakes add ~2.27 KB on the wire ([Quantum Security Defence](https://quantumsecuritydefence.com/quantum-news/ml-kem-vs-x25519-comparative-performance-analysis/)). For `id` store-and-forward messages or `iroh` blob manifests, wrap a symmetric data-encryption key (DEK) once per recipient via HPKE+X-Wing rather than encapsulating per chunk.

## Comparison: Post-Quantum Hybrid Key Exchange Across `id` & `fleet`

| Protocol / Primitive | Layer | Hybrid Construction | Safe Standalone Outside TLS? | Primary Role in `developing-today/code` |
| :--- | :--- | :--- | :--- | :--- |
| **X-Wing (`draft-11`) + HPKE (`RFC 9180`)** | Application / Envelope | `ML-KEM-768` + `X25519` + `SHA3-256` | **Yes** (fixed 32-byte SS, `MAL-BIND` with seeds) | `id` offline invites, E2EE blob/backup DEK wrapping, NATS `2.15.4` payloads |
| **TLS `X25519MLKEM768` (`RFC 10024`)** | Transport (TLS 1.3 / QUIC / DTLS 1.3) | `ML-KEM-768` + `X25519` (TLS transcript bound) | **No** (TLS transcript required) | [Iroh 1.7](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md), [Cloudflare `quiche`](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md), [`dimpl` DTLS 1.3](./dimpl-2026-pure-rust-sans-io-dtls-12-13-forbid-unsafe-x25519mlkem768-psk-and-dtls-srtp-for-str0m-id-and-roc-arcade-2026.md) |
| **[PQNoise (`IKhfs`)](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)** | P2P / Tunnel Handshake | Noise `hfs` + `ML-KEM-768` + `X25519` | Protocol-specific (Noise transcript) | Tailscale `v1.106.3+` / custom Noise P2P channels |
| **[MLS (`RFC 9420`) / OpenMLS PQ](./mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026.md)** | Group Messaging | TreeKEM with PQ/hybrid HPKE ciphersuites | Group-state managed | `id` multi-device / group rooms (`OpenMLS` / `Keyhive`) |

## Recommendations for `id` and `fleet`

1. **Standardize non-TLS PQ encryption in `id` on HPKE (`RFC 9180`) + X-Wing**: Use `rozbb/rust-hpke` (`MLKEM768-X25519` or `XWingRejectNonContrib`) with versioned envelope headers (`alg: "hpke-xwing-draft11"`) for offline key-wrapping, encrypted device-linking invites, and zero-knowledge backup envelopes.
2. **Persist 32-byte X-Wing seeds only**: Derive X-Wing keypairs via `GenerateKeyPairDerand(seed)` from hardware-backed or mnemonic root secrets, keeping expanded decapsulation keys strictly in memory to preserve `MAL-BIND-K-PK` / `MAL-BIND-K-CT`.
3. **Keep transport PQ and application PQ cleanly separated**: Let [Iroh 1.7](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md) and Cloudflare Edge handle `X25519MLKEM768` at TLS 1.3/QUIC, while using X-Wing + HPKE strictly for end-to-end encrypted payloads that traverse untrusted relays or object storage (R2/S3).

## Related Catalog Entries

- [NATS Server 2.15.4 Post-Quantum ML-DSA-44 & X-Wing](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md)
- [Iroh 1.5–1.7 Post-Quantum `X25519MLKEM768` & Relay v3](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [MLS (`RFC 9420`) Post-Quantum & MIMI Interoperable Messaging](./mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026.md)
- [OpenMLS 0.7–0.9 TreeKEM & libcrux PQ Interop](./openmls-07-to-09-and-rfc9420-2025-2026-treekem-libcrux-pq-interop-breaks-and-storage-migration-2026.md)
- [Noise Protocol (`snow`) & PQNoise ML-KEM](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)
- [Signal SPQR Triple Ratchet & ML-KEM Braid vs. Keyhive BeeKEM](./signal-spqr-triple-ratchet-ml-kem-braid-hax-fstar-ccs26-and-machine-code-verification-vs-keyhive-beekem-for-id-2026.md)
- [Evolu Local-First E2EE SQLite & Symmetric PQC Sync](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
- [Cloudflare `quiche` 0.26–0.30.2 (`boring5` PQ)](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
- [`dimpl` Pure-Rust Sans-IO DTLS 1.2/1.3 (`X25519MLKEM768`)](./dimpl-2026-pure-rust-sans-io-dtls-12-13-forbid-unsafe-x25519mlkem768-psk-and-dtls-srtp-for-str0m-id-and-roc-arcade-2026.md)

## References

- [IETF Datatracker: `draft-connolly-cfrg-xwing-kem-11` (Sep 23, 2026)](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/) — Full draft text, combiner rationale, HPKE/X.509 encoding, and `MAL-BIND` security properties
- [IETF HTML Draft: `draft-connolly-cfrg-xwing-kem`](https://datatracker.ietf.org/doc/html/draft-connolly-cfrg-xwing-kem) — Sections 1.2, 1.5, 5.1–5.8, and 6
- [IETF Draft History: `draft-connolly-cfrg-xwing-kem`](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/history/) — `-09` (Sep 2025), `-10` (Mar 2026), `-11` (Sep 2026) timeline
- [`RFC 10042` (Aug 31, 2026)](https://www.rfc-editor.org/info/rfc10042/) — Post-Quantum/Traditional Hybrid Key Exchange citing `[XWING-KEM]`
- [`rozbb/rust-hpke` on GitHub](https://github.com/rozbb/rust-hpke) — Default `MLKEM768-X25519` (X-Wing), `XWingRejectNonContrib`, `hybrid-array`, and X25519 key clamping
- [arXiv:2605.17061 (Sep 16, 2026)](https://arxiv.org/pdf/2605.17061) — 231 µs median X25519 + ML-KEM-768 handshake benchmark and combiner ecosystem audit
- [php[architect]: Post-Quantum Cryptography in PHP 8.6 (Dec 16, 2026)](https://phparch.com/index.php/blog/post-quantum-cryptography-in-php-what-works-today-what-needs-php-86-and-what-to-check-this-week) — libsodium X-Wing default (`sodium_crypto_kem_*`)
- [Quantum Security Defence: ML-KEM vs X25519 Analysis (Jun 28, 2026)](https://quantumsecuritydefence.com/quantum-news/ml-kem-vs-x25519-comparative-performance-analysis/) — ~2.27 KB TLS hybrid bandwidth overhead and CNSA 2.0 scope
