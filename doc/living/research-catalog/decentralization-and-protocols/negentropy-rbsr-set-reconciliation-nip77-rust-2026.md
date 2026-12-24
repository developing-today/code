# Negentropy & NIP-77 (2025–2026): 1D Range-Based Set Reconciliation for Decentralized Relays, Local-First Sync, and Bandwidth-Optimal Diffs

- **Status**: `r2` (Deep Research)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Negentropy 1D vs. Willow 3D Range-Based Set Reconciliation (Starter)](./negentropy-1d-vs-willow-3d-rbsr-sync-starter.md)
  - [Willow Protocol & Meadowcap Final Spec (3D RBSR, `lcmux`, Willow'25)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)

## 1. Executive Summary & Scope

**Negentropy** (originally created by Doug Hoyte alongside the `strfry` relay and standardized in the Nostr ecosystem as **NIP-77**) is a lightweight, binary **1D Range-Based Set Reconciliation (RBSR)** protocol that lets two peers synchronize large sets of `(timestamp, 32-byte ID)` records with near-optimal bandwidth and **zero persistent server-side sync cursors**. Across 2025–2026, NIP-77 negentropy reconciliation became a core sync primitive across modern decentralized relays and local-first tools (e.g., `strfry`, `nostream`, and `amethyst`'s embedded `amy serve` full-set `NEG-OPEN` index), providing a simpler, 1D counterpart to Willow's 3D range-based set reconciliation.

## 2. Architecture & Design Mechanics

- **Canonical 1D Ordering**: Every item in the dataset is represented as a `(timestamp: u64, id: [u8; 32])` tuple sorted lexicographically by `(timestamp, id)`. Because both peers share this total order, any contiguous range `[lower_bound, upper_bound)` defines an identical mathematical slice of the set on both sides.
- **Homomorphic Range Fingerprints**: For any range, a peer computes a compact 16-byte fingerprint by summing the 32-byte item IDs modulo $2^{256}$ (an associative, commutative monoid that supports precomputed B-tree/segment-tree prefix sums), appending the item count, and hashing with SHA-256 (truncated to 16 bytes).
- **Interactive Bisection (`NEG-OPEN` / `NEG-MSG` / `NEG-CLOSE`)**:
  1. The initiator sends a `NEG-OPEN` frame containing a filter and initial range fingerprints (or full ID lists for tiny ranges).
  2. The responder compares each incoming range fingerprint against its local store: matching ranges are skipped (`Skip` mode); tiny differing ranges return raw `IdList`s; larger differing ranges are split into sub-ranges (`Fingerprint` mode, typically branching factor 16) and returned in `NEG-MSG`.
  3. Within $O(\log n)$ round-trips (typically 2–4 RTTs even for millions of records) and $O(d \log n)$ bytes transferred for $d$ differing items, both peers know the exact symmetric difference (`have` vs. `need`) without ever transferring the full set.
- **Stateless Sync Semantics**: Unlike cursor-based replication (`since_seq`), Negentropy requires no shared monotonic log sequence numbers, survives arbitrary peer churn or offline edits, and handles out-of-order historical backfills cleanly.

## 3. History & 2025–2026 Evolution

- **2023–2024**: Doug Hoyte published the Negentropy V1 binary protocol and reference C++/JS implementations, integrated into `strfry` and proposed as **NIP-77** for Nostr relay-to-relay and client-to-relay sync.
- **2025–2026 Ecosystem Expansion**:
  - Relay implementations such as [`nostream`](https://nostream.dev/changelog/) added native NIP-77 negentropy set-reconciliation cores backed by sorted event-ID queries.
  - Client/CLI tools like [`amethyst`](https://nostr.com/nprofile1qqs24yz8xftq8kkdf7q5yzf4v7tn2ek78v0zp2y427mj3sa7f34ggjcpzamhxue69uhhv6t5daezumn0wd68yvfwvdhk6tcppemhxue69uhkummn9ekx7mp0qyg8wumn8ghj7mn0wd68ytnddakj703s8dt) (May 2026) shipped embedded `amy serve` relays serving full-set `NEG-OPEN` requests directly from live indexes for streaming mirror sync.
  - Active `strfry` and Nostr relay maintenance in 2026 focused on negentropy request lifetimes, memory bounds, and frame-size limits to prevent DoS from maliciously crafted deep bisections.

## 4. Design Trade-Offs & Failure Modes

| Dimension                         | Strength                                                                                   | Trade-Off / Failure Mode                                                                                                                               |
| :-------------------------------- | :----------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Bandwidth vs. RTTs**            | Transfers only $O(d \log n)$ bytes; dramatically beats full-ID-list exchange on large sets | Requires 2–4+ interactive round-trips per sync; high-RTT links (satellite/mesh) feel the extra RTTs unless frame limits are tuned                      |
| **1D Sort Key (`timestamp, id`)** | Trivial to index with a single B-tree or SQLite composite index; fast prefix-sum caching   | Cannot natively slice across orthogonal dimensions (e.g., `namespace × path × time`) like **Willow 3D RBSR** without running separate filtered queries |
| **Unindexed Query Cost**          | Instant on pre-indexed full sets or pre-aggregated B-trees                                 | Running ad-hoc filtered `NEG-OPEN` queries over millions of rows without matching covering indexes causes CPU/I/O spikes on relays                     |
| **Malicious Split / Memory DoS**  | Protocol supports explicit `frameSizeLimit`                                                | Unbounded concurrent `NEG-OPEN` sessions holding live snapshots can exhaust relay RAM; requires strict request lifetimes and frame caps                |
| **Sync Scope**                    | Identifies missing IDs with zero false positives                                           | Does not itself transfer payloads, enforce authorization, or resolve CRDT conflicts—must be paired with a blob/event fetch + auth layer                |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - NIP-77 Negentropy reconciliation (`NEG-OPEN` / sorted event-ID cores) is deployed in 2026 across `nostream` ([nostream Changelog](https://nostream.dev/changelog/)), `amethyst` (`amy serve`, May 2026, [Amethyst release note](https://nostr.com/nprofile1qqs24yz8xftq8kkdf7q5yzf4v7tn2ek78v0zp2y427mj3sa7f34ggjcpzamhxue69uhhv6t5daezumn0wd68yvfwvdhk6tcppemhxue69uhkummn9ekx7mp0qyg8wumn8ghj7mn0wd68ytnddakj703s8dt)), and `strfry` ([Nostr Compass](https://podcast.nostrcompass.org/rss.xml)).
- **Theoretical / Asymptotic Properties**:
  - Communication complexity $O(d \log n)$ and 16-byte truncated SHA-256 fingerprint collision bounds follow directly from the Negentropy V1 RBSR construction; exact wall-clock sync latency depends on local storage indexing (in-memory B-tree vs. SQLite vs. LMDB).
- **Speculation / Open Questions**:
  - Whether Negentropy will standardize a BLAKE3 fingerprint variant or remain pinned to SHA-256 for NIP-77 backward compatibility.

## 6. Cross-Platform, Wasm & Android Implications

- **Zero-Dependency Portability**: Because Negentropy is pure integer arithmetic + SHA-256 over byte slices, Rust implementations compile cleanly to `wasm32-unknown-unknown` (Cloudflare Workers / browser), Android (JNI/`UniFFI`), and native Linux/macOS with negligible binary overhead.
- **Offline-First Mobile Advantage**: On mobile/Android clients reconnecting after days offline, Negentropy avoids re-downloading entire metadata catalogs while recovering cleanly from missed push notifications.

## 7. Relevance to `developing-today/code` (`id`, `Fleet`, Cloudflare)

- **Lightweight Blob/Document Catalog Sync for `id`**: When `id` peers or `id-hosted` Cloudflare Workers need to reconcile a flat set of `(updated_at, blake3_hash)` document/blob manifests without maintaining per-peer watermarks, a 1D Negentropy-style RBSR loop over SQLite/DO SQLite is far simpler to implement than full Willow 3D RBSR while giving the same $O(d \log n)$ bandwidth efficiency.
- **When to Step Up to Willow 3D RBSR**: Use Negentropy for flat timestamped sets (`(ts, id)`); step up to Willow (`b036`) when you need multi-dimensional `(subspace, path_prefix, timestamp)` partial sync with capability-scoped slices.

## 8. Primary Citations

1. [nostream Changelog — NIP-77 Negentropy Set-Reconciliation Core](https://nostream.dev/changelog/)
2. [Amethyst `amy serve` — Full-Set Negentropy `NEG-OPEN` Live Index (May 2026)](https://nostr.com/nprofile1qqs24yz8xftq8kkdf7q5yzf4v7tn2ek78v0zp2y427mj3sa7f34ggjcpzamhxue69uhhv6t5daezumn0wd68yvfwvdhk6tcppemhxue69uhkummn9ekx7mp0qyg8wumn8ghj7mn0wd68ytnddakj703s8dt)
3. [Nostr Compass — `strfry` & Negentropy Request Lifetimes](https://podcast.nostrcompass.org/rss.xml)
