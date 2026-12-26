# Sigsum v2, C2SP `tlog-witness` v1.1 (`ML-DSA-44`), and `tlog-tiles` vs. Reed (Late 2026)

- **Slug**: `sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [C2SP `tlog-witness` & Sigsum v2 for Cloudflare/Nix Binary Cache (Starter)](./c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter.md)
  - [Automerge `maskAuthor`, `automerge-repo v3.0`, & Subduction/Sedimentree (Late 2026)](./automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md)
  - [HTTP/3 MASQUE, Cloudflare Privacy Proxy, Mesh & Envoy Hardening (Late 2026 Refresh)](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)
  - [STATUS-lane2-b063](../STATUS-lane2-b063.md)

## Executive Summary

By Q4 2026, public transparency-log infrastructure has converged around composable **C2SP.org** specifications rather than monolithic log protocols. At the Transparency.dev Summit 2026 (Sep 29 – Oct 1, 2026), Rasmus Dahlberg outlined how **Sigsum `v2.0.0`** decomposes its 2023 v1 protocol into `c2sp.org/tlog-witness`, `tlog-cosignature`, `tlog-tiles`, `tlog-proof`, and `https-bastion`, while collaborating with Sigstore (`C2SP/C2SP#244`) on a shared v2 leaf format with post-quantum resistance and domain-separated signing contexts ([Transparency.dev Summit 2026: Sigsum v1 vs v2](https://transparency.dev/summit2026/talks/sigsum/)).

Crucially, **`c2sp.org/tlog-witness` v1.1.0** (released Oct 7, 2026) standardizes synchronous HTTP witness cosigning, **recommends `ML-DSA-44`** for witness cosignatures, adds optional `POST /sign-subtree` support aligned with IETF Merkle Tree Certificates (`draft-ietf-plants-merkle-tree-certs-07`), and defines a CDN-friendly monitor retrieval endpoint ([C2SP `tlog-witness` v1.1.0](https://c2sp.org/tlog-witness)). Paired with immutable 256-hash (`8,192`-byte) **`c2sp.org/tlog-tiles`** ([C2SP `tlog-tiles`](https://c2sp.org/tlog-tiles)), teams can serve verifiable transparency logs off static object storage and CDNs (such as Cloudflare R2 + Workers) while contrasting global witness quorums against local P2P prefix-authentication schemes like Reed.

## Architecture & Protocol Mechanics

### 1. `c2sp.org/tlog-witness` v1.1.0 (Oct 7, 2026)

- **Stateless-per-entry, latest-checkpoint-only witness**: For each configured log origin, a witness stores only the latest verified checkpoint (tree size + root hash). Authentication relies solely on validating the log's signature on the submitted checkpoint ([C2SP `tlog-witness` v1.1.0](https://c2sp.org/tlog-witness)).
- **`POST <submission prefix>/add-checkpoint`**:
  - Body: `old <size>`, up to 63 canonical RFC 4648 base64 consistency-proof hashes (RFC 6962 §2.1.2), blank line, and a `c2sp.org/signed-note` checkpoint.
  - Strict HTTP error semantics: `404` unknown origin, `403` missing/invalid trusted log signature, `400` `old > size`, `409 Conflict` (`Content-Type: text/x.tlog.size`, returning witness's current decimal size) on stale `old`, and `422 Unprocessable Entity` on invalid proof, bad empty-tree root, or mismatched root at equal size.
  - **Post-quantum recommendation**: On `200 OK`, returns one or more `—` (U+2014) note cosignature lines; the spec explicitly states **witnesses SHOULD use `ML-DSA-44`** ([C2SP `tlog-witness` v1.1.0](https://c2sp.org/tlog-witness)).
  - **Atomicity requirement**: Witnesses MUST check `old` against stored size and persist the updated checkpoint atomically before responding; otherwise concurrent requests (`N` vs `N+K`) can race and roll back `K` leaves.
- **Optional `POST <submission prefix>/sign-subtree`**: Accepts `subtree <start> <end>`, subtree hash, up to 63 consistency proof lines, and a witness-signed reference checkpoint, verified per `draft-ietf-plants-merkle-tree-certs-07` §4.1 and §4.4, returning an untimestamped base64 subtree cosignature ([C2SP `tlog-witness` v1.1.0](https://c2sp.org/tlog-witness)).
- **Monitor retrieval (`GET <monitoring prefix>/<origin hash>/checkpoint`)**: Keyed by lowercase hex SHA-256 of the origin string; witnesses MAY delay updates up to 1 hour, allowing the monitoring prefix to sit behind a CDN ([C2SP `tlog-witness` v1.1.0](https://c2sp.org/tlog-witness)).

### 2. `c2sp.org/tlog-tiles` (Oct 7, 2026)

- **Immutable static tile layout**: Uses SHA-256. Checkpoints live at `<prefix>/checkpoint` (`text/plain; charset=utf-8`, short cache). Merkle tiles live at `<prefix>/tile/<L>/<N>[.p/<W>]` (`application/octet-stream`, long-lived immutable cache), with `<L>` in `0..63` and `<N>` split into 3-digit `x`-prefixed path segments (`1234067` -> `x001/x234/067`) for filesystem/object-store friendliness ([C2SP `tlog-tiles`](https://c2sp.org/tlog-tiles)).
- **Tile geometry**: Full tiles are exactly **256 hashes (`8,192` bytes)** covering a subtree of height 8 (`n * 256**(l+1)` to `(n + 1) * 256**(l+1)`). Rightmost partial tiles use `.p/<W>` (`1..255` hashes) and MUST NOT be hashed upward. Pruning is supported via a `minimum index` without altering entry indices or Merkle roots ([C2SP `tlog-tiles`](https://c2sp.org/tlog-tiles)).

### 3. Sigsum `v2.0.0` vs. Reed Prefix-Authentication

| Dimension                 | Sigsum v2 + C2SP Witness Quorum                                                                  | Reed Prefix-Authentication (`lane2-b062`)                                       |
| ------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| **Split-view defense**    | Independent external HTTP witnesses (`tlog-witness`) + CDN monitor endpoints                     | Local/P2P prefix-authenticated Merkle commitments without global witness quorum |
| **Hash / Signature**      | SHA-256 (`tlog-tiles`), `ML-DSA-44` recommended for witness cosignatures; PQ v2 leaf in progress | Arbitrary/BLAKE3-compatible prefix trees for local-first streams                |
| **Offline verification**  | Self-contained inclusion proof + threshold witness cosignatures                                  | Incremental prefix proofs verified directly against peer state                  |
| **Serving model**         | Static immutable 8 KiB tiles on CDN/object storage + small witness state                         | Peer-to-peer / embedded log sync                                                |
| **Best fit in our stack** | Public release/Nix binary cache & artifact signing (`Launchpad`, `Fleet`, Cloudflare R2)         | Local-first audit logs & P2P device state (`id`, Iroh/Willow)                   |

## Failure Modes & Design Trade-Offs

1. **Witness rollback race**: Non-atomic compare-and-swap on witness state allows a slower request of size `N` to overwrite `N+K` and issue a rollback cosignature; witnesses must serialize per-origin writes in SQLite/Postgres/Durable Object transactions ([C2SP `tlog-witness` v1.1.0](https://c2sp.org/tlog-witness)).
2. **Monitor partitioning**: If clients accept a weaker witness threshold than monitors observe, a split-view log can hide entries from monitors. `tlog-witness` mitigates this via `GET /<origin hash>/checkpoint` so monitors poll witnesses directly rather than trusting the log alone.
3. **PQ transition & leaf interop**: While `tlog-witness` v1.1 already recommends `ML-DSA-44`, the joint Sigsum+Sigstore v2 leaf format (`C2SP/C2SP#244`) is still work-in-progress as of Oct 2026 ([Transparency.dev Summit 2026: Sigsum v1 vs v2](https://transparency.dev/summit2026/talks/sigsum/)).
4. **Evidence vs. speculation**: All protocol endpoints, status codes, tile sizes (`8,192` bytes), and `ML-DSA-44` recommendations are verified directly from C2SP v1.1.0 and Transparency.dev Summit 2026 primary sources. Final `sigsum/v2.0.0` GA dates and Sigstore leaf convergence timelines remain unconfirmed until `C2SP/C2SP#244` merges.

## Cross-Platform, Wasm & Android Implications

- **Tiny verifier footprint**: Verifying a `tlog-tiles` inclusion proof + `signed-note` cosignatures requires only SHA-256 and Ed25519 / `ML-DSA-44` verification—easily compiled to Wasm (`no_std` Rust) or embedded in Android/Roc clients without pulling in gRPC or heavy ASN.1 X.509 stacks.
- **CDN/Edge friendly**: `8,192`-byte immutable tiles and 1-hour-cacheable monitor checkpoints fit Cloudflare R2 + Workers with near-zero origin load.

## Concrete Relevance to Our Projects

- **Cloudflare Nix Binary Cache & `Launchpad`**: Publishing Nix `.narinfo` / release digests into a static `tlog-tiles` log on R2, cosigned by C2SP witnesses (including a self-hosted homelab witness + public omniwitness), gives tamper-evident, offline-verifiable build provenance without running a heavy Trillian cluster.
- **`Fleet` & `Super`**: Operator-signed deployment manifests and image digests can require `k-of-n` witness cosignatures before fleet rollouts proceed.
- **`id`**: Pair Sigsum v2/C2SP for public binary/key-transparency releases with Reed/Keyline for private local-first device histories.

## Citations

- [C2SP Transparency Log Witness Protocol (`tlog-witness` v1.1.0, Oct 7, 2026)](https://c2sp.org/tlog-witness)
- [C2SP Tiled Transparency Logs (`tlog-tiles`, Oct 7, 2026)](https://c2sp.org/tlog-tiles)
- [Transparency.dev Summit 2026 — The diff between sigsum/v1 and sigsum/v2? (Rasmus Dahlberg)](https://transparency.dev/summit2026/talks/sigsum/)
- [Transparency.dev Summit 2026 Schedule (Sep 29 – Oct 1, 2026)](https://transparency.dev/summit2026/schedule/)
- [Witness Prior-Art Comparison (C2SP / Sigsum / Static CT, checked Nov 21, 2026)](https://witnesses.now/prior-art/comparison/)
