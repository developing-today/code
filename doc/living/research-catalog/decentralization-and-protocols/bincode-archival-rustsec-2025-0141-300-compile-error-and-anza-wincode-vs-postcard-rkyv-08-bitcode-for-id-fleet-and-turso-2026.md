# `bincode` Archival (`RUSTSEC-2025-0141`, `3.0.0` `compile_error!`) & Anza `wincode` vs. `postcard`, `rkyv 0.8`, and `bitcode` for Rust Wire Serialization in `id`, `fleet`, and `Turso`

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b203-v1`
- **Status**: `r2` deep-dive reference (verified against `RUSTSEC-2025-0141` / OSV, `tursodatabase/libsql#2207`, Chainstack Anza `wincode` documentation, and Rust serialization guides as of December 2026)
- **Scope**: **`bincode` permanent cessation (`RUSTSEC-2025-0141`, Dec 2025 – Jan 2026)**, the intentional non-compiling **`bincode 3.0.0`** crates.io release, **Anza `wincode`** (wire-compatible zero-copy replacement), and migration trade-offs against [rkyv `0.8`, FlatBuffers `26.12` & `postcard 1.2`](./rkyv-08-flatbuffers-2612-and-postcard-12-2025-2026-zero-copy-wire-serialization-rustsec-2026-0233-0235-0575-verifier-floors-and-vs-capnp-for-id-iroh-and-fleet-2026.md), [Cap'n Proto `1.4`](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md), and [UCAN `1.0` / DAG-CBOR](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md) for **`id`**, **`fleet`**, **`Turso`**, and **`Roc`**.

---

## 1. Executive Summary & Architectural Verdict

On **December 16, 2025** (advisory issued **January 7, 2026**), RustSec published **`RUSTSEC-2025-0141`** marking **`bincode`** permanently **unmaintained** after its maintainers ceased development following a doxxing and harassment incident ([RustSec `RUSTSEC-2025-0141`](https://rustsec.org/advisories/RUSTSEC-2025-0141.html); [OSV `RUSTSEC-2025-0141`](https://osv.dev/vulnerability/RUSTSEC-2025-0141)). Compounding the supply-chain shock, **`bincode 3.0.0`** was published to crates.io containing solely `compile_error!("https://xkcd.com/2347/")`, causing naive dependency upgrades to fail compilation while `1.3.3` and `2.0.1` trigger `cargo deny` / `cargo audit` failures ([`Synapse#84`, May 2026](https://github.com/ChrisRoyse/Synapse/issues/84); [`tursodatabase/libsql#2207`, Jan 2026](https://github.com/tursodatabase/libsql/issues/2207)).

Across the Rust ecosystem in 2026, two distinct migration paths crystallized:

1. **Drop-in `bincode` wire compatibility → Anza `wincode`**: Built by Anza for the Solana/Agave validator (gossip, shreds, snapshots) and evaluated by **Turso `libsql` (`#2207`)** specifically because switching `bincode` to `postcard` breaks byte-level compatibility with non-Rust clients like `go-libsql` ([Chainstack Docs, Dec 2026](https://docs.chainstack.com/docs/solana-serialization-borsh-bincode-wincode); [`libsql#2207`](https://github.com/tursodatabase/libsql/issues/2207)).
2. **Greenfield Rust-to-Rust wire protocols → `postcard` / `rkyv 0.8` / `bitcode`**, and **cross-language protocols → Cap'n Proto / DAG-CBOR**.

For **`developing-today/code`**, **`id`**, **`fleet`**, and **`Roc`**:

- **Ban `bincode` in `deny.toml` for all new crates** to prevent `RUSTSEC-2025-0141` CI failures and accidental `3.0.0` `compile_error!` resolution.
- **Use `postcard` (`1.1`–`1.2`, MIT/Apache-2.0)** with an explicit leading protocol-version byte for compact, `no_std` Rust-to-Rust frames; use **`wincode`** _only_ where legacy `bincode` wire compatibility must be preserved.
- **Use `rkyv 0.8` (at patched verifier floors)** for large zero-copy on-disk/IPC snapshots, and **DAG-CBOR / Cap'n Proto** whenever `Roc`, Go, or browser JS/Wasm peers must read the same schema.

---

## 2. Failure Modes & Migration Trap Analysis

- **The `bincode 3.0.0` Poison Pill**: Any tooling or developer running `cargo add bincode` without pinning `1.3.3` or `2.0.1` hits `compile_error!("https://xkcd.com/2347/")`; pinning `1.3.3`/`2.0.1` still fails `cargo deny check` unless `RUSTSEC-2025-0141` is explicitly ignored.
- **Silent Wire-Format Breakage (`bincode` → `postcard`)**: As Turso's `libsql#2207` documented, `postcard` uses varint framing and does **not** emit `bincode`-compatible bytes—blindly swapping crates breaks persisted snapshots and polyglot SDKs (`go-libsql`, Python, JS).
- **Non-Self-Describing Schema Fragility**: Neither `bincode`, `wincode`, `postcard`, nor `bitcode` encodes field names on the wire. Adding, removing, or reordering struct fields silently corrupts or fails decoding unless every frame carries an explicit version header ([MojoAuth Rust Binary Serialization Guide, Sep 2026](https://mojoauth.com/dev-guides/serialize-and-deserialize-binary-with-rust)).
- **Untrusted Input DoS**: Always bound allocation lengths and handle `Result` errors cleanly (e.g., `postcard::Error::DeserializeUnexpectedEnd`) rather than panicking or trusting attacker-supplied length prefixes.

---

## 3. Comparison Matrix: Post-`bincode` Rust Binary Wire Codecs (2026)

| Codec                                   | Maintenance & Status                                                | Wire Compatibility & Zero-Copy             | `no_std` / Compactness          | Cross-Language Support              | Fit for `id`, `fleet` & `Roc`                                                                                                                                                                                                                  |
| :-------------------------------------- | :------------------------------------------------------------------ | :----------------------------------------- | :------------------------------ | :---------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`bincode` (`1.3.3`/`2.0.1`/`3.0.0`)** | **Unmaintained** (`RUSTSEC-2025-0141`); `3.0.0` is `compile_error!` | Legacy Rust wire format                    | Compact (fixed/varint)          | Poor (Rust-centric)                 | **Banned** for new code; migrate off                                                                                                                                                                                                           |
| **Anza `wincode`**                      | **Active** (Agave/Solana production)                                | **`bincode`-compatible** + zero-copy reads | Fast, low-latency               | Mirrors `bincode` layouts           | **Use only** for legacy `bincode` wire preservation (e.g., `libsql` compat)                                                                                                                                                                    |
| **`postcard` (`1.1`–`1.2`)**            | **Active** (MIT/Apache-2.0)                                         | Serde varint; **not** `bincode`-compatible | **Best** `no_std` & tiny frames | Rust-centric (needs version byte)   | **Default** for Rust-to-Rust `id`/`fleet` control frames ([sibling](./rkyv-08-flatbuffers-2612-and-postcard-12-2025-2026-zero-copy-wire-serialization-rustsec-2026-0233-0235-0575-verifier-floors-and-vs-capnp-for-id-iroh-and-fleet-2026.md)) |
| **`rkyv` (`0.8.x`)**                    | **Active** (verify patched verifier floor)                          | **Zero-copy** archived reads               | High-speed large snapshots      | Rust-centric                        | Large local caches / IPC / snapshots                                                                                                                                                                                                           |
| **`bitcode`**                           | **Active** (MIT/Apache-2.0)                                         | Bit-packed compact encoding                | **Smallest** payload size       | Rust-centric                        | Bandwidth-starved compact keys/blobs                                                                                                                                                                                                           |
| **Cap'n Proto / DAG-CBOR**              | **Active** (standardized)                                           | Schema-evolving / self-describing          | Moderate                        | **First-class** (Rust, Go, JS, Roc) | **Default** for polyglot / capability protocols ([sibling](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md))                                                                    |

---

## 4. Sources & References

1. [RustSec — `RUSTSEC-2025-0141`: `bincode` Is Unmaintained (Dec 16, 2025 / Jan 7, 2026)](https://rustsec.org/advisories/RUSTSEC-2025-0141.html) — Verified permanent cessation of development and `1.3.3` final status.
2. [OSV — `RUSTSEC-2025-0141`](https://osv.dev/vulnerability/RUSTSEC-2025-0141) — Verified advisory metadata and modification timestamps.
3. [GitHub — `tursodatabase/libsql#2207`: Replace Unmaintained `bincode` with `wincode` (Jan 7, 2026)](https://github.com/tursodatabase/libsql/issues/2207) — Verified `bincode 3.0.0` issue, `postcard` wire-incompatibility with `go-libsql`, and `wincode` evaluation.
4. [GitHub — `ChrisRoyse/Synapse#84`: `bincode` Unmaintained Under `RUSTSEC-2025-0141` (May 22, 2026)](https://github.com/ChrisRoyse/Synapse/issues/84) — Verified `bincode 3.0.0` `compile_error!("https://xkcd.com/2347/")` behavior and `cargo deny check` failure mode.
5. [Chainstack Docs — Solana: Borsh, Bincode, and Wincode Serialization (Dec 2, 2026)](https://docs.chainstack.com/docs/solana-serialization-borsh-bincode-wincode) — Verified Anza `wincode` production adoption in Agave as a zero-copy `bincode`-compatible replacement.
6. [MojoAuth Dev Guides — Rust Binary Serialization with Serde (Sep 28, 2026)](https://mojoauth.com/dev-guides/serialize-and-deserialize-binary-with-rust) — Verified `postcard` `1.1` usage, non-self-describing versioning requirements, and untrusted-input `Result` handling.

### Related Sibling Catalog References

- [`rkyv 0.8`, FlatBuffers `26.12` & `postcard 1.2` (2025–2026): Zero-Copy Wire Serialization & Verifier Floors](./rkyv-08-flatbuffers-2612-and-postcard-12-2025-2026-zero-copy-wire-serialization-rustsec-2026-0233-0235-0575-verifier-floors-and-vs-capnp-for-id-iroh-and-fleet-2026.md)
- [Cap'n Proto `1.4` & `capnp-rust 0.25.6` (2025–2026): Zero-Copy OCap RPC & Promise Pipelining](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md)
- [UCAN `1.0` Delegation & Invocation (2025–2026): DAG-CBOR, Varsig & Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
