# `drand` v2, League of Entropy `quicknet` & `tlock` Timelock Encryption (2025–2026): BLS12-381 G1 (`RFC 9380`), Cloudflare Relays, `v2.0` Control-Plane Post-Mortem, and Post-Quantum Limits for `id` & `launchpad`

**Last audited**: 2026-12-29
**Lane**: Research Library Lane 2 — Decentralization & Protocols (`Refs #20785`)
**Primary subjects**: [`drand/drand` (`v2.1+`)](https://github.com/drand/drand/releases), [League of Entropy `quicknet`](https://docs.drand.love/blog/2023/10/16/quicknet-is-live/), [`drand v2.0` Security Post-Mortem](https://docs.drand.love/blog/2025/03/21/drand-v2-0-postmortem/), [Verifying `quicknet` on Ethereum (EIP-2537)](https://docs.drand.love/blog/2025/08/26/verifying-bls12-on-ethereum/)

## Executive Summary

**`drand`** is the threshold-cryptography distributed randomness beacon operated by the **League of Entropy** (including Cloudflare, Protocol Labs, StorSwift, and academic/ecosystem partners), producing publicly verifiable, unbiasable randomness every **3 seconds** on its flagship **`quicknet`** mainnet (`chain-hash`: `52db9ba70e0cc0f6eaf7803dd07447a1f5477735fd3f661792ba94600c84e971`) ([`quicknet` Launch](https://docs.drand.love/blog/2023/10/16/quicknet-is-live/)). Because `quicknet` runs in **unchained mode** using **`bls-unchained-g1-rfc9380`** (BLS12-381 with 48-byte signatures on G1 and 96-byte public keys on G2), any client can predict the exact message that will be threshold-signed at a future round—enabling **timelock encryption (`tlock`)** via Boneh-Franklin Identity-Based Encryption (IBE) without trusting a single custodian ([`quicknet` Launch](https://docs.drand.love/blog/2023/10/16/quicknet-is-live/), [Frontier Model Weight Security Sep 2026](https://silent.engineer/superdefense/Frontier_Model_Weight_Security_First_Edition.pdf)).

Between 2024 and late 2026, three operational and cryptographic realities crystallized for engineers evaluating `drand` and `tlock` for **`id`**, **`launchpad`**, **`fleet`**, and **`roc-arcade`**:

1. **Control-Plane Separation Lesson (`drand v2.0` → `v2.1.0`, Mar 2025)**: In February 2025, an independent Rust implementer (`@version513`, StorSwift) uncovered a critical group private-key recovery flaw in `drand v2.0.0` caused by merging operator control RPCs (`Command`, `DKGStatus`) and inter-node DKG gossip RPCs (`Packet`, `BroadcastDKG`) into one `DKGControl` gRPC service; fixed in `v2.1.0` by splitting `DKGControl` (local-only) from `DKGPublic` (peer-only) ([`drand v2.0` Security Post-Mortem](https://docs.drand.love/blog/2025/03/21/drand-v2-0-postmortem/)).
2. **Network Sunsetting Permanently Bricks Future Timelocks**: When the League of Entropy sunsetted `fastnet` on November 6, 2024, operators **deleted all secret key material** rather than publishing it ([`fastnet` Sunsetting](https://docs.drand.love/blog/fastnet-to-be-sunset/)). Any ciphertext timelocked to a round beyond a beacon network's lifespan becomes **permanently undecryptable**—making `tlock` suitable for **short-to-medium horizons** (minutes to months: sealed-bid auctions, commit-reveal game turns, scheduled release keys) and **unsuitable** for multi-year archival vaults or dead-man switches without a fallback key.
3. **Zero Post-Quantum Resistance**: BLS12-381 pairings are classically secure (`~128-bit`) but broken by Shor's algorithm on a cryptographically relevant quantum computer. Long-lived secrets in `id` and `fleet` must continue using hybrid post-quantum encryption (`age` v1.4 `ML-KEM-768+X25519`) rather than `tlock` alone ([`age` v1.3–v1.4.0 & `rage` Audit](./age-v13-to-v140-and-rage-2025-2026-post-quantum-default-mlkem768x25519-hpke-tagv2-detached-headers-decryptreaderat-and-plugin-cves-for-id-fleet-and-nix-2026.md)).

## 1. Cryptographic & Protocol Architecture

### 1.1 Threshold BLS12-381, Pedersen DKG & Unchained `quicknet`

- **Distributed Key Generation (Pedersen DKG)**: Independent League of Entropy operators run a one-time Pedersen DKG (and periodic resharing ceremonies) to establish a group public key $P$ with signing threshold $t$ out of $n$ operators. Security holds as long as fewer than $t$ operators collude, and liveness holds as long as at least $t$ operators remain online ([On-Chain Randomness Nov 2026](https://blockchaindose.com/on-chain-randomness-drand-vdf/), [arXiv 2606.05433](https://arxiv.org/pdf/2606.05433)).
- **G1-G2 Swap (`bls-unchained-g1-rfc9380`)**: Legacy `default` and `fastnet` networks placed signatures on G2 (96 bytes). `quicknet` swapped signatures to **G1 (48 bytes)**—cutting beacon size by **50%**—and adopted RFC 9380 hash-to-curve compliance, with **3-second round periods** ([`quicknet` Launch](https://docs.drand.love/blog/2023/10/16/quicknet-is-live/)).
- **Unchained Mode & Timelock Encryption (`tlock`)**: In chained mode, round $r$ signs $H(\sigma_{r-1} \parallel r)$, so future messages are unpredictable. In `quicknet`'s unchained mode, round $r$ signs $H(r)$ directly. Under Boneh-Franklin IBE, a sender encrypts a symmetric content-encryption key (e.g., an `age` file key) against the future round identity $H(r)$ and group public key $P$; once the League of Entropy publishes the 48-byte threshold signature $\sigma_r$ at round $r$, anyone holding $\sigma_r$ can derive the decryption key locally without contacting the sender ([`quicknet` Launch](https://docs.drand.love/blog/2023/10/16/quicknet-is-live/), [Timelock on Mainnet](https://docs.drand.love/blog/2023/03/28/timelock-on-fastnet/)).
- **Multi-Relay Distribution**: Public beacons are mirrored across independent HTTP(S) and libp2p Gossipsub relays (e.g., `api.drand.sh`, Cloudflare `drand.cloudflare.com`, StorSwift). Because every 48-byte beacon is self-verifying against the pinned `quicknet` group public key, relays are **untrusted for integrity**—clients should configure multi-relay fallback purely for liveness ([`fastnet` Sunsetting](https://docs.drand.love/blog/fastnet-to-be-sunset/)).

### 1.2 On-Chain Verification & Ecosystem Adoption (2025–2026)

- **Ethereum Pectra (`EIP-2537`)**: Following Ethereum's Pectra upgrade (which introduced native BLS12-381 precompiles), smart contracts can directly verify `quicknet`'s 48-byte G1 beacons on-chain for sealed-bid auctions, lotteries, and MEV-resistant commit-reveal protocols ([Verifying `quicknet` on Ethereum, Aug 2025](https://docs.drand.love/blog/2025/08/26/verifying-bls12-on-ethereum/), [On-Chain Randomness Nov 2026](https://blockchaindose.com/on-chain-randomness-drand-vdf/)).
- **Multi-Implementation Security Value**: The March 2025 `v2.0` gRPC post-mortem explicitly credited StorSwift's alternative **Rust implementation** effort with surfacing the `DKGControl` / `DKGPublic` privilege-boundary bug—underscoring why independent spec-driven implementations catch assumptions that single-codebase audits miss ([`drand v2.0` Security Post-Mortem](https://docs.drand.love/blog/2025/03/21/drand-v2-0-postmortem/)).

## 2. Failure Modes & Security Trade-Offs

| Risk / Failure Mode | Mechanism | Impact | Mitigation |
| :--- | :--- | :--- | :--- |
| **Control vs. Peer RPC Conflation** (`v2.0.0`) | Merging operator `Command` RPCs with inter-node `BroadcastDKG` on the private network port | Full group private-key recovery by any allowlisted peer | Upgrade to `drand >= v2.1.0` (`DKGControl` local-only vs. `DKGPublic` peer-only) ([Post-Mortem](https://docs.drand.love/blog/2025/03/21/drand-v2-0-postmortem/)) |
| **Beacon Network Sunsetting** (`fastnet` Nov 2024) | League of Entropy deletes secret shares on shutdown | All ciphertexts timelocked past shutdown become permanently undecryptable | Restrict `tlock` to short/medium horizons (hours–months); always include a backup recipient key for archival data ([`fastnet` Sunsetting](https://docs.drand.love/blog/fastnet-to-be-sunset/)) |
| **Single-Relay Liveness Outage** | Hardcoding one HTTP relay (e.g., only `api.drand.sh`) | Temporary failure to fetch round $\sigma_r$ | Configure multi-relay fallback (`api.drand.sh`, `drand.cloudflare.com`, Gossipsub) and verify BLS12-381 signature locally |
| **Threshold Collusion ($t$-of-$n$)** | Compromising $\ge t$ League of Entropy nodes simultaneously | Premature decryption of timelocked ciphertexts or beacon bias | Do not use `tlock` as sole confidentiality barrier for nation-state / multi-year secrets |
| **Quantum Harvest-Now-Decrypt-Later** | Shor's algorithm breaks BLS12-381 pairings | Retroactive break of timelocked KEKs | Pair long-term confidentiality with hybrid PQ encryption (`age` v1.4 `ML-KEM-768+X25519`) |

## 3. Comparative Positioning vs. Adjacent Lane 2 Primitives

| Primitive | Core Guarantee | Trust Assumption | Post-Quantum? | Best Fit in `developing-today/code` |
| :--- | :--- | :--- | :--- | :--- |
| **`drand` `quicknet` + `tlock`** | Unbiasable 3s public randomness + time-gated decryption | Honest majority ($< t$ colluding League of Entropy nodes) | No (BLS12-381) | Commit-reveal game turns (`roc-arcade`), fair shuffles/seeds, short-horizon sealed bids (`launchpad`) |
| **Verifiable Delay Functions (VDFs)** | Sequential wall-clock delay without honest-majority quorum | Bounded attacker ASIC speedup over honest evaluator | No (RSA/class-group VDFs) | Trustless delay proofs where threshold committees are unacceptable |
| **`age` v1.4 (`ML-KEM-768+X25519`)** | Long-term file/backup confidentiality | Recipient private key secrecy | **Yes (Hybrid PQ)** | Default encryption for `id`, `fleet`, and Nix secrets ([`age` v1.4 Audit](./age-v13-to-v140-and-rage-2025-2026-post-quantum-default-mlkem768x25519-hpke-tagv2-detached-headers-decryptreaderat-and-plugin-cves-for-id-fleet-and-nix-2026.md)) |
| **C2SP `tlog` / Tessera / Sigsum** | Append-only public timestamping & transparency proofs | Witness quorum (not time-gated decryption) | Signature-agile | Binary cache & release attestation ([Tessera / C2SP `tlog`](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md), [Sigsum v2](./c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter.md)) |

### Cross-Links to Adjacent Research Catalog Entries

- **Post-Quantum Encryption & Hashing**: [`age` v1.3–v1.4.0 & `rage` (Hybrid `ML-KEM-768+X25519`)](./age-v13-to-v140-and-rage-2025-2026-post-quantum-default-mlkem768x25519-hpke-tagv2-detached-headers-decryptreaderat-and-plugin-cves-for-id-fleet-and-nix-2026.md), [BLAKE3 1.8.0–1.8.9 & `bao-tree`](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- **Transparency Logs & Cloudflare Privacy Primitives**: [Trillian Tessera & C2SP `tlog-tiles`](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md), [C2SP `tlog` Witness & Sigsum v2](./c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter.md), [Chunked OHTTP & Post-Quantum Privacy Pass](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md)
- **Local-First & P2P Substrates**: [Automerge 3.6, Keyhive & Subduction](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md), [Iroh 1.0 Wire Stability & QNT](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)

## 4. Concrete Relevance to `id`, `launchpad`, `fleet`, and `roc-arcade`

1. **Verifiable Seeds & Fair Matchmaking (`roc-arcade`)**: `quicknet`'s 3-second unbiasable 48-byte beacons (cached at Cloudflare's edge via `drand.cloudflare.com`) provide zero-infrastructure, auditable daily-challenge seeds and commit-reveal multiplayer RNG without running a trusted game server.
2. **Short-Horizon Sealed Reveals (`launchpad`)**: Useful for sealed-bid auctions, timed drops, or blind voting where release windows are minutes-to-weeks, always paired with multi-relay fetching and local BLS12-381 G1 verification.
3. **RPC Control-Plane Separation Rule (`id` & `fleet`)**: Apply the `drand v2.0` post-mortem directly to our own gRPC/iRPC/Cap'n Web daemons—**never multiplex local operator-control RPCs onto the same service interface or listener as peer-to-peer network RPCs**, even when the peer port is allowlisted.

## 5. Sources & References

- [drand Blog — `quicknet` is live on the League of Entropy mainnet (`bls-unchained-g1-rfc9380`, 3s period, G1-G2 swap)](https://docs.drand.love/blog/2023/10/16/quicknet-is-live/)
- [drand Blog — `drand v2.0` security post-mortem (`DKGControl` vs. `DKGPublic` split in `v2.1.0`, Mar 21, 2025)](https://docs.drand.love/blog/2025/03/21/drand-v2-0-postmortem/)
- [drand Blog — Verifying the `quicknet` beacons on Ethereum (EIP-2537, Aug 26, 2025)](https://docs.drand.love/blog/2025/08/26/verifying-bls12-on-ethereum/)
- [drand Blog — `fastnet` sunsetting dates are set (secret key deletion policy, Sep 14, 2024)](https://docs.drand.love/blog/fastnet-to-be-sunset/)
- [drand Blog — Timelock Encryption is now supported on drand mainnet](https://docs.drand.love/blog/2023/03/28/timelock-on-fastnet/)
- [GitHub `drand/drand` — Releases (`v2.1.4-pre1`, 2025)](https://github.com/drand/drand/releases)
- [BlockchainDose — On-Chain Randomness: Drand & Verifiable Delay Functions (Nov 19, 2026)](https://blockchaindose.com/on-chain-randomness-drand-vdf/)
- [Frontier Model Weight Security (Sep 21, 2026) — `drand` `quicknet` timelock KEK architecture](https://silent.engineer/superdefense/Frontier_Model_Weight_Security_First_Edition.pdf)
