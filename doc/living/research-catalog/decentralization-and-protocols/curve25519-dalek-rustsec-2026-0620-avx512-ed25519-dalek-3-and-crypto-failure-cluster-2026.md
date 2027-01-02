# `curve25519-dalek` `RUSTSEC-2026-0620` (AVX-512), `ed25519-dalek` 3.0.0, and Late-2026 RustSec `crypto-failure` Cluster

- **Series:** `research-library-lane2-b238-v1` (Lane 2 — Decentralization & Protocols)
- **Tracking:** `Refs #20785`
- **Date:** 2027-01-01
- **Scope:** `curve25519-dalek` (`RUSTSEC-2026-0620`), `ed25519-dalek` `3.0.0` / `curve25519-dalek` `5.1.0` migration, late-2026 RustSec `crypto-failure` cluster (`RUSTSEC-2026-0625`, `RUSTSEC-2026-0602`), and implications for `id`, `iroh`, `p2panda`, and `fleet`.

## Executive Summary

On November 29, 2026, RustSec issued [`RUSTSEC-2026-0620`](https://rustsec.org/advisories/RUSTSEC-2026-0620.html) against `curve25519-dalek` (`1.1.0–5.0.0` inclusive, upstream [issue #934](https://github.com/dalek-cryptography/curve25519-dalek/issues/934)) for a scalar multiplication arithmetic bug in the **AVX-512 backend** affecting Edwards and Ristretto scalar multiplication on attacker-chosen points. The fix landed in **`curve25519-dalek >= 5.1.0`** (published November 29, 2026).

In the same late-November / early-December 2026 window, RustSec's [`crypto-failure` category](https://rustsec.org/categories/crypto-failure.html) logged two additional advisories relevant to decentralized identity and signing stacks:

- **`RUSTSEC-2026-0625`** (issued 2026-12-01, High): `libcrux-ecdsa` timing side channel in P-256 scalar validation leaking leading zero bytes of nonces or signing keys.
- **`RUSTSEC-2026-0602`** (issued 2026-11-27): `dryoc` accepts Ed25519 signing key pairs with an inconsistent embedded public key.

For `id`, `iroh`, `p2panda`, and `fleet`, the practical risk from `RUSTSEC-2026-0620` depends strictly on whether AVX-512 is enabled at compile time and runtime. The `serial`, `fiat`, and `simd` (AVX2) backends are unaffected, `x25519-dalek` x-only multiplication is unaffected, and the worst case for `ed25519-dalek` verification is a **false reject** (a valid signature under an attacker-chosen key rejecting as invalid), not signature forgery.

## `RUSTSEC-2026-0620` Technical Breakdown

- **Advisory:** [`RUSTSEC-2026-0620`](https://rustsec.org/advisories/RUSTSEC-2026-0620.html) (issued `2026-11-29`)
- **Upstream Issue:** [`dalek-cryptography/curve25519-dalek#934`](https://github.com/dalek-cryptography/curve25519-dalek/issues/934)
- **Affected Versions:** `curve25519-dalek` `1.1.0` through `5.0.0` inclusive
- **Patched Version:** `curve25519-dalek >= 5.1.0` (published `2026-11-29`)
- **Unaffected Backends / Paths:**
  - `serial` backend
  - `fiat` backend
  - `simd` (AVX2) backend
  - `x25519-dalek` x-only Diffie-Hellman multiplication
- **Signature Verification Impact:** Worst case for `ed25519-dalek` is rejecting a valid signature produced under an attacker-chosen public key (availability / liveness / consensus divergence risk rather than forgery).

### AVX-512 Enablement Matrix

| `curve25519-dalek` range | AVX-512 trigger conditions                                                                                                                                                                           |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `5.0.0`                  | `--cfg curve25519_dalek_backend="avx512"`, or `target_feature=+avx512ifma,+avx512vl` / `-C target-cpu=native` on an AVX-512 target with `rustc >= 1.89` (or nightly + runtime CPU feature detection) |
| `4.2.0–5.0.0-rc.1`       | `unstable_avx512` feature enabled on nightly                                                                                                                                                         |
| `4.0.0–4.1.3`            | Nightly compiler with CPU `avx512ifma` / `avx512vl`                                                                                                                                                  |
| `1.1.0–3.2.1`            | Nightly `simd_backend` feature with `+avx512ifma`                                                                                                                                                    |

## Late-2026 RustSec `crypto-failure` Cluster

| Advisory                                                                     | Date       | Crate                              | Summary                                                                                                         |
| ---------------------------------------------------------------------------- | ---------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| [`RUSTSEC-2026-0620`](https://rustsec.org/advisories/RUSTSEC-2026-0620.html) | 2026-11-29 | `curve25519-dalek` (`1.1.0–5.0.0`) | AVX-512 Edwards/Ristretto scalar multiplication arithmetic bug on attacker-chosen points; fixed in `>= 5.1.0`.  |
| [`RUSTSEC-2026-0625`](https://rustsec.org/categories/crypto-failure.html)    | 2026-12-01 | `libcrux-ecdsa`                    | High-severity timing side channel in P-256 scalar validation leaking leading zero bytes of nonces/signing keys. |
| [`RUSTSEC-2026-0602`](https://rustsec.org/categories/crypto-failure.html)    | 2026-11-27 | `dryoc`                            | Accepts Ed25519 signing key pairs whose embedded public key does not match the secret scalar.                   |

## `ed25519-dalek 3.0.0` and Ecosystem Migration Notes

- **`ed25519-dalek 3.0.0`** ([xerj.org summary](https://xerj.org/rust/ed25519-dalek-rust-signatures)): published `2026-07-06`, BSD-3-Clause, MSRV Rust `1.85` (`342,186,438` crates.io downloads reported).
- **`near/nearcore#16985`** ([issue](https://github.com/near/nearcore/issues/16985)): reference production migration upgrading `curve25519-dalek` `4.1.3 -> 5.1.0` and `ed25519-dalek` `2.2.0 -> 3.0.0`, requiring RNG call-site updates for `rand_core 0.10`.
- **`artifact-keeper#6583`** ([issue](https://github.com/artifact-keeper/artifact-keeper/issues/6583)): interim mitigation pattern using a time-bounded `cargo-audit` ignore on stable `rustc 1.98.0` where AVX-512 is unreachable, pending upstream `ed25519-dalek >= 5.1` dependency resolution.

## Impact & Guidance for `id`, `iroh`, `p2panda`, and `fleet`

1. **Audit transitive `curve25519-dalek` backends and build flags.** Inspect Cargo workspaces and Nix derivations for `-C target-cpu=native`, explicit `curve25519_dalek_backend="avx512"`, or nightly `unstable_avx512` / `simd_backend` flags on AVX-512 build hosts (such as modern x86_64 Zen 4/5 or Xeon runners).
2. **Distinguish verification liveness from confidentiality.** Because `ed25519-dalek` verification under `RUSTSEC-2026-0620` fails closed (false reject rather than forgery), heterogeneous node fleets mixing AVX-512 and non-AVX-512 nodes can experience **state/consensus split or peer rejection** on valid attacker-crafted keys before upgrading.
3. **Plan coordinated `curve25519-dalek 5.1.0` + `ed25519-dalek 3.0.0` bumps.** Expect `rand_core 0.10` churn when crossing `ed25519-dalek 2.x -> 3.0.0` (matching the pattern documented in `near/nearcore#16985`).
4. **Screen for `libcrux-ecdsa` and `dryoc`.** Confirm neither crate enters `id`/`iroh`/`fleet` dependency graphs transitively via PQ/TLS or key-import helpers.

## Related Research Notes

- [rustls 0.23 to 0.24, ECH (RFC 9849), PQ X25519MLKEM768, and CRL CVEs for iroh, id, and fleet](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)
- [Starter: p2panda 0.8 encryption and modular sync vs iroh/Willow for id](./starter-p2panda-08-encryption-and-modular-sync-vs-iroh-willow-for-id-2026.md)
- [rust-libp2p 0.57 vs iroh 1.0 transport decision for id and fleet](./rust-libp2p-057-vs-iroh-10-transport-decision-for-id-and-fleet.md)
- [Subduction, Sedimentree, and subduction-iroh encrypted P2P CRDT sync](./subduction-sedimentree-and-subduction-iroh-encrypted-p2p-crdt-sync-2026.md)
- [Xet CAS protocol (draft-denis-xet-06) vs iroh-blobs Bao tree](./xet-cas-protocol-draft-denis-xet-06-dec-2026-gearhash-cdc-keyed-blake3-xorbs-shards-and-vs-iroh-blobs-bao-tree-2026.md)

## Follow-Up Queue (Lane 2)

- **`draft-bruynooghe-n0-quic-nat-traversal-01`** (published `2026-12-22`, expires `2027-06-25`, F. Bruynooghe, n0 Inc., [`draft-bruynooghe-n0-quic-nat-traversal-01`](https://www.ietf.org/archive/id/draft-bruynooghe-n0-quic-nat-traversal-01.html)): `noq` NAT traversal for `iroh` based on `draft-seemann-quic-nat-traversal-04` (`2026-11-02`), codepoints `ADD_ADDRESS` (`0x3d7f90..0x3d7f91`), `REMOVE_ADDRESS` (`0x3d7f94`), `REACH_OUT` frames. Cross-check against [`iroh 1.7.0` + `noq 1.7.0`](https://www.iroh.computer/blog) (2026-12-03, post-quantum key exchange by default).
- **`loro` Dec 25, 2026 release** ([changelog](https://loro.dev/changelog), [releases](https://github.com/loro-dev/loro/releases)): spec-compliant JSONPath (`#848`), `loro-wasm-tools` sourcemaps (`#836`/`#844`), zero-override `esbuild`/`rsbuild` WASM loading, Bun runtime CI improvements, and `loro-crdt-map@1.21.0`.
