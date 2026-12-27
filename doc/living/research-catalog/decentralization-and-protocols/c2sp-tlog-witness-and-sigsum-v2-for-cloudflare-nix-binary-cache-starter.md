# C2SP `tlog-witness` & Sigsum v2 for Cloudflare/Nix Binary Cache

- **Slug**: `c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r2` (Deep Research Article — Promoted from `r1` Starter Draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`
- **Parent Research**: [Sigsum v2, C2SP `tlog-witness` v1.1 (`ML-DSA-44`), and `tlog-tiles` vs. Reed (Late 2026)](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)

## Executive Summary

A Nix binary cache hosted on **Cloudflare R2** relies today on Ed25519 `.narinfo` signatures (`Sig:` lines) that prove a build was signed by a trusted key, but cannot detect **compromised-key equivocation** (e.g., serving a backdoored closure only to a targeted developer or CI runner while hiding it from everyone else). By adopting the late-2026 composable **C2SP.org** transparency-log stack—**`c2sp.org/tlog-tiles`** (Oct 7, 2026), **`c2sp.org/tlog-witness` v1.1.0** (Oct 7, 2026, recommending post-quantum **`ML-DSA-44`**), and **`c2sp.org/tlog-policy`** (Dec 4, 2026)—we can publish an append-only, witness-cosigned transparency log directly alongside our `.narinfo` files in Cloudflare R2 with zero database servers on the read path, offline verification on client machines, and straightforward alignment with **Sigsum `v2.0.0`** as `C2SP/C2SP#244` finalizes the unified post-quantum leaf format ([C2SP `tlog-tiles`](https://c2sp.org/tlog-tiles), [C2SP `tlog-witness`](https://c2sp.org/tlog-witness), [C2SP `tlog-policy`](https://c2sp.org/tlog-policy), [Transparency.dev Summit 2026: Sigsum v1 vs v2](https://transparency.dev/summit2026/talks/sigsum/)).

## Architecture & Protocol Mechanics on Cloudflare R2

### 1. Static `c2sp.org/tlog-tiles` Layout on R2

`c2sp.org/tlog-tiles` eliminates traditional dynamic log-serving APIs (like Trillian gRPC endpoints) in favor of static, CDN-cacheable objects ([C2SP `tlog-tiles`](https://c2sp.org/tlog-tiles)):

- **Tile Geometry**: Every full Merkle tile contains exactly **256 SHA-256 hashes (`8,192` bytes)** covering a subtree of height 8 (`n * 256^(l+1)` to `(n + 1) * 256^(l+1)`). Rightmost incomplete tiles are published at `<prefix>/tile/<L>/<N>.p/<W>` (`1..255` hashes) and MUST NOT be hashed upward.
- **Object-Store Path Encoding**: Tile index `<N>` is split into 3-digit `x`-prefixed segments (e.g., `1234067` → `x001/x234/067`), preventing hot-partition / flat-directory listing issues in R2 and S3-compatible object stores.
- **Cache-Control Discipline**:
  - `<prefix>/tile/<L>/<N>` (full `8,192`-byte tiles): `Cache-Control: public, max-age=31536000, immutable` (`application/octet-stream`).
  - `<prefix>/tile/<L>/<N>.p/<W>` (partial tiles): Short TTL (`max-age=60`) or immutable once replaced by a wider `.p/<W'>` or full tile.
  - `<prefix>/checkpoint`: `text/plain; charset=utf-8` with `Cache-Control: public, max-age=30, stale-while-revalidate=60` containing the `c2sp.org/signed-note` checkpoint plus `—` (U+2014) witness cosignature lines.

### 2. Witness Cosigning (`c2sp.org/tlog-witness` v1.1.0) & `ML-DSA-44`

- **Synchronous Submission (`POST <submission prefix>/add-checkpoint`)**: Whenever CI appends new Nix store-path / `.narinfo` digests to the log, the publisher submits `old <size>`, up to 63 canonical RFC 4648 base64 consistency-proof hashes, a blank line, and the signed checkpoint to each configured witness ([C2SP `tlog-witness`](https://c2sp.org/tlog-witness)).
- **Strict Error & Conflict Semantics**: Witnesses return `409 Conflict` (`Content-Type: text/x.tlog.size`, body = witness's current decimal size) if `old` is stale (enabling clean publisher retry with a refreshed consistency proof), `422 Unprocessable Entity` on invalid proofs or mismatched roots at equal size, `403` on bad log signatures, and `404` for unknown origins.
- **Post-Quantum Cosignatures (`ML-DSA-44`)**: `tlog-witness` v1.1.0 explicitly specifies **witnesses SHOULD use `ML-DSA-44`** (pure FIPS 204 ML-DSA with 1,312-octet public keys and 32-octet seeds per [C2SP `httpsig-pq`](https://c2sp.org/httpsig-pq)), while remaining compatible with Ed25519 cosignatures during transition.
- **Atomic Checkpoint CAS (Homelab Witness)**: A witness stores only the latest checkpoint per log origin, but MUST verify `old` and persist the new checkpoint atomically before returning `200 OK`. On our homelab node (or a Cloudflare Durable Object), a single-writer SQLite `BEGIN IMMEDIATE` transaction checking `WHERE origin = ? AND size = ?` prevents concurrent `N` vs. `N+K` rollback races.
- **CDN-Friendly Monitoring (`GET <monitoring prefix>/<origin hash>/checkpoint`)**: Keyed by lowercase hex SHA-256 of the origin string, witnesses MAY cache/delay monitor updates up to 1 hour, letting monitors audit witness views independently of the R2 log publisher.

### 3. Declarative Trust Quorums (`c2sp.org/tlog-policy`, Dec 4, 2026)

Instead of hardcoding public keys inside Nix wrapper scripts, clients consume a line-based **`c2sp.org/tlog-policy`** file specifying ([C2SP `tlog-policy`](https://c2sp.org/tlog-policy)):

- `log <vkey> [<url>]`: Authorized log identity (`vkey` key name MUST match the checkpoint origin line).
- `witness <name> <vkey> [<url>]`: Named witnesses (e.g., our homelab witness + 2–3 independent public omniwitnesses).
- `group <name> <threshold> <member>...` and `quorum <name>`: E.g., a 2-of-3 quorum requiring our homelab witness _plus_ at least one external public witness before a Nix closure or `Launchpad` artifact is accepted.

## Comparison: Plain Nix `.narinfo` vs. C2SP `tlog-tiles` + Witness Quorum

| Property                              | Standard Nix Cache (`.narinfo` Ed25519) | C2SP `tlog-tiles` + `tlog-witness` v1.1 on R2                             | Trade-off                                                             |
| :------------------------------------ | :-------------------------------------- | :------------------------------------------------------------------------ | :-------------------------------------------------------------------- |
| **Compromised Signing Key Detection** | None (targeted split-view undetectable) | Detected via global witness quorum + independent monitors                 | Adds ~100–300 ms witness RTT at publish time                          |
| **Read-Path Infrastructure**          | Static R2 + Cloudflare CDN              | Static R2 (`8,192`-byte tiles + `/checkpoint`) + CDN                      | Zero extra read-path servers or DB load                               |
| **Offline Client Verification**       | Public key only                         | Inclusion proof + `k-of-n` cosigned checkpoint + `tlog-policy`            | Proof bundle adds ~1–4 KB per artifact (or ~6–10 KB with `ML-DSA-44`) |
| **Post-Quantum Readiness**            | Ed25519 only                            | `ML-DSA-44` witness cosignatures ready now; PQ v2 leaf in `C2SP/C2SP#244` | Larger signature sizes (~2.4 KB per `ML-DSA-44` sig)                  |
| **Log Pruning / Retention**           | N/A                                     | Supported via `minimum index` without altering Merkle roots               | Old entries can be pruned while keeping proofs valid                  |

## Failure Modes, Edge Cases & Cross-Platform / Wasm / Android Implications

1. **Witness Rollback Race**: Any non-atomic read-modify-write on witness storage lets an attacker replay an older size `N` concurrently with `N+K` and obtain a split-view cosignature. Enforce strict serializable CAS (`SQLite BEGIN IMMEDIATE` or Cloudflare Durable Object single-threaded storage) on self-hosted witnesses.
2. **Stale Cache on `/checkpoint`**: Serving `/checkpoint` with an overly long CDN TTL causes newly published Nix closures to fail inclusion-proof verification until caches expire. Keep `/checkpoint` TTL short (`<= 30s`) or ship the cosigned checkpoint inline alongside the artifact proof bundle (`*.proof`).
3. **Witness Quorum Liveness**: If a hard `3-of-3` policy includes an unreachable public witness, CI publishes stall. Always configure `k-of-n` threshold groups (e.g., `2-of-4` or `1-of-1` homelab + `1-of-3` external) in `tlog-policy`.
4. **`C2SP/C2SP#244` Leaf-Format Churn**: Because Sigsum `v2.0.0` and Sigstore are actively converging on a shared post-quantum leaf format in `C2SP/C2SP#244` ([Transparency.dev Summit 2026](https://transparency.dev/summit2026/talks/sigsum/)), version our leaf schema explicitly (e.g., domain-separated `developing-today/nix-narinfo/v1`) so migrating to the final Sigsum v2 leaf format requires only a clean log rollover, not rewriting verifier plumbing.
5. **Cross-Platform, Wasm & Android Footprint**: Verifying a `tlog-tiles` inclusion proof + `signed-note` cosignatures needs only SHA-256, Ed25519, and `ML-DSA-44` (pure FIPS 204, zero ASN.1/X.509/gRPC). A `no_std`-friendly Rust verifier compiles cleanly to `wasm32-unknown-unknown` (for browser-side `ROC Arcade` cartridge provenance checks) and Android ARM64/NDK binaries with minimal binary bloat.

## Concrete Relevance to `Launchpad`, `Fleet`, `Super`, `id`, and `Roc`

- **Cloudflare Nix Binary Cache & `Launchpad`**: Append every CI-built `.narinfo` hash + `Launchpad` release manifest digest into a single R2 `tlog-tiles` log, cosigned by a homelab SQLite witness + public C2SP witnesses, and bundle the offline inclusion proof + cosigned checkpoint with release tarballs.
- **`Fleet` & `Super`**: Gate cluster rollouts and container/NixOS activation scripts on `c2sp.org/tlog-policy` verification so compromised CI credentials cannot silently push unlogged images to homelab or edge nodes.
- **`id` & `Roc`**: Use C2SP/Sigsum v2 for public software/binary/key-transparency artifacts while keeping local-first private device histories in `id`'s `iroh`/prefix-authenticated sync model (see [Parent Research](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)).

## Epistemic Separation

### Verified Facts

- `c2sp.org/tlog-witness` v1.1.0 (Oct 7, 2026) specifies `POST /add-checkpoint`, HTTP `409 Conflict` (`text/x.tlog.size`), `422`, atomic checkpoint persistence, optional `POST /sign-subtree` (`draft-ietf-plants-merkle-tree-certs-07`), `GET /<origin hash>/checkpoint` (up to 1-hour CDN delay), and recommends `ML-DSA-44` ([C2SP `tlog-witness`](https://c2sp.org/tlog-witness)).
- `c2sp.org/tlog-tiles` (Oct 7, 2026) defines immutable `8,192`-byte (256 SHA-256 hash) tiles at `<prefix>/tile/<L>/<N>[.p/<W>]` with 3-digit `x`-prefixed path segments ([C2SP `tlog-tiles`](https://c2sp.org/tlog-tiles)).
- `c2sp.org/tlog-policy` (Dec 4, 2026) defines the line-based `log`, `witness`, `group`, and `quorum` trust policy syntax ([C2SP `tlog-policy`](https://c2sp.org/tlog-policy)).
- `c2sp.org/httpsig-pq` (Oct 21, 2026) specifies pure FIPS 204 `ML-DSA-44` (32-octet seed, 1,312-octet public key) ([C2SP `httpsig-pq`](https://c2sp.org/httpsig-pq)).
- Sigsum `v2.0.0` decomposes into C2SP specs and collaborates with Sigstore on a post-quantum leaf format in `C2SP/C2SP#244` ([Transparency.dev Summit 2026](https://transparency.dev/summit2026/talks/sigsum/)).

### Vendor / Project Claims

- C2SP and Sigsum authors position static `tlog-tiles` + synchronous `tlog-witness` as dramatically cheaper and simpler to operate at CDN scale than monolithic Trillian-backed logs ([Witness Prior-Art Comparison](https://witnesses.now/prior-art/comparison/)).

### Speculation & Open Questions

- Final merge timeline for `C2SP/C2SP#244` (unified Sigsum v2 / Sigstore post-quantum leaf format) remains open; monitor upstream before locking public multi-org verifier schemas.
- Onboarding a personal Cloudflare R2 Nix binary cache log into public omniwitness pools requires confirming each pool's current origin-admission policy and rate limits.

## Primary Citations

- [C2SP — Transparency Log Witness Protocol (`tlog-witness` v1.1.0, Oct 7, 2026)](https://c2sp.org/tlog-witness)
- [C2SP — Tiled Transparency Logs (`tlog-tiles`, Oct 7, 2026)](https://c2sp.org/tlog-tiles)
- [C2SP — Transparency Log Trust Policy (`tlog-policy`, Dec 4, 2026)](https://c2sp.org/tlog-policy)
- [C2SP — Post-Quantum Algorithms for HTTP Message Signatures (`httpsig-pq`, Oct 21, 2026)](https://c2sp.org/httpsig-pq)
- [Transparency.dev Summit 2026 — The diff between `sigsum/v1` and `sigsum/v2`?](https://transparency.dev/summit2026/talks/sigsum/)
- [Witness Prior-Art Comparison (C2SP / Sigsum / Static CT)](https://witnesses.now/prior-art/comparison/)
