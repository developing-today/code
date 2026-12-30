# Trillian Tessera, C2SP `tlog-tiles` & Transparent Keyservers: Static Object-Storage Transparency Logs (`2025`–`2026`)

- **Slug**: `trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026`
- **Lane**: `decentralization-and-protocols` (`lane2-b065`, single-file additive patch)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [IETF Merkle Tree Certificates (`plants-09`), Cloudflare CA, Chrome & Let's Encrypt (2026)](./ietf-merkle-tree-certificates-plants-09-cloudflare-ca-chrome-and-lets-encrypt-2026.md)
  - [Sigsum v2, C2SP `tlog-witness` v1.1, ML-DSA-44 & `tlog-tiles` vs. Reed (2026)](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
  - [C2SP `tlog-witness` & Sigsum v2 for Cloudflare Nix Binary Cache (Starter)](./c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter.md)
  - [Iroh 1.0 & `iroh-blobs` 0.90->1.0 Modular Protocols (2026)](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [STATUS-lane2-b063](../STATUS-lane2-b063.md)

## Executive Summary

**Trillian Tessera** (`github.com/transparency-dev/tessera`, Apache-2.0, GA `v1.0` in September 2025, `v1.0.4` + active December 2026 `main`) replaces Trillian v1's multi-service microservice stack with an embeddable Go library that writes **C2SP `tlog-tiles`** directly to cloud object storage (GCS, S3/S3-compatible) or POSIX filesystems ([Tessera GitHub](https://github.com/transparency-dev/tessera), [Tessera v1.0 GA Announcement](https://blog.transparency.dev/tessera-v1-0-is-here)). By late 2026, Tessera underpins **TesseraCT** (Static CT API logs reaching **18,000 leaves/sec** on self-hosted hardware), **Sigstore Rekor v2** (`rekor-tiles/v2` `v2.4.10`, December 9, 2026, including an OIDC identity log for post-quantum signing), and lightweight **transparent keyservers** built in under 500 lines of Go using **Torchwood**, **`c2sp.org/vrf-r255`**, and the public **Witness Network** ([Sigstore `rekor-tiles/v2`](https://pkg.go.dev/github.com/sigstore/rekor-tiles/v2), [Building a Transparent Keyserver](https://words.filippo.io/keyserver-tlog/)).

For `developing-today/code`—specifically **`id`** (accountable key/handle directories and `world-facts` attestations), **Cloudflare Nix binary cache** (tamper-evident narinfo/build-artifact transparency served as static tiles from Cloudflare R2), and **`fleet`** (signed release & update manifests)—Tessera demonstrates how to get public, witness-cosigned cryptographic accountability with static CDN read-scaling and near-zero idle TCO.

## Architecture & Lifecycle Model

### 1. Library-First "Personalities" Instead of Microservices

Trillian v1 required running three cooperating services (Log Server, Log Signer, Personality/CTFE) plus leader election and a hot relational database serving both reads and writes. Tessera collapses the write path into a single Go library embedded inside an application-specific **personality** (e.g., TesseraCT, Rekor v2, or a custom keyserver), while offloading 100% of the read path to static **C2SP `tlog-tiles`** files served directly from object storage, a CDN, `nginx`, or Caddy ([Tessera GitHub](https://github.com/transparency-dev/tessera), [TesseraCT GitHub](https://github.com/transparency-dev/tesseract)).

### 2. Three-Stage Asynchronous Pipeline (`Sequencing -> Integration -> Publishing`)

Tessera separates durability from Merkle tree computation and witness cosigning:

1. **Sequencing**: `appender.Add(ctx, tessera.NewEntry(data))` buffers entries in memory (`WithBatching`) and returns a future `func() (Index, error)`. Once the sequencer flushes a batch to the backend's atomic coordinator (Spanner, Aurora/MySQL, or POSIX lock), each entry receives an immutable, contiguous 0-based index. **Caveat**: intra-batch index order is not guaranteed unless `batchSize=1` (which trades throughput for strict sequential ordering).
2. **Integration**: A background worker merges sequenced entries into Merkle hash tiles and entry bundles, writing immutable static tiles to storage. Entry payloads are capped at **64 KB** under `tlog-tiles` (or **256 KB** under `WithCTLayout` for Static CT).
3. **Publishing**: A periodic background loop (`WithCheckpointInterval`, `WithCheckpointRepublishInterval`) signs a Checkpoint (`WithCheckpointSigner`), queries witnesses in parallel against a C2SP **`TLogPolicy`** (`WithWitnessPolicy`, migrated from legacy `WitnessGroup` in late 2026 PR `#1162`/`#1163`), and publishes the checkpoint only if the witness quorum is satisfied. Interactive personalities that must return an inclusion proof synchronously use `tessera.PublicationAwaiter`.

### 3. Storage Drivers, Quiescence & Zero-Compute Freezing

| Backend Driver     | Coordinator / Write Path | Read Path                            | Status (`Dec 2026`)                         | Notes                                                            |
| ------------------ | ------------------------ | ------------------------------------ | ------------------------------------------- | ---------------------------------------------------------------- |
| **GCP**            | Cloud Spanner            | Google Cloud Storage (GCS)           | Appender / Antispam / GC GA; Migration Beta | `~5,000 entries/s` baseline; TesseraCT staging `1.7k QPS`        |
| **AWS / S3+MySQL** | Aurora / MySQL           | Amazon S3 (or S3-compatible)         | Appender / Antispam / GC GA; Migration Beta | CI-tested against local MySQL + SeaweedFS (PR `#1321`, Dec 2026) |
| **POSIX**          | Local filesystem + lock  | `http.FileServer`, `nginx`, or Caddy | Appender / Antispam / GC GA; Migration Beta | `> 10,000 entries/s` (up to `18,000 leaves/s` at IPng)           |

- **Freezing a log to zero compute**: Once a temporal shard or completed release log disables `Add()` and its next-available sequence number converges with the published checkpoint size (**quiescent** state), operators can **shut down all Tessera binaries and delete the sequencing and antispam databases**, leaving only static object-storage tiles for permanent read-only verification ([Tessera GitHub](https://github.com/transparency-dev/tessera)).
- **Active late-2026 roadmap**: **Mirrored logs** (`#576`, `WithMirrors` PR `#1077`, `mirror_lifecycle.go` updates through Dec 2026) and **Merkle Tree Certificates** (`#945`) are in active development; multi-shard shared-resource pooling (`#589`) and Trillian v1 -> Tessera migration (`#577`) remain open.

## Transparent Keyserver Blueprint (`< 500 LoC` with Tessera + Torchwood)

Filippo Valsorda's production reference (`keyserver.geomys.org`, Dec 19, 2025) shows how to retrofit any centralized directory or registry with public cryptographic accountability in **472 insertions / 9 deletions across 7 files** without changing end-user UX ([Building a Transparent Keyserver](https://words.filippo.io/keyserver-tlog/)):

1. **Base tlog + "Spicy Signatures" (`+259 LoC`)**: Embeds POSIX Tessera (`WithBatching(1)`, `1s` checkpoint interval, `24h` republish, `PublicationAwaiter` polling at `25ms`). On lookup, the server returns a self-contained **`c2sp.org/tlog-proof@v1`** (entry index + inclusion proof + signed checkpoint) that clients verify completely offline via `torchwood.VerifyProof`—behaving like a drop-in "fat signature."
2. **Email Privacy & Cryptographic Deletion via `c2sp.org/vrf-r255` (`+125 LoC`)**: Logging plaintext emails would enable mass enumeration, and plain hashes allow offline dictionary attacks. Replacing the identifier with a Ristretto255 Verifiable Random Function (`vrf-r255(email)`) and embedding the VRF proof in `tlog-proof` extra data restores online-rate-limited lookup semantics **and** gives users a practical right-to-be-forgotten: stopping VRF issuance for a deleted email makes its historical tlog entries unlinkable without mutating the log.
3. **Anti-Poisoning with Fixed 96-Byte Leaves (`+93 LoC`)**: Storing arbitrary user-supplied strings in an immutable log invites illicit-content smuggling. Instead, the log stores fixed 96-byte entries `vrf-r255(email) || SHA-256(pubkey)` while persisting the raw public key in SQLite **before** calling `Add()` (critical ordering invariant: losing the raw key after logging is indistinguishable from equivocating to monitors).
4. **Split-View Protection via Witness Network (`+43 LoC` + `+15 LoC` freshness)**: Adding a 2-of-3 C2SP witness policy (TrustFabric, Mullvad, Geomys) adds `< 1s` latency while requiring only `O(1)` witness storage (`O(log N)` consistency proof per cosignature). Monitors must also check **witness cosignature timestamps** (`+15 LoC`) so a malicious operator cannot feed them a stale historical checkpoint.

## Ecosystem Deployments & Performance Benchmarks (`2025`–`2026`)

- **TesseraCT (Static CT API)**: Single-tenant successor to Trillian CTFE using `filippo.io/sunlight/chain` for strict CT chain verification and flag-based configuration. IPng Networks deployed the first self-hosted TesseraCT instance with `nginx` serving static tiles, measuring **18,000 leaves/sec**—roughly two orders of magnitude above global WebPKI certificate issuance throughput ([Tessera v1.0 GA Announcement](https://blog.transparency.dev/tessera-v1-0-is-here), [TesseraCT GitHub](https://github.com/transparency-dev/tesseract)).
- **Sigstore `rekor-tiles/v2` (`v2.4.10`, Dec 9, 2026)**: Ships backend-isolated binaries (`rekor-server-gcp`, `rekor-server-aws`, `rekor-server-posix`) supporting both standard `hashedrekord`/`dsse` entries and an **OIDC identity transparency log** (`--oidc-config`) explicitly built for **post-quantum cryptographic signing** ([Sigstore `rekor-tiles/v2`](https://pkg.go.dev/github.com/sigstore/rekor-tiles/v2)). Lightweight Kubernetes charts (e.g., `quench-rekor-tiles`) run a single StatefulSet + PVC + Caddy tile server with zero Trillian or MySQL ([Artifact Hub `rekor-tiles`](https://artifacthub.io/packages/helm/quench-rekor-tiles/rekor-tiles/0.0.1)).

## Failure Modes & Design Trade-Offs

1. **POSIX Antispam BadgerDB OOM**: Tessera's 2-layer antispam (in-memory LRU + persistent hash->index store) is explicitly **best-effort** (not strongly atomic) and compute-heavy. Under heavy write loads on the POSIX driver, BadgerDB can exhaust RAM—operators **must** set `GOMEMLIMIT` (e.g., `GOMEMLIMIT=2GiB`) or disable antispam for non-publicly-writable logs ([Tessera GitHub](https://github.com/transparency-dev/tessera)).
2. **Witness Quorum Liveness vs. Split-View Safety**: If a configured `TLogPolicy` quorum cannot be satisfied (e.g., witness outage or overly aggressive checkpoint interval), **no checkpoint is published** and `PublicationAwaiter` blocks. Conversely, complex M-of-N witness DAGs (e.g., 3-of-10) require periodically feeding monitors cosignatures from at least `(N - M + 1)` operators (e.g., 8-of-10) to prevent split views ([Building a Transparent Keyserver](https://words.filippo.io/keyserver-tlog/)).
3. **Full-Log Monitoring & Absence of "Latest-Entry" Proofs**: A plain `tlog-tiles` log forces monitors to download all entries to audit an identity, and an inclusion proof only proves an entry _existed_—not that it is the _most recent_ key (revocation/freshness requires **Verifiable Indexes (VI)**, targeted for production in late 2026).
4. **Claimant Model & Spam Filtering Belong in the Personality**: Tessera intentionally does not validate entry semantics; personalities must enforce schema, size, rate-limit, and issuer/root filters before calling `Add()` ([Transparency.dev Summit 2025 Tessera Slides](https://transparency.dev/pdfs/summit2025/tessera.pdf)).
5. **Cross-Platform / Wasm / Android Implications**: Because verification (`torchwood.VerifyProof` / `c2sp.org/tlog-proof@v1` + `vrf-r255`) is pure deterministic cryptography over compact static tiles (`~1–2 KB` proofs), thin Rust/Wasm (`id` web/PWA) and Java/JNI (`id` Android Launchpad) clients can verify inclusion and witness cosignatures completely offline without running Go or heavy TLS/X.509 stacks.

## Verified Facts vs. Vendor Claims vs. Speculation

- **Verified primary facts**: Tessera `v1.0` GA (Sep 22, 2025), `v1.0.4` + Dec 2026 `main` commits (`TLogPolicy` migration `#1162`/`#1163`, SeaweedFS+MySQL CI `#1321`, `WithMirrors` `#1077`), 64 KB / 256 KB entry limits, POSIX BadgerDB `GOMEMLIMIT` warning, and quiescence/freezing workflow (`github.com/transparency-dev/tessera`); Sigstore `rekor-tiles/v2` `v2.4.10` (Dec 9, 2026) backend-split binaries and OIDC identity log (`pkg.go.dev`); Filippo Valsorda's 472-LoC `vrf-r255` + anti-poisoning + witness-cosigned keyserver (`words.filippo.io/keyserver-tlog/`).
- **Operator-reported benchmarks**: `> 10,000 entries/s` POSIX and `5,000 entries/s` GCP (TrustFabric team); `18,000 leaves/s` self-hosted TesseraCT + `nginx` (IPng Networks).
- **Forward-looking / architectural inference**: Production readiness timeline of Verifiable Indexes (VI) and applying Tessera's S3+MySQL driver directly to Cloudflare R2 + Turso/MySQL for `developing-today/code` binary-cache and identity logs.

## Concrete Relevance to `developing-today/code` (`id`, Cloudflare Nix Cache, `fleet`, `super`)

1. **Cloudflare R2 + Nix Binary Cache Transparency**: Pair Tessera's S3+MySQL driver (already CI-validated against non-AWS S3 via SeaweedFS) with **Cloudflare R2** to publish a C2SP `tlog-tiles` log of Nix `.narinfo` hashes and ROC Arcade cartridge digests—serving read proofs directly from R2/CDN with zero Worker compute on reads and freezing old release shards to zero DB cost.
2. **Accountable `id` Handle / Key Directory (`vrf-r255` + Anti-Poisoning)**: Adopt the `vrf-r255(handle) || SHA-256(pubkey)` 96-byte leaf format for `id` hosted handle/key lookups so `id` Launchpad (Android) and web clients verify offline "spicy signatures" (`c2sp.org/tlog-proof@v1`) without exposing user handles to offline enumeration or risking immutable log poisoning.
3. **`fleet` Signed Release & Config Log**: Embed a single-binary POSIX/S3 Tessera personality in `fleet` control-plane CI to log release manifests and witness-cosign checkpoints against the public Witness Network (or a 2-of-3 private/public quorum) before devices accept OTA updates.
4. **Strict Pre-Log Persistence Invariant**: Whenever `id` or `fleet` logs hashed artifacts (`SHA-256(payload)`), persist the preimage durably **before** calling `appender.Add()` and enforce witness-timestamp freshness checks in monitors.

## Primary Sources & Citations

1. [Trillian Tessera Repository (`v1.0.4` & Dec 2026 `main`) — `transparency-dev/tessera`](https://github.com/transparency-dev/tessera)
2. [Tessera v1.0 is here — Transparency.dev Community Blog (Sep 22, 2025)](https://blog.transparency.dev/tessera-v1-0-is-here)
3. [Building a Transparent Keyserver (`keyserver.geomys.org`, Tessera + Torchwood + `vrf-r255`) — Filippo Valsorda (Dec 19, 2025)](https://words.filippo.io/keyserver-tlog/)
4. [TesseraCT (Static CT API on Tessera) — `transparency-dev/tesseract`](https://github.com/transparency-dev/tesseract)
5. [Introducing TesseraCT — Transparency.dev Community Blog (Aug 14, 2025)](https://blog.transparency.dev/introducing-tesseract)
6. [Sigstore `rekor-tiles/v2` (`v2.4.10`, Dec 9, 2026) — Go Packages](https://pkg.go.dev/github.com/sigstore/rekor-tiles/v2)
7. [Rekor v2 Alpha Announcement — Sigstore Blog (Apr 17, 2025)](https://blog.sigstore.dev/rekor-v2-alpha/)
8. [Tessera Architecture & Claimant Model Slides — Transparency.dev Summit 2025](https://transparency.dev/pdfs/summit2025/tessera.pdf)
9. [QuenchWorks `rekor-tiles` Helm Chart (StatefulSet + PVC + Caddy) — Artifact Hub (Sep 29, 2026)](https://artifacthub.io/packages/helm/quench-rekor-tiles/rekor-tiles/0.0.1)
