# Namespace Storms, Negative/Stale Caching & Linux FD/Runtime Ceilings Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md` — §1.4 (Cliff 4 — Namespace Resolution & Hot-Name Storms) and §1.5 (Cliff 5 — World Runtime, Memory & File-Descriptor Ceilings)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced protocol/OS limits and concrete ID design annotations (`H4`–`H6`).

## 1. Self-Certifying Namespaces & Cache-Storm Defenses (`Pkarr`, `BEP 44`, `RFC 2308`, `RFC 8767`)

Track H §1.4 models three namespace failure modes: synchronized TTL expiry herds (`10,000 res/s`), random-name negative-lookup DoS (`10,000 res/s`), and upstream registry blackholes. Primary protocol specs ground each mitigation directly:

- **[Pkarr](https://pkarr.org/)** & **[BitTorrent BEP 44 (Storing arbitrary data in the DHT)](https://www.bittorrent.org/beps/bep_0044.html)**: Publish Ed25519-signed DNS packets (<= 1,000 bytes, monotonic sequence number `seq`) into the Mainline DHT. Because BEP 44 relies on multi-hop UDP Kademlia routing and small K-buckets, hitting the DHT synchronously on every client lookup under a viral hot-name herd will drop packets; BEP 44 / Pkarr works best as a **low-frequency root/relay pointer** paired with signed immutable resolution snapshots served via CDN / `iroh-blobs` and jittered refresh.
- **[RFC 2308 — Negative Caching of DNS Queries](https://datatracker.ietf.org/doc/html/rfc2308)**: Establishes mandatory bounded negative caching (`NXDOMAIN` / `NODATA` TTLs derived from SOA minimum) so repeated lookups for nonexistent names cannot bypass caches and amplify onto authoritative stores.
- **[RFC 8767 — Serving Stale Data to Improve DNS Resiliency](https://datatracker.ietf.org/doc/html/rfc8767)**: Formalizes serving expired cached records when authoritative upstreams are unreachable while refreshing asynchronously—directly reinforcing Track H §1.4's local petname cache continuity rule (preserving `#1240` local-first availability during upstream blackholes, with an explicit stale-cache freshness badge in UI).

## 2. Linux Event Loops & File-Descriptor Ceilings (`epoll`, `io_uring`, `getrlimit`)

Track H §1.5 shows that `1,000` active durable worlds (`FileJournal` FDs) plus `3,200` HTTP/WebSocket/SSH/Telnet sessions require `>= 4,200` open file descriptors—exceeding typical default Linux soft limits (`ulimit -n = 1,024`) by more than `4×`, while Wasmtime's default on-demand allocator reserves `4–8 GiB` VA and `2–4` VMAs per instance.

- **[`getrlimit(2)` / `RLIMIT_NOFILE`](https://man7.org/linux/man-pages/man2/getrlimit.2.html)**: Controls the per-process maximum file descriptor number (`rlim_cur` soft limit vs. `rlim_max` hard limit). Services that fail to check or raise `RLIMIT_NOFILE` at startup suffer abrupt `EMFILE` accept/open failures under moderate session bursts—and because `iroh` QUIC multiplexes streams over a single UDP socket, shifting transport traffic onto QUIC cuts socket FD pressure dramatically compared to 1-FD-per-client TCP.
- **[`epoll(7)`](https://man7.org/linux/man-pages/man7/epoll.7.html)** and **[`io_uring(7)`](https://man7.org/linux/man-pages/man7/io_uring.7.html)**: `epoll` scales $O(1)$ per ready socket FD (backing `tokio`) without `select(2)`'s 1,024-FD `FD_SETSIZE` cap, while `io_uring` amortizes syscall overhead for high-rate disk/network I/O via shared submission/completion rings—useful when Shape 3–4 hosts batch journal appends and blob reads across hundreds of active worlds.

## 3. Concrete ID Design Annotations (`H4`–`H6`)

- **H4 — Adopt `RFC 8767` stale-while-unreachable + `RFC 2308` fixed-cap negative LRU in the namespace resolver**: Combine deterministic ±20% jittered refresh, hub singleflight coalescing, a hard-capped (`<= 16 MiB`) negative-lookup LRU, and local petname serve-stale with an explicit UI freshness indicator so upstream outages never block `"enter <petname>"`.
- **H5 — Probe and warn on `RLIMIT_NOFILE` and `vm.max_map_count` at `id serve` startup**: Emit an actionable startup diagnostic whenever `RLIMIT_NOFILE < max_open_worlds + max_sessions + 512` (or when Wasmtime pooling is disabled on Shape 3–4 hosts), and close idle `FileJournal` FDs alongside Wasmtime slot hibernation so open FD count tracks _active_ writers rather than _all_ historical worlds.
- **H6 — Keep Pkarr / BEP 44 DHT lookups strictly off the hot per-request path**: Use Pkarr/BEP 44 as an asynchronous background discovery/republish layer behind signed immutable resolution snapshots (`iroh-blobs` / R2+CDN), ensuring a viral 10,000-client spike hits cached static blobs rather than hammering a single DHT K-bucket.

## 4. Verified Primary Sources

- Pkarr (Public-Key Addressable Resource Records): <https://pkarr.org/>
- BitTorrent BEP 44 — Storing Arbitrary Data in the DHT: <https://www.bittorrent.org/beps/bep_0044.html>
- IETF RFC 2308 — Negative Caching of DNS Queries: <https://datatracker.ietf.org/doc/html/rfc2308>
- IETF RFC 8767 — Serving Stale Data to Improve DNS Resiliency: <https://datatracker.ietf.org/doc/html/rfc8767>
- Linux `getrlimit(2)` Manual Page (`RLIMIT_NOFILE`): <https://man7.org/linux/man-pages/man2/getrlimit.2.html>
- Linux `epoll(7)` Manual Page: <https://man7.org/linux/man-pages/man7/epoll.7.html>
- Linux `io_uring(7)` Manual Page: <https://man7.org/linux/man-pages/man7/io_uring.7.html>
