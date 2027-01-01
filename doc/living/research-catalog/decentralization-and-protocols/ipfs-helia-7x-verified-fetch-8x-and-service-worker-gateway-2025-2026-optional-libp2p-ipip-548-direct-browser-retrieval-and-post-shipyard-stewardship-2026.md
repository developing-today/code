# IPFS Helia (`7.x`), `@helia/verified-fetch` (`8.x`), and `service-worker-gateway` (`v3.5.2`, 2025–Dec 2026): Optional `libp2p`, IPIP-548 `Ipfs-Uri`, Direct Browser Retrieval, and Post-Shipyard Stewardship

- **Tier**: `r2` (Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2, Batch 193)
- **Date**: `2026-12-30`
- **Tracking**: `Refs #20785`
- **Related Catalog Entries**:
  - [IPFS Kubo (`v0.39.0`–`v0.43.1`, 2025–2026): Optimistic Provide, IPIP-0499, Service Worker Gateways, and Post-Shipyard Stewardship](./ipfs-kubo-039-to-0431-2025-2026-optimistic-provide-ipip-0499-service-worker-gateways-and-post-shipyard-stewardship-2026.md)
  - [Starter: IPFS Kubo Optimistic Provide and Service Worker Gateways vs. `iroh-blobs`](./starter-ipfs-kubo-optimistic-provide-and-service-worker-gateways-vs-iroh-blobs-2026.md)
  - [DASL STAR Streaming Archives vs. CARv1 and Bao-Tree Verified Streaming](./dasl-star-streaming-archives-vs-carv1-and-bao-tree-verified-streaming-for-id-and-cloudflare-r2-2026.md)
  - [DASL MASL Stabilising (Nov 2026): Self-Certified Web Bundles vs. WebXDC](./dasl-masl-stabilising-nov-2026-self-certified-web-bundles-http-headers-and-car-vs-webxdc-for-id-and-roc-arcade-2026.md)
  - [Iroh `0.90`–`1.0` Roadmap & Browser/Wasm Milestones](./iroh-090-canary-and-10-roadmap-2025-2026-protocol-decoupling-irpc-rewritten-iroh-blobs-and-browser-wasm-milestones-2026.md)
  - [Iroh Modular Stack (`gossip 0.10.3`, `blobs 0.10.5`, `blake3 1.8.9`) Production Gate](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md)
  - [`rust-libp2p` `0.55`–`0.57` Modular Swarm, Wasm Transports, and Iroh Tradeoffs](./rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md)
  - [`wtransport` `0.6`–`0.7.2` Browser-to-Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
  - [`moq-dev/web-transport` Workspace (`web-transport-iroh`, `noq`, `qmux`)](./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md)
  - [BLAKE3 `1.8.0`–`1.8.9` and `bao-tree` Verified Streaming](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)

## Executive Summary

Between **June and December 2026**, the JavaScript/TypeScript IPFS client stack—**Helia (`7.x`)**, **`@helia/verified-fetch` (`8.x`)**, and **`ipfs/service-worker-gateway` (`v3.5.2`, deployed at `inbrowser.link`)**—crossed two structural inflection points:

1. **Decoupling `libp2p` & Ending Sponsored Public Gateways**: **Helia `7.0.0`** (June 29, 2026) made `libp2p` completely optional—shipping a native WebCrypto RSA/Ed25519 keychain so pure-HTTP verified clients no longer pull heavyweight `js-libp2p` dependencies—and removed Ethereum's `secp256k1` from default builds ([Helia 6->7 Upgrade Guide](https://github.com/ipfs/helia/wiki/Upgrade-guide-from-Helia-6.0.0-to-Helia-7.0.0/d6b9a3ea85a6993c362922e716f4d5dea7804ca1)). In August–November 2026, the IPFS Project redirected **100% of in-browser traffic** from `ipfs.io` and `dweb.link` (~250M requests/day historically) to the Service Worker Gateway at `inbrowser.link`, and in `service-worker-gateway` **PR `#1229` (`v3.5.2`, Nov 2026)** **removed the retired public trustless gateway fallback entirely** ([Beyond Sponsored Gateways](https://blog.ipfs.tech/2026-08-beyond-sponsored-gateways/); [New Stewards](https://blog.ipfs.tech/2026-10-new-stewards-public-network-services/); [service-worker-gateway README](https://github.com/ipfs/service-worker-gateway)). Browsers now verify CIDs locally via **direct provider connections** (WebTransport, WebRTC, or provider-exposed HTTPS trustless gateways); content with no browser-reachable provider simply fails to load.
2. **Post-Shipyard Maintainership & Supply-Chain Realities**: After Interplanetary Shipyard wound down Protocol Labs-funded IPFS work on **September 30, 2026**, `ipfs/helia` `main` paused for over two months (`helia@7.1.16` on Sep 29) and CI broke when `lts/*` rolled to **Node.js 26** (which dropped `--experimental-transform-types`, breaking `protons`-generated TypeScript enums/namespaces). Community-led release planning in **Discussion `#1167`** (Dec 5, 2026) audited all 19 monorepo packages and exposed a steep upstream bus-factor concentration (**74 dependency edges** across 22 personal `@achingbrain` packages), after which **`@tabcat`** resumed signed releases on **December 20–22, 2026** (`@helia/interface@7.1.3`, `@helia/trustless-gateway-client@1.0.10`, `@helia/libp2p@2.2.1`, `@helia/ipns@10.2.5`), while **`@nymd` and `@byo`** assumed stewardship of `service-worker-gateway` for the IPFS Foundation ([Helia Discussion #1167](https://github.com/ipfs/helia/discussions/1167); [Helia Releases](https://github.com/ipfs/helia/releases); [service-worker-gateway](https://github.com/ipfs/service-worker-gateway)).

**Bottom line for `developing-today/code`**: Do **not** adopt Helia/js-libp2p as the primary transport for `id` or `fleet` (where Rust `iroh-blobs` + BLAKE3 Bao + `noq` QUIC avoid JS/Node supply-chain sprawl and Amino DHT churn). **Do** reuse Helia's architectural pattern—specifically `@helia/verified-fetch`'s **Service Worker trustless verification**, **IPIP-548 `Ipfs-Uri`**, and **sub-origin isolation**—for zero-trust browser loading of content-addressed bundles from Cloudflare R2 (`Launchpad`, `ROC Arcade`, and static Nix/web artifacts).

---

## 1. Architecture & Evolution (`2025`–`Dec 2026`)

### 1.1 Helia 19-Package Monorepo & the `7.0.0` `libp2p` Split

Helia replaced the monolithic `js-ipfs` stack with a layered, acyclic **19-package TypeScript monorepo** where `@helia/interface` sits at the root (changes fan out to 16 packages) and every package shares `multiformats` (`14.0.5`) ([Helia Discussion #1167](https://github.com/ipfs/helia/discussions/1167)):

- **Core & Interface**: `@helia/interface` (`7.1.3`), `@helia/utils` (`3.0.9`), `helia` (`7.1.x`).
- **Routing & Block Brokers**: `@helia/delegated-routing-client` (`1.0.8`), `@helia/fallback-router` (`1.1.x`), `@helia/trustless-gateway-client` (`1.0.10`), `@helia/http` (`4.0.x`), `@helia/libp2p` (`2.2.1`), `@helia/bitswap` (`4.0.x`).
- **Data Codecs & Filesystems**: `@helia/unixfs` (`8.0.10`), `@helia/mfs` (`8.0.10`), `@helia/car` (`6.0.x`), `@helia/dag-cbor` (`6.0.x`), `@helia/dag-json` (`6.0.x`), `@helia/json` (`6.0.7`), `@helia/strings` (`6.0.7`).
- **Mutable Naming & Interop**: `@helia/ipns` (`10.2.5`), `@helia/dnslink` (`2.0.x`), `@helia/interop` (`12.1.15`).

**Key `6.x -> 7.0.0` architectural shift (June 29, 2026)** ([Helia 6->7 Upgrade Guide](https://github.com/ipfs/helia/wiki/Upgrade-guide-from-Helia-6.0.0-to-Helia-7.0.0/d6b9a3ea85a6993c362922e716f4d5dea7804ca1)):

- **`libp2p` is now optional**: Previously, even HTTP-only Helia nodes carried a minimal `libp2p` instance to satisfy API shapes and supply a keychain for IPNS. Helia `7.0.0` replaces that with a **WebCrypto-backed RSA/Ed25519 keychain** directly in Helia, letting browser apps run pure-HTTP trustless verification without bundling `js-libp2p`.
- **`@helia/http` refactored**: Switched from exporting a standalone `createHeliaHTTP()` factory to a configurator function that wires HTTP routers and trustless gateway block brokers onto a Helia node.
- **`secp256k1` dropped from defaults**: Because Ethereum PeerIds are unused by standard IPFS nodes, `secp256k1` is now loaded lazily at runtime via a `loadCrypto` callback rather than shipped in every browser bundle.
- **Session-scoped provider narrowing**: `createSession()` scopes multi-block DAG fetches to peers discovered for the root CID. In December 2026 (`#1186`, `@helia/utils@3.0.9` & `@helia/trustless-gateway-client@1.0.10`), Helia fixed session provider discovery to query using the **session root** rather than failing on child blocks ([Helia Releases](https://github.com/ipfs/helia/releases)).

### 1.2 `@helia/verified-fetch` (`v8.0.x`–`v8.1.3`)

`@helia/verified-fetch` exposes a standard Web Fetch-like API (`verifiedFetch('ipfs://...')` / `ipns://...`) backed by Helia's block brokers and IPLD codecs ([`@helia/verified-fetch` on npm](https://npmjs.com/package/@helia/verified-fetch); [`helia-verified-fetch` Releases](https://github.com/ipfs/helia-verified-fetch/releases)):

- **Retrieval cascade**:
  1. Discover content providers via HTTP Delegated Routing (`/routing/v1`, e.g., `delegated-ipfs.dev` backed by Someguy/IPNI).
  2. Fetch directly from browser-reachable providers via **Bitswap over WebTransport/WebSockets/WebRTC**, or via **HTTPS Trustless Gateways** returning verifiable `application/vnd.ipld.raw` blocks or `application/vnd.ipld.car` streams.
  3. Optional fallback to configured recursive trustless gateways (disabled by default in `service-worker-gateway` as of Nov 2026).
- **Plugin pipeline**: `VerifiedFetch` runs an ordered pipeline of `BasePlugin` subclasses implementing `canHandle(context: PluginContext): boolean`, enabling custom codec handling, content-type sniffing (`contentTypeParser`), or application-specific routing without forking the core library.
- **2026 protocol & browser hardening (`v8.0.4` -> `v8.1.3`)**:
  - **`v8.1.0` (Aug 27, 2026)**: Implements **IPIP-548 canonical `Ipfs-Uri` header** (superseding legacy `X-Ipfs-Path`).
  - **`v8.1.1` / `v8.1.2` (Sep 11 & Sep 22, 2026)**: Media-type detection falls back to filename extension and correctly sniffs content types for HTTP Range requests starting at byte 0.
  - **`v8.1.3` (Dec 10, 2026)**: Fixes Chrome `AbortSignal` timeout handling (`#395`) and updates `cborg`, `@ipld/*`, `quick-lru`, and `@libp2p/webrtc`.

### 1.3 `ipfs/service-worker-gateway` (`v3.5.2`, `inbrowser.link`)

`service-worker-gateway` embeds Helia + `@helia/verified-fetch` inside a browser Service Worker to turn any static file host (<10 MiB HTML+JS bundle, runnable on a Raspberry Pi or Cloudflare Pages) into a zero-trust IPFS gateway ([service-worker-gateway README](https://github.com/ipfs/service-worker-gateway)):

- **Subdomain-only Origin isolation**: Redirects `/ipfs/<cid>` and `/ipns/<name>` into `<cid>.ipfs.<host>` subdomains so every content root receives its own browser Origin, cookies, and storage sandbox.
- **Retirement of public fallback (`#1229`, Nov 2026)**: Removed the retired public trustless gateway fallback (`trustless-gateway.link`). Retrieval now strictly requires a browser-reachable provider (making **WebTransport** and NAT UPnP/port-forwarding mandatory for self-hosted publishers).
- **Operational hardening (`2026`)**: Shared installer HTML cache across subdomains (`#1220`), fix for cyclic reload loops caused by poisoned CDN caches (`#1156`), IIFE bundle output (`#1176`), restored BadBits abuse-list sync schedule (`#1218`), and `?ipfs-sw-unregister=true` escape hatch.

---

## 2. Standards, IPIPs & Conformance (`2025`–`2026`)

| Standard / Spec                           | Status (Dec 2026)                                                                      | Key Mechanics & Impact                                                                                                                                                                                                                                                                                                                        |
| :---------------------------------------- | :------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **IPIP-402** (Partial CARs / `dag-scope`) | Deployed across Kubo, Boxo, Rainbow, Helia                                             | Allows trustless HTTP gateways to stream scoped DAG slices (`dag-scope=entity` / `block` / `all`) as `application/vnd.ipld.car` instead of complex Graphsync ([IPFS Glossary](https://docs.ipfs.tech/concepts/glossary/)).                                                                                                                    |
| **IPIP-499** (Deterministic CIDs)         | Shipped Mar 2026 (Kubo `0.40+`)                                                        | Standardizes chunking/hashing defaults so identical files yield reproducible CIDs across Kubo, Helia, and Rust/Go tools ([IPFS Blog](https://blog.ipfs.tech/)).                                                                                                                                                                               |
| **IPIP-548** (`Ipfs-Uri` Header)          | Shipped Aug 2026 (`gateway-conformance v0.14.0`, Boxo, `@helia/verified-fetch v8.1.0`) | Replaces `X-Ipfs-Path` (which broke RFC 9110 §5.5 on non-ASCII UnixFS filenames) with canonical percent-encoded `Ipfs-Uri` (base32 CIDv1, base36 IPNS, lowercase FQDN DNSLink) ([Boxo CHANGELOG](https://github.com/ipfs/boxo/blob/main/CHANGELOG.md); [gateway-conformance Releases](https://github.com/ipfs/gateway-conformance/releases)). |
| **IPIP-550** (DAG-PB Field Order)         | Tested in `gateway-conformance v0.14.0`                                                | Enforces verbatim raw block responses and UnixFS/HAMT path resolution regardless of protobuf field ordering (`pbnode-field-orders.car`) ([gateway-conformance Releases](https://github.com/ipfs/gateway-conformance/releases)).                                                                                                               |
| **HTTP Routing V1 (`/routing/v1`)**       | Production (`delegated-ipfs.dev`, Someguy)                                             | Boxo tightened `stale-while-revalidate` to **10 min** (1 min for empty responses) while keeping 48h `stale-if-error` to match Amino DHT expiration—preventing browsers from receiving days-old expired relay addresses ([Boxo CHANGELOG](https://github.com/ipfs/boxo/blob/main/CHANGELOG.md)).                                               |
| **CAR Truncation Marker (`#1197`)**       | Shipped in Boxo 2026                                                                   | Appends `[Gateway Error: CAR stream truncated, response is incomplete]` on mid-stream failure so clients behind CDNs/reverse proxies never silently accept a truncated DAG ([Boxo CHANGELOG](https://github.com/ipfs/boxo/blob/main/CHANGELOG.md)).                                                                                           |

---

## 3. Failure Modes, Governance Risks & Supply-Chain Audit

### 3.1 Verified Operational Failure Modes

1. **Direct-Connectivity Cliff (`service-worker-gateway` `#1229`)**: With the public trustless gateway fallback retired in Nov 2026, any CID hosted exclusively behind symmetric NAT without AutoTLS/WebTransport, UPnP, or an HTTPS trustless gateway **fails to load** in `inbrowser.link` ([service-worker-gateway README](https://github.com/ipfs/service-worker-gateway)).
2. **Node.js 26 Type-Stripping Breakage**: Helia's CI turned red across all PRs when `lts/*` moved to **Node.js 26**, which removed `--experimental-transform-types`. `protons`-generated TypeScript `enum`/`namespace` constructs in `@helia/ipns` and `@helia/bitswap` fail to load in strip-only mode; CI currently pins Node 24 (`#1165`) while awaiting `aegir#1990` or erasable-syntax `protons` output ([Helia Discussion #1167](https://github.com/ipfs/helia/discussions/1167)).
3. **IPNS `uint64` Encoding Corruption (`protons-runtime < 8.0.2`)**: Prior to `protons-runtime@8.0.2` (tracked in Helia `#1164`), `uint64` values in `[2^31, 2^32)` encoded as garbage—directly affecting IPNS `sequence` and `ttl` fields ([Helia Discussion #1167](https://github.com/ipfs/helia/discussions/1167)).
4. **Heavyweight `helia/light` Entrypoint Regression**: Even after Helia `7.0.0` made `libp2p` optional, importing `createHeliaLight` from the top-level `helia` package still pulled `libp2p` and native WebRTC dependencies (`#1154`/`#1155`), keeping downstream users like `filecoin-pin` pinned on Helia `6.x` until a dedicated `helia/light` subpath export lands ([Helia Discussion #1167](https://github.com/ipfs/helia/discussions/1167)).
5. **Poisoned CDN Cache & Service Worker Reload Loops**: Hosting a Service Worker Gateway behind a CDN risks infinite reload cycles when stale installer HTML clashes with an active worker (`service-worker-gateway#1156`, fixed mid-2026).

### 3.2 Maintainership & Dependency Bus-Factor (Verified Dec 2026)

Discussion `#1167` mapped every runtime dependency of Helia's 19 packages to its upstream GitHub org ([Helia Discussion #1167](https://github.com/ipfs/helia/discussions/1167)):

| Upstream Org / Owner         | Packages Used | Dependency Edges | Dec 2026 Stewardship Reality                                                                                              |
| :--------------------------- | :-----------: | :--------------: | :------------------------------------------------------------------------------------------------------------------------ |
| **`achingbrain` (personal)** |      22       |      **74**      | `it-*`, `uint8arrays`, `progress-events`, `mortice`, `race-signal` — single-maintainer personal repos after Shipyard exit |
| **`libp2p`**                 |      27       |        60        | Active community/Foundation maintenance (`@tabcat`, `@seetadev`)                                                          |
| **`ipfs`**                   |      14       |        34        | `js-stores`, `js-ipfs-unixfs`, `protons`, `aegir` (`aegir` toolchain bottleneck)                                          |
| **`multiformats`**           |       8       |        34        | Managed by IPFS Foundation (`@rvagg`); shared by all 19 packages                                                          |
| **`ipld`**                   |       4       |        13        | Managed by IPFS Foundation (`@rvagg`)                                                                                     |
| **`ipshipyard`**             |       3       |        7         | `crypto`, `keychain`, `libp2p-auto-tls` — post-shutdown org ownership still being clarified                               |

**Fact vs. Vendor Claim vs. Speculation**:

- **Verified facts**: `100%` of in-browser `ipfs.io`/`dweb.link` traffic now redirects to `inbrowser.link` (Oct 14, 2026); `service-worker-gateway` retired its public trustless gateway fallback (`#1229`, Nov 2026); `@tabcat` resumed signed Helia releases on Dec 20–22, 2026; `74` dependency edges point to personal `@achingbrain` repos; Chrome shipped WebCrypto `Ed25519` in Aug 2025.
- **Vendor / Project claims**: IPFS Blog states Service Worker Gateway performance is "now on par with traditional gateways" ([Beyond Sponsored Gateways](https://blog.ipfs.tech/2026-08-beyond-sponsored-gateways/)). ProbeLab telemetry previously measured 150–250 ms TTFB on cache hits, but cold-start Service Worker installation + delegated routing + WebTransport handshake still incurs higher first-byte latency than a warm edge CDN.
- **Open risk / speculation**: Whether the IPFS Foundation transfers `ipshipyard/*` and `@achingbrain/it-*` packages into Foundation-owned orgs in 2027 remains unresolved; teams embedding Helia in production should vendor or pin lockfiles aggressively (Helia itself commits no lockfile).

---

## 4. Comparative Trade-Offs: Helia `7.x` vs. `iroh-blobs` vs. DASL/CAR vs. Plain HTTPS + SRI

| Dimension                    | Helia `7.x` + `@helia/verified-fetch` `8.x`                          | `iroh-blobs` `1.0` (BLAKE3 Bao)                                    | DASL (`CAR` / `STAR` / `MASL`)                        | Plain HTTPS + Subresource Integrity (SRI)        |
| :--------------------------- | :------------------------------------------------------------------- | :----------------------------------------------------------------- | :---------------------------------------------------- | :----------------------------------------------- |
| **Verification Granularity** | Block-level (256 KiB–1 MiB UnixFS/IPLD chunks via SHA-256 CIDs)      | **Byte-range verified streaming** (16 KiB BLAKE3 Bao outboard)     | Streaming CAR/STAR archive + MASL HTTP headers        | Whole-file hash only (no streaming verification) |
| **Browser Runtime**          | Native TS/JS + Service Worker (`inbrowser.link`), zero Wasm required | Wasm client + WebTransport/relay (maturing)                        | Minimal JS/Wasm verifier over plain HTTP/R2           | Native browser built-in (`integrity=`)           |
| **P2P Transport**            | Optional `js-libp2p` (WebTransport/WebRTC/WSS) or pure HTTP          | Native `noq` QUIC + QNT NAT traversal + relays                     | Transport-agnostic (HTTP/3, R2, S3, P2P)              | Centralized origin/CDN only                      |
| **Supply-Chain Footprint**   | High (19 monorepo pkgs + ~88 upstream pkgs across 7 orgs)            | Compact Rust crate graph (`iroh`, `bao-tree`, `blake3`)            | Minimal spec surface (small focused libs)             | Zero runtime dependencies                        |
| **Best Fit**                 | Interop with public IPFS CIDs / IPNS / DNSLink in browsers           | Private/team P2P sync, large binary streaming, native Rust/Android | Self-certified web bundles & R2/CDN verified archives | Static scripts/CSS on a single trusted origin    |

---

## 5. Cross-Platform, Wasm & Android Implications

- **Browsers**: Chrome's `Ed25519` WebCrypto support (Aug 2025) plus Helia `7.0.0`'s WebCrypto keychain eliminate heavy JS crypto polyfills for IPNS verification. Service Workers give true Origin isolation via wildcard subdomains (`*.ipfs.<domain>`), though mobile Safari/WebView Service Worker eviction limits long-lived Bitswap caches.
- **Android / Mobile**: Running `js-libp2p` inside an Android WebView suffers from Doze background throttling and WebRTC/WebTransport socket churn. For native Android (`id` mobile), Rust `iroh` via UniFFI (`iroh-ffi`) or a minimal Rust BLAKE3/CID verifier outperforms embedding a JS Helia node.
- **Edge / Cloudflare Workers**: Pure-HTTP Helia (`libp2p`-free) can verify small raw/CAR blocks in Workers, but its deep npm graph and Node-oriented tooling (`aegir`, `protons`) make a lightweight Rust/Wasm or DASL/BLAKE3 verifier far leaner for Cloudflare Workers and R2.

---

## 6. Concrete Relevance to `developing-today/code`

1. **`id` (Local-First Identity & Sync)**: Keep **`iroh-blobs` + BLAKE3 Bao** as the primary sync and verified-streaming layer. Do not pull `helia` or `js-libp2p` into `id`'s core dependency tree—Helia's post-Shipyard single-maintainer `it-*` dependency graph and Amino DHT churn are unnecessary liabilities when `id` already has direct QUIC/relay transport.
2. **`Launchpad` & `ROC Arcade` (Browser App & Cartridge Distribution)**: Adopt the **Service Worker Trustless Gateway pattern** (`inbrowser.link`) over **Cloudflare R2** using either **BLAKE3 Bao** or **DASL MASL/CAR** bundles:
   - Serve a tiny (<50 KiB) static Service Worker verifier on a wildcard subdomain (`*.app.<domain>`) to achieve strict per-bundle Origin isolation with zero backend proxy bandwidth.
   - Adopt **IPIP-548 (`Ipfs-Uri`)** and **Boxo's CAR truncation trailer** concepts as design inspiration if `Launchpad` exposes an HTTP content-addressed mirror for third-party IPFS interop.
3. **`Fleet` & `Super` (Backend / Nix Binary Cache)**: Never rely on public IPFS gateways (now rate-limited and redirected to browser SWs). If Nix NARs or Fleet artifacts ever bridge to IPFS, pair **Cloudflare R2** with a self-hosted trustless HTTP endpoint (or `Rainbow`/`Kubo`) rather than public DHT discovery.
4. **Roc & Zig Tooling**: Any future Roc/Zig content-addressed client that needs IPFS interop should implement **IPIP-402 partial CAR + IPIP-499 deterministic CIDs + IPIP-548 `Ipfs-Uri`** directly over HTTP/3 rather than binding to Node/Helia.

---

## 7. Recursive Discovery & Ready-to-File Issue Specs

_GitHub write access is unavailable in this automated run; ready-to-file issue specs are recorded below for transcription._

### Newly Queued Related Items (Lane 2)

- **`ipfs/rainbow` & `ipfs/someguy` (`2025`–`2026`)**: Dedicated Go HTTP gateway (`Rainbow`) and caching/probing delegated routing server (`Someguy`) replacing monolithic Kubo gateways.
- **`x402` & MPP Pay-Per-Request Content-Addressed Retrieval (`2026`)**: HTTP `402 Payment Required` micropayment protocols used by Pinata, Filebase, and Lighthouse for agentic/automated IPFS retrieval after sponsored gateways sunset.
- **`js-libp2p` DevTools & Browser WebTransport/AutoTLS (`2025`–`2026`)**: Browser-to-node direct connectivity requirements (TLS cert hashes, AutoTLS, UPnP/NAT traversal) now mandatory for `inbrowser.link`.

### Ready-to-File Issue Specs (`Refs #20785`)

1. **Research Issue (Epic `#20785`)**: _`research(lane2): Evaluate IPFS Rainbow + Someguy vs. Cloudflare R2 + Service Worker Verifier for self-hosted trustless gateways`_
   - **Scope**: Compare operational cost, latency, and `gateway-conformance v0.14.0` (IPIP-548/550) compliance of self-hosted `Rainbow`/`Someguy` vs. R2 + custom Service Worker verifier.
2. **Design & Implementation Issue (`Launchpad` / `ROC Arcade`, `Refs #20785`)**: _`design(launchpad): Subdomain-isolated Service Worker verifier for R2-hosted BLAKE3/CAR bundles`_
   - **Scope**: Prototype a <50 KiB Service Worker on a wildcard subdomain that verifies chunked BLAKE3/Bao or CAR streams fetched directly from Cloudflare R2, incorporating `?sw-unregister=true` recovery and CDN cache-poisoning guards learned from `service-worker-gateway#1156`.

---

## 8. Primary Sources

- [IPFS Helia Releases (`@helia/ipns@10.2.5`, `@helia/interface@7.1.3`, Dec 2026)](https://github.com/ipfs/helia/releases)
- [Helia Discussion #1167: Release planning after Shipyard, dependency graph, and Node 26 CI (Dec 5, 2026)](https://github.com/ipfs/helia/discussions/1167)
- [Upgrade guide from Helia 6.0.0 to Helia 7.0.0 (June 29, 2026)](https://github.com/ipfs/helia/wiki/Upgrade-guide-from-Helia-6.0.0-to-Helia-7.0.0/d6b9a3ea85a6993c362922e716f4d5dea7804ca1)
- [`@helia/verified-fetch` Releases (`v8.1.0`–`v8.1.3`, Aug–Dec 2026)](https://github.com/ipfs/helia-verified-fetch/releases)
- [`@helia/verified-fetch` Package Documentation (npm)](https://npmjs.com/package/@helia/verified-fetch)
- [`ipfs/service-worker-gateway` (`v3.5.2`, `inbrowser.link`, Nov 2026)](https://github.com/ipfs/service-worker-gateway)
- [IPFS Blog: IPFS is moving beyond the sponsored gateways (Aug 25, 2026)](https://blog.ipfs.tech/2026-08-beyond-sponsored-gateways/)
- [IPFS Blog: New Stewards for Public IPFS Network Services (Oct 14, 2026)](https://blog.ipfs.tech/2026-10-new-stewards-public-network-services/)
- [`ipfs/gateway-conformance` Releases (`v0.14.0`, IPIP-548 & IPIP-550, Aug 27, 2026)](https://github.com/ipfs/gateway-conformance/releases)
- [`ipfs/boxo` CHANGELOG (IPIP-548 `Ipfs-Uri`, CAR truncation marker, `/routing/v1` caching)](https://github.com/ipfs/boxo/blob/main/CHANGELOG.md)
- [IPFS Docs Glossary (Trustless Gateways, IPIP-402, CAR v1/v2)](https://docs.ipfs.tech/concepts/glossary/)
- [IPFS Blog & News Archive (2025–2026)](https://blog.ipfs.tech/)
