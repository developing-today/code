# BLAKE3 `1.8.9`, NATS Server `v2.15.4` (ML-DSA / X-Wing PQ Auth), and Automerge `3.6` / `samod` Refresh (2026)

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`#20785`)
- **Batch:** `research-library-lane2-b232-v1`
- **Snapshot date:** 2027-01-01
- **Scope:** Late-2026 security, supply-chain, and post-quantum upgrades across [`BLAKE3-team/BLAKE3`](https://github.com/BLAKE3-team/BLAKE3/releases) (`1.8.4` → **`1.8.9`**), [`nats-io/nats-server`](https://github.com/nats-io/nats-server/releases) (**`v2.15.4`** + `CVE-2026-58210`), and a quick refresh note on [`automerge/automerge`](https://github.com/automerge/automerge) (`3.6.0-signing-experimental`) + [`alexjg/samod`](https://github.com/alexjg/samod).

## 1. BLAKE3 `1.8.4` → `1.8.9`: Supply-Chain & Memory-Safety Audit

| Version     | Date / Commit             | Key Change                                                                                                                                  | Action for `id`, `iroh`, `fleet`                                                       |
| ----------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| **`1.8.9`** | Dec 1, 2026 (`3d2992d`)   | Fixed **out-of-bounds reads in AVX2 & AVX-512 assembly** (overreads discarded, but could fault on unreadable guard page)                    | **Upgrade pin to `>= 1.8.9`**                                                          |
| `1.8.8`     | Late Nov 2026 (`282d066`) | Short-input alignment optimizations; soundness fix in hidden `blake3_xof_many_avx512`; `Hash::to_hex`/`from_hex` hardened for constant-time | Included in `1.8.9`                                                                    |
| **`1.8.7`** | Aug 20, 2026 (`f3149ec`)  | **Removed `arrayref` dependency** after the crates.io owner was compromised                                                                 | **Verify no workspace lockfile still carries `blake3 <= 1.8.6` solely for `arrayref`** |
| `1.8.6`     | Aug 5, 2026 (`77b257e`)   | `update_mmap` / `update_mmap_rayon` / `b3sum` use `seek` instead of metadata length; works on Linux block devices and Windows `NUL`         | Helpful for image/disk verification tools                                              |
| `1.8.5`     | Apr 24, 2026 (`93a431c`)  | Disables LTO for C intrinsics from Rust build (fixes Arch Linux ARM `#550`)                                                                 | Avoids ARM cross-build breakage                                                        |
| `1.8.4`     | Mar 30, 2026 (`b97a24f`)  | `digest` `0.10` → `0.11` (breaking under `traits-preview`); **`~20%` WASM SIMD speedup** (`wasm32_simd`)                                    | Relevant to browser/Wasm content hashing                                               |

_Verified metadata ([XERJ summary](https://xerj.org/rust/blake3-rust-parallel-hashing), Dec 26, 2026): 6,591 stars, 275.1M total crates.io downloads, licensed `CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception`._

## 2. NATS Server `v2.15.4` (Dec 15, 2026): Post-Quantum Operator Auth & `CVE-2026-58210`

- **Post-quantum cryptographic support (`#9004`):**
  - In operator mode, **operator, account, and user JWTs** can now be signed with **`ML-DSA`**.
  - Clients and leafnodes can authenticate using **`ML-DSA` NKeys**.
  - **Auth callouts** support `ML-DSA` signatures and **`X-Wing`** hybrid encryption with **dual-key gradual rollout**, preserving account identity across key migrations.
  - Server policy via `allowed_algorithms`; observability exposed on `varz` (`allowed_algorithms`, `key_algorithms`) and `idz` (`alt_ids`).
- **Operational & JetStream upgrades:**
  - Added `ocsp.allowed_clockskew` (default `30s`, `#9014`).
  - Concurrent lockless account connection-count updates (`#8905`); hot-reloadable `js_ack_fc_v2` (`#8999`).
  - Consumer lookups no longer block on stream storage ops (`#8939`), and filestore expiration/compaction/block removal update per-subject counts in bulk (`#8950`).
- **Security advisory — [`CVE-2026-58210`](https://www.echo.ai/cves/cve-2026-58210) (CVSS `7.5` High, CWE-400):**
  - Unauthenticated MQTT clients can exhaust server memory via incomplete `CONNECT` packets (published NVD Jul 8, 2026; not listed in CISA KEV as of Dec 28, 2026).
  - Fixed in `>= 2.12.12`, `>= 2.14.3` (and `2.15.4`). Any `fleet`/homelab deployment exposing NATS's MQTT port must be patched past those floors.

## 3. Automerge `3.6` Prereleases & `samod` Cross-Check

- [`automerge/automerge`](https://github.com/automerge/automerge) (Automerge 3: ~10× memory reduction) now uses npm dist-tags separating standard prereleases (`3.6.0-alpha.0` → `next`) from feature experiments such as **`3.6.0-signing-experimental.2`** (`signing-experimental`), signaling active work on **signed CRDT changes** alongside Rust crate `hexane`.
- [`alexjg/samod`](https://github.com/alexjg/samod) implements `automerge-repo` in Rust via two crates: **`samod`** (runtime-agnostic async API over `RuntimeHandle`) and **`samod-core`** (**sans-I/O** core for FFI/embedded/deterministic testing), matching the sans-I/O design preference used across our Rust networking stack.

## Related Lane 2 Research

- [Verkle Trees (EIP-6800) vs. Partitioned Binary Trees (Dec 2026), BLAKE3, and Post-Quantum Proofs](./verkle-trees-eip-6800-vs-partitioned-binary-trees-eip-8297-eip-8347-dec-2026-blake3-post-quantum-stateless-proofs-and-live-state-migration-for-id-and-fleet-2026.md)
- [RabbitMQ 4.0–4.4.2 and Native AMQP 1.0 vs. NATS JetStream, MQTT, and Zenoh](./rabbitmq-40-to-442-and-native-amqp-10-2024-2026-khepri-mnesia-removal-quorum-queues-9month-eol-cve-2026-67421-and-vs-nats-jetstream-mqtt-zenoh-for-fleet-and-homelab-2026.md)
- [ZeroMQ 4.3.5 and NNG 1.12–2.0-rc2 vs. NATS, Zenoh, and Iroh](./zeromq-435-zmtp-31-curvezmq-and-nng-112-to-20-rc2-2025-2026-brokerless-scalability-protocols-dtls-13-anng-rust-and-vs-nats-zenoh-iroh-for-fleet-super-and-id-2026.md)
- [`noq` QUIC and `iroh-blobs` 1.0 Modular P2P Transport Refresh](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
- [Willow Transfer Protocol (WTP, Oct 2026): BAB Verifiable Slices and `iroh-willow`](./willow-transfer-protocol-wtp-oct-2026-bab-verifiable-slices-relative-meadowcap-and-iroh-willow-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`)

- Audit workspace `Cargo.lock` files to bump **`blake3 >= 1.8.9`** (AVX2/AVX-512 OOB read fix + compromised `arrayref` removal from `1.8.7`).
- Verify any `fleet`/homelab NATS Server deployment is **`>= 2.15.4`** (or `>= 2.12.12` / `>= 2.14.3` for `CVE-2026-58210`) and plan an evaluation of `ML-DSA` NKeys / `X-Wing` auth callout dual-key rollout.
- Track `automerge` `signing-experimental` and `samod-core` sans-I/O maturity for signed local-first state sync in `id`.

## Sources

- GitHub — [`BLAKE3-team/BLAKE3` Releases](https://github.com/BLAKE3-team/BLAKE3/releases) (`1.8.4`–`1.8.9`)
- XERJ — [`blake3 1.8.9` summary](https://xerj.org/rust/blake3-rust-parallel-hashing) (Dec 26, 2026)
- GitHub — [`nats-io/nats-server` Releases](https://github.com/nats-io/nats-server/releases) (`v2.15.4`, Dec 15, 2026)
- Echo — [`CVE-2026-58210` Advisory](https://www.echo.ai/cves/cve-2026-58210) (Dec 27, 2026)
- GitHub — [`automerge/automerge`](https://github.com/automerge/automerge) and [`alexjg/samod`](https://github.com/alexjg/samod)
