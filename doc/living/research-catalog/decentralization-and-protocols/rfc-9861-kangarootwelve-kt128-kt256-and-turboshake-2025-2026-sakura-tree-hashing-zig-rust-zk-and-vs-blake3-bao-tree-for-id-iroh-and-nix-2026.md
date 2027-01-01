# IRTF/CFRG RFC 9861: KangarooTwelve (`KT128` / `KT256`) and `TurboSHAKE` (Oct 2025–Dec 2026) — Sakura Tree Hashing, HPKE-PQ / COSE / Fiat-Shamir Adoption, Zig/Rust/JS/ZK Benchmarks, and Trade-Offs vs. BLAKE3 & Bao-Tree for `id`, `iroh`, and Nix

- **Catalog lane**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Status**: Living research note (producer-side static audit; `Refs #20785`)
- **Last verified**: 2026-12-30
- **Primary standards & sources**:
  - [RFC 9861: KangarooTwelve and TurboSHAKE](https://www.rfc-editor.org/info/rfc9861/) (IRTF/CFRG Informational, published October 12, 2025; authors B. Viguier, D. Wong, G. Van Assche, Q. Dang, J. Daemen; [IETF Datatracker History](https://datatracker.ietf.org/doc/rfc9861/history/), errata/keyword metadata updated May 20, 2026)
  - [David Wong / zkSecurity — Nine Years to Halve a Hash Function: RFC 9861 Is Out](https://blog.zksecurity.xyz/posts/kangaroo/) (July 21, 2026)
  - [Post-Quantum and Post-Quantum/Traditional Hybrid Algorithms for HPKE (`draft-ietf-hpke-pq`)](https://hpkewg.github.io/hpke-pq/draft-ietf-hpke-pq.html) (July 6, 2026 — Single-Stage KDFs using `TurboSHAKE128` / `TurboSHAKE256`)
  - [COSE Algorithms for KangarooTwelve, TurboSHAKE and KMAC (`draft-bormann-cose-turbo-kanga-kmac`)](https://datatracker.ietf.org/doc/draft-bormann-cose-turbo-kanga-kmac/) (July 6, 2026)
  - [IRTF CFRG Sigma Protocols — Fiat-Shamir Transformation (`draft-irtf-cfrg-fiat-shamir`)](https://mmaker.github.io/draft-irtf-cfrg-sigma-protocols/draft-irtf-cfrg-fiat-shamir.html) (November 2, 2026)
  - [`jedisct1/zig-kangarootwelve`](https://github.com/jedisct1/zig-kangarootwelve) (pure-Zig RFC 9861 `KT128`/`KT256` with Apple M3 & AMD Zen 4 benchmarks vs. `blake3` and `sha256`)
  - [`@noble/hashes`](https://classic.yarnpkg.com/en/package/@noble/hashes) (JS/TS `KT128` & `TurboSHAKE` alongside `BLAKE3`)
  - [`hsh-digest`](https://crates.io/crates/hsh-digest) (crates.io, November 26, 2026 — `k12` reserved) and [`tpt-solutions/tpt-crypto`](https://github.com/tpt-solutions/tpt-crypto) (pure-Rust `no_std` RFC 9861 KAT reference, unaudited pre-release `0.1.0`)

---

## Executive Summary

Published on **October 12, 2025** as an **IRTF/CFRG Informational RFC**, **[RFC 9861](https://www.rfc-editor.org/info/rfc9861/)** standardizes four Keccak-based eXtendable-Output Functions (XOFs) built on the **12-round** `Keccak-p[1600, 12]` permutation (halving NIST FIPS 202 SHA-3 / SHAKE's 24 rounds):

1. **`TurboSHAKE128`** and **`TurboSHAKE256`**: Drop-in halved-round sponge XOFs (~2x faster than `SHAKE128`/`SHAKE256`) with an optional domain-separation byte `D` in `[0x01..=0x7F]` (default `0x1F`).
2. **`KT128`** (original KangarooTwelve) and **`KT256`** (newly defined in RFC 9861): Sakura-compatible **tree-hashing** XOFs layered over `TurboSHAKE128`/`TurboSHAKE256` using **8 KiB (`8,192`-byte) chunks** and an optional variable-length customization string `C` (encoded with unambiguous `length_encode(|C|)`).

Across 2026, RFC 9861 gained rapid IETF/IRTF protocol traction — appearing in **`draft-ietf-hpke-pq`** (Single-Stage HPKE KDFs), **`draft-bormann-cose-turbo-kanga-kmac`** (COSE algorithm registrations), and **`draft-irtf-cfrg-fiat-shamir`** (Sigma-protocol transcripts) — while pure-Zig (`jedisct1/zig-kangarootwelve`) and Keccak-team benchmarks showed `KT128` outpacing `BLAKE3` on Apple M3 (`3,548` vs. `2,124 MiB/s` single-threaded; `13,619` vs. `10,538 MiB/s` parallel) and on parallel AMD Zen 4 (`27,498` vs. `15,664 MiB/s`).

**Bottom-line architectural decision for `developing-today/code` (`id`, `iroh`, `fleet`, Nix):**

- **Keep `BLAKE3` (`1.8.9`) + `Bao-Tree` as the sole canonical content-addressing and verified-streaming hash** in `id`, `iroh-blobs`, and Willow range reconciliation. `KT128`/`KT256` uses a flat 2-level Sakura fan-out tree (not a balanced binary Merkle tree) and has **no Bao-Tree equivalent** for logarithmic `O(log N)` byte-range streaming proofs, nor a mature audited Rust crate matching `blake3` 1.8.9.
- **Track `TurboSHAKE128`/`TurboSHAKE256` for protocol-level KDFs, PQ-hybrid HPKE (`draft-ietf-hpke-pq`), and ZK/Sigma transcripts** once audited RustCrypto / `hpke` crate support lands.
- **Do not use RFC 9861 where NIST FIPS 140-3 / FIPS 202 compliance is required**: RFC 9861 is an IRTF Informational RFC, not a NIST FIPS standard; FIPS-mandated boundaries must remain on 24-round SHA-3/SHAKE or SHA-2.

---

## 1. Specification & Construction (RFC 9861)

RFC 9861 builds directly on NIST FIPS 202's `Keccak-p[1600, n_r]` permutation and sponge construction, reducing the round count from `24` to `12` (`Keccak-p[1600, 12]`) based on over a decade of cryptanalysis leaving a wide security margin.

| Function                     | Underlying Permutation              | Sponge Rate / Capacity             | Security Target | Domain Separation                                 | Tree Mode                                     |
| :--------------------------- | :---------------------------------- | :--------------------------------- | :-------------- | :------------------------------------------------ | :-------------------------------------------- |
| **`TurboSHAKE128(M, D, L)`** | `Keccak-p[1600, 12]`                | 168 bytes / 32 bytes (256-bit cap) | 128-bit         | Optional byte `D in [0x01..0x7F]`, default `0x1F` | Sequential sponge (no tree)                   |
| **`TurboSHAKE256(M, D, L)`** | `Keccak-p[1600, 12]`                | 136 bytes / 64 bytes (512-bit cap) | 256-bit         | Optional byte `D in [0x01..0x7F]`, default `0x1F` | Sequential sponge (no tree)                   |
| **`KT128(M, C, L)`**         | `TurboSHAKE128` leaves + final node | 8 KiB (`8,192` B) chunks           | 128-bit         | Optional byte string `C` + `length_encode(\|C\|)` | 2-level Sakura fan-out (if `\|S\| > 8,192` B) |
| **`KT256(M, C, L)`**         | `TurboSHAKE256` leaves + final node | 8 KiB (`8,192` B) chunks           | 256-bit         | Optional byte string `C` + `length_encode(\|C\|)` | 2-level Sakura fan-out (if `\|S\| > 8,192` B) |

### Key Structural Properties

1. **Unambiguous Customization & Length Encoding**:
   - KangarooTwelve forms `S = M || C || length_encode(|C|)` where `length_encode(x)` encodes `x` in big-endian base-256 bytes followed by its 1-byte length (e.g., `0 -> 0x00`, `12 -> 0x0C 0x01`, `65538 -> 0x01 0x00 0x02 0x03`).
   - Because `C` is unambiguous and built into the primitive, `KT128`/`KT256` natively supports domain-separated KDFs, transcript hashing, and keyed MACs without HMAC's two-pass wrapper — e.g., **`HopMAC128(Key, M, C, L) = KT128(Key, KT128(M, C, 32), L)`** (highlighted in [zkSecurity's RFC 9861 write-up](https://blog.zksecurity.xyz/posts/kangaroo/)).
2. **Flat 2-Level Sakura Tree vs. BLAKE3 Binary Merkle Tree**:
   - For inputs `<= 8,192` bytes, `KT128`/`KT256` runs a single `TurboSHAKE` call with domain byte `0x07` — zero tree overhead on small messages (ideal for short protocol transcripts, keys, and headers).
   - For inputs `> 8,192` bytes, `S` is split into an initial 8 KiB chunk `S_0` and `n` subsequent 8 KiB chaining chunks `S_1 .. S_n`. Each `S_i (i >= 1)` is hashed independently in parallel via `TurboSHAKE` (producing a 32-byte chaining value for `KT128` or 64-byte for `KT256`), and the final node absorbs `S_0 || 0x03 0x00^7 || CV_1 || ... || CV_n || length_encode(n) || 0xFF 0xFF`.
   - **Critical consequence for verified streaming**: Because all `n` chaining values `CV_1 .. CV_n` are concatenated flatly into the root node rather than reduced through a balanced binary Merkle tree, `KT128`/`KT256` **cannot produce `O(log N)` inclusion proofs for arbitrary byte ranges**. Verifying a single 8 KiB slice of a 1 GiB blob requires `O(N / 8 KiB)` chaining values (~4 MiB of sibling hashes for a 1 GiB file at 32 B/chunk), whereas BLAKE3 + Bao-Tree requires `O(log N)` (~600 bytes) per range proof.
3. **Incremental Squeezing (XOF Prefix Consistency)**:
   - Both `TurboSHAKE` and `KT` guarantee prefix consistency: requesting `L1 < L2` bytes yields the exact first `L1` bytes of an `L2`-byte output, enabling single-primitive stream ciphers, deterministic key derivation, and Fiat-Shamir challenge sampling.

---

## 2. 2025–2026 Performance & ZK Circuit Benchmarks

### CPU Throughput: `KT128` vs. `BLAKE3` vs. `SHA-256`

From [`jedisct1/zig-kangarootwelve`](https://github.com/jedisct1/zig-kangarootwelve) (pure-Zig RFC 9861 implementation using single-pass `<= 8 KB`, SIMD chunked `8 KB–~10 MB`, and parallel threads `> 3–10 MB`):

| Platform      |      `sha256` |     `blake3` (1T) |      `kt128` (1T) | `blake3-parallel` |   `kt128-parallel` |
| :------------ | ------------: | ----------------: | ----------------: | ----------------: | -----------------: |
| **Apple M3**  | `3,209 MiB/s` |     `2,124 MiB/s` | **`3,548 MiB/s`** |    `10,538 MiB/s` | **`13,619 MiB/s`** |
| **AMD Zen 4** | `1,547 MiB/s` | **`5,013 MiB/s`** |     `4,452 MiB/s` |    `15,664 MiB/s` | **`27,498 MiB/s`** |

Additional hardware figures reported by the Keccak team / [zkSecurity (July 2026)](https://blog.zksecurity.xyz/posts/kangaroo/):

- **Intel SkylakeX (AVX-512)**: `KT128` reaches **`6.29 GB/s`** vs. `SHA-256` at `0.51 GB/s`.
- **Apple M1**: `KT128` reaches **`4.25 GB/s`** vs. hardware-accelerated `SHA-256` at `2.43 GB/s`.
- **ARM Cortex-A72 (constrained / non-wide-SIMD)**: `KT128` (`0.367 GB/s`) slightly trails sequential `TurboSHAKE128` (`0.373 GB/s`) because 8 KiB chunk tree overhead isn't amortized without wide SIMD lanes.

### Zero-Knowledge (R1CS / Binary-Field) Circuit Cost

Per [zkSecurity's July 2026 analysis](https://blog.zksecurity.xyz/posts/kangaroo/):

- Standard 24-round prime-field `Keccak-f[1600]` in Circom: **`307,200` constraints** (heavily optimized leaderboard: `184,224`).
- 12-round `Keccak-p[1600, 12]` over **`GF(2)` (binary field)**: **`38,400` constraints** — an **`8x` reduction** (`2x` from halving rounds x `4x` from native XOR/AND in binary fields).
- Smaller-state 12-round `Keccak-p[800, 12]` over `GF(2)`: **`19,200` constraints**.

This makes `TurboSHAKE` / `KT128` an attractive conservative, non-algebraic alternative to Poseidon/Poseidon2 inside binary-field SNARKs (e.g., Binius-family provers) where algebraic hash cryptanalysis risk is unacceptable.

---

## 3. 2026 IETF / IRTF & Multi-Language Ecosystem Status

### Active 2026 Standards Referencing RFC 9861

1. **HPKE Post-Quantum / Hybrid KDFs ([`draft-ietf-hpke-pq`](https://hpkewg.github.io/hpke-pq/draft-ietf-hpke-pq.html), July 6, 2026)**:
   - Defines Single-Stage HPKE KDFs directly over `SHAKE128`/`SHAKE256` (FIPS 202) and **`TurboSHAKE128`/`TurboSHAKE256` (RFC 9861)**, avoiding HKDF's two-stage Extract/Expand overhead for PQ-hybrid KEMs like X-Wing (`ML-KEM-768 + X25519`).
2. **COSE Algorithm Registrations ([`draft-bormann-cose-turbo-kanga-kmac`](https://datatracker.ietf.org/doc/draft-bormann-cose-turbo-kanga-kmac/), July 6, 2026)**:
   - Proposes COSE identifiers for KangarooTwelve, TurboSHAKE, and KMAC for CBOR/COSE-signed artifacts and constrained IoT/edge envelopes.
3. **Sigma Protocols / Fiat-Shamir ([`draft-irtf-cfrg-fiat-shamir`](https://mmaker.github.io/draft-irtf-cfrg-sigma-protocols/draft-irtf-cfrg-fiat-shamir.html), November 2, 2026)**:
   - References RFC 9861 as a domain-separated sponge/XOF transcript option for non-interactive zero-knowledge proofs.

### Implementation Maturity by Language (Late 2026)

| Ecosystem                  | Notable Implementations                                                                                                                                                                                                                                                         | Production Readiness (Dec 2026)                                                                                                            |
| :------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------- |
| **Zig**                    | [`jedisct1/zig-kangarootwelve`](https://github.com/jedisct1/zig-kangarootwelve)                                                                                                                                                                                                 | High — pure Zig, RFC 9861 `KT128`/`KT256`, AVX-512 / NEON / parallel chunking, benchmarked against `blake3`.                               |
| **JS / TypeScript / Wasm** | [`@noble/hashes`](https://classic.yarnpkg.com/en/package/@noble/hashes)                                                                                                                                                                                                         | High — audited pure-JS library shipping `KT128` and `TurboSHAKE` alongside `BLAKE3` and `SHA-3`.                                           |
| **Rust**                   | [`hsh-digest`](https://crates.io/crates/hsh-digest) (`k12` feature still `reserved` as of Nov 26, 2026); [`tpt-solutions/tpt-crypto`](https://github.com/tpt-solutions/tpt-crypto) (pure-Rust `no_std` RFC 9861 KAT reference, explicitly marked unaudited pre-release `0.1.0`) | **Gap / Not Yet Production-Gate Ready** — lacks a widely audited, SIMD-accelerated RustCrypto `digest` crate on par with `blake3` `1.8.9`. |
| **C / Reference**          | Keccak team `XKCP` (eXtended Keccak Code Package)                                                                                                                                                                                                                               | High — reference SIMD backends (AVX2, AVX-512, NEON), though C FFI complicates pure-Rust `no_std`/Wasm builds.                             |

---

## 4. Architectural Comparison: RFC 9861 (`KT128`/`TurboSHAKE`) vs. `BLAKE3` + `Bao-Tree`

| Dimension                                        | `BLAKE3` (`1.8.9`) + `Bao-Tree`                                      | `KT128` / `KT256` (RFC 9861)                                    | `TurboSHAKE128` / `256` (RFC 9861)                              |
| :----------------------------------------------- | :------------------------------------------------------------------- | :-------------------------------------------------------------- | :-------------------------------------------------------------- |
| **Standardization**                              | Independent spec (not IETF/NIST)                                     | **IRTF/CFRG RFC 9861** (Informational, Oct 2025; not NIST FIPS) | **IRTF/CFRG RFC 9861** (Informational, Oct 2025; not NIST FIPS) |
| **Tree Structure**                               | Balanced binary Merkle tree (1 KiB chunks; 16 KiB `bao-tree` groups) | Flat 2-level Sakura fan-out (8 KiB chunks)                      | None (sequential sponge)                                        |
| **Verified Streaming (`O(log N)` range proofs)** | **Yes** (`bao-tree` outboards, `iroh-blobs`, Willow)                 | **No** (flat chaining values -> `O(N)` proof size)              | **No**                                                          |
| **Native XOF + Domain Separation**               | Yes (XOF + `derive_key` / `keyed_hash`)                              | Yes (XOF + arbitrary `C` via `length_encode`)                   | Yes (XOF + 1-byte `D in [0x01..0x7F]`)                          |
| **Peak CPU Throughput (Large Blobs)**            | `10.5–15.7 GiB/s` parallel (M3 / Zen 4)                              | **`13.6–27.5 GiB/s` parallel** (M3 / Zen 4, Zig)                | ~2x `SHAKE128`/`256` (1T only)                                  |
| **Rust Crate Maturity (`id` / `iroh`)**          | **Production-grade** (`blake3` 1.8.9 + `bao-tree`)                   | **Early / unaudited** in pure Rust                              | **Early / unaudited** in pure Rust                              |
| **Binary-Field ZK Cost**                         | Moderate (32-bit ARX additions)                                      | Low (`38,400` `GF(2)` constraints/perm)                         | Low (`38,400` `GF(2)` constraints/perm)                         |

---

## 5. Concrete Recommendations for `developing-today/code`

1. **Content Addressing & P2P Blobs (`id`, `iroh-blobs`, Willow, Nix Store)**:
   - **Do not migrate off `BLAKE3` (`1.8.9`) + `Bao-Tree`**. `KT128`'s flat 2-level Sakura tree cannot replace `Bao-Tree`'s `O(log N)` verified range streaming or 16 KiB outboard bitfields used in `iroh-blobs` and Willow reconciliation. Even where `KT128` wins raw parallel bulk hashing throughput on Apple Silicon / Zen 4, the lack of logarithmic partial verification and audited Rust crates is a hard blocker for P2P blob sync.
2. **Post-Quantum HPKE & Protocol Transcripts (`id` / `fleet` / `age`)**:
   - **Monitor `draft-ietf-hpke-pq`'s `TurboSHAKE128`/`TurboSHAKE256` Single-Stage KDF adoption** in the Rust `hpke` crate ecosystem. When `hpke` + `rustls` / `age` adopt standardized PQ-hybrid KDFs, `TurboSHAKE` removes HKDF's two-pass Extract/Expand structure cleanly on top of the same `Keccak-p[1600]` family already present for `ML-KEM` (`SHAKE128`/`SHAKE256`).
3. **Zig Tooling & Native Utilities**:
   - For Zig-based tooling or local non-streaming checksum utilities (where `Bao-Tree` proofs are unnecessary and Apple Silicon / Zen 4 bulk throughput matters), [`jedisct1/zig-kangarootwelve`](https://github.com/jedisct1/zig-kangarootwelve) is a viable, pure-Zig option with RFC 9861 test vectors.
4. **FIPS Compliance Boundary**:
   - Document explicitly in any compliance-sensitive `fleet` or Nix boundary that RFC 9861 is **IRTF Informational, not NIST FIPS 202**; retain 24-round `SHA3-256`/`SHAKE256` or `SHA-256` wherever FIPS validation is required.

---

## Related Research Catalog Entries

- [BLAKE3 1.8.0–1.8.9 & Bao-Tree (2025–2026): Hazmat API, Wasm SIMD, Supply Chain, and AVX-512 Hardening](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- [BAB & William3 vs. BLAKE3 / Bao-Tree Verified Streaming](./bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md)
- [Bao-Tree 16 KiB Outboard Bitfields & Willow25 Range Reconciliation](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
- [Iroh Modular Stack (`gossip` 0.103, `blobs` 0.105 vs 0.35, `docs` redb) & BLAKE3 1.8.9 Production Gate](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md)
- [Verkle Trees (EIP-6800) vs. Partitioned Binary Trees (EIP-8297 / EIP-8347) & BLAKE3 Post-Quantum Stateless Proofs](./verkle-trees-eip-6800-vs-partitioned-binary-trees-eip-8297-eip-8347-dec-2026-blake3-post-quantum-stateless-proofs-and-live-state-migration-for-id-and-fleet-2026.md)
- [IETF X-Wing Draft-11 & HPKE RFC 9180 (`ML-KEM-768 + X25519` Hybrid KEM)](./ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md)
- [`age` v1.3–v1.4.0 & `rage` (2025–2026): Post-Quantum Default `ML-KEM-768 + X25519`, HPKE `tagv2`, and Detached Headers](./age-v13-to-v140-and-rage-2025-2026-post-quantum-default-mlkem768x25519-hpke-tagv2-detached-headers-decryptreaderat-and-plugin-cves-for-id-fleet-and-nix-2026.md)
