# Automerge 3.5, Hexane Columnar Runtime, Samod & Sedimentree (`automerge-repo` 3.0)

- **Slug**: `automerge3-hexane-samod-sedimentree`
- **Category**: `software-tools`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [CRDTs vs Operational Transform](../topics-concepts/crdts-vs-operational-transform.md)
  - [Samod Sans-IO Rust Sync Runtime](./samod-rust-automerge-sync-runtime.md)
  - [Sedimentree & Subduction Stratified Sync](../protocols-standards/sedimentree-content-addressed-crdt-sync.md)
  - [p2panda 0.8.x Modular Local-First Stack](../protocols-standards/p2panda-08-auth-crdt-spaces-discovery.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)
  - [ProseMirror](../software-tools/prosemirror.md)

## 1. Executive Summary & Evolution

Automerge is a local-first JSON/rich-text CRDT engine maintained by Ink & Switch and the Automerge community (`automerge.org`). Between July 2025 and November 2026, Automerge underwent three structural shifts that transformed its runtime memory profile, Rust/JS backend parity, and end-to-end encrypted sync architecture:

1. **Automerge 3.0 -> 3.5 & Hexane Runtime (July 2025 – September 2026)**: Earlier Automerge 2.x stored history compactly in a columnar format on disk/wire but expanded operations into uncompressed in-memory structures when editing. Automerge 3.0 (July 2025) and the subsequent **Hexane v1** landing (July 2026) operate directly over compressed columnar structures at runtime, slashing heap consumption by >500x on large text documents while shipping `automerge` v3.5.0 (JS) and `automerge` v0.12.0 (Rust) in September 2026.
2. **Author Attribution & Author Masking (September – November 2026)**: Automerge 3.5 added per-change author attribution (`automerge` v0.12.0 / `autosurgeon` v0.14.0), followed in October–November 2026 by **change masking by author** (`#1581`), allowing a replica to hide a revoked or abusive participant's edits from its materialized document view without rewriting immutable hash-graph history.
3. **Sync Layer Split — `samod` (v2 wire interop) vs. `automerge-repo` 3.0 on Sedimentree/Subduction (v3 E2EE sync)**: For traditional `automerge-repo` 2.x deployments, Alex Good's sans-IO Rust crate **[Samod](./samod-rust-automerge-sync-runtime.md)** (`samod` / `samod-core` v0.16.0) replaced the incompatible legacy `automerge-repo-rs` with full JS wire and disk interoperability. In parallel, **`automerge-repo` 3.0-alpha.1** (November 2026) decoupled the `Repo` from direct storage/network adapters, delegating persistence and transport to a **[Sedimentree / Subduction](../protocols-standards/sedimentree-content-addressed-crdt-sync.md)** backend paired with **Keyhive** (`keyhive_core`, `Keyline`, `BeeKEM`, `keyhive_content`) for causal group encryption.

## 2. Architecture & Design Trade-offs

### Runtime Columnar Storage (Automerge 3 / Hexane)

- **Hash-Graph History**: Every change is content-addressed and causally linked in a DAG, giving Automerge built-in auditability, branching, and Byzantine eventual consistency properties (highlighted in Martin Kleppmann's SRDS 2026 keynote in Rome, September 2026).
- **Compressed In-Memory Columns**: Instead of materializing one heap object per character insertion, Automerge 3 / Hexane keeps RLE/delta-encoded operation columns in memory and indexes rich-text marks separately. In September 2026 (`#1571`), reading marks via the mark index rather than scanning text sped up `get_marks` at the end of a 100k-character run from **9.05 ms to 1.6 µs** (verified upstream benchmark).
- **API Ergonomics**: Automerge 3.0 removed the legacy `Automerge.Text` class; native JS strings are collaborative by default, while non-collaborative atomic strings use `ImmutableString` (renamed from `RawString`).

### Sync Topologies: `automerge-repo` 2.x / `samod` vs. `automerge-repo` 3.0 / Subduction

- **V2 Bloom-Filter Sync (`automerge-repo` 2.x & `samod`)**: Peers exchange Bloom filters of known change hashes over WebSocket/BroadcastChannel/TCP. Fast for small-to-medium teams on trusted relays, and now interoperable across JS (`@automerge/automerge-repo`), Rust (`samod` v0.15–0.16), Python (`automerge-py` 0.2.0.dev), and Go (Probo's pure-Go V2 wire-compatible implementation, November 2026).
- **V3 Stratified Sync (`automerge-repo` 3.0 + Subduction + Keyhive)**: Replaces cleartext Bloom-filter relays with **Sedimentree** (hash-depth stratified fragments) so untrusted relays can diff and store opaque ciphertexts without reading document plaintext. Subduction v0.17.x / `@automerge/subduction` v0.23.0 restricts subscription propagation to **upstream** connections (`#298`), preventing hub-and-spoke sync servers from fanning every subscription out to all leaf clients, and provides `subduction_hyper` (with an `axum` extractor) for embedding into existing Rust HTTP servers.

### Trade-offs

- **Full History vs. Ephemeral State**: Retaining the full causal DAG enables offline time-travel, author masking, and Byzantine verification, but still grows monotonically unless compacted via checkpointing or shallow snapshots.
- **Pre-1.0 Ecosystem Churn**: While `automerge` 3.5 core is production-tested, `automerge-repo` 3.0-alpha, `samod` 0.16, `subduction` 0.17, and `keyhive` 0.6 explicitly warn that APIs and wire codecs (Keyhive is migrating off `bincode`/`serde` to a canonical custom codec) are still evolving.

## 3. Benchmarks & Verified Claims vs. Speculation

| Metric / Claim                                                          | Reported Value                                         | Classification                  | Source                                                                                           |
| :---------------------------------------------------------------------- | :----------------------------------------------------- | :------------------------------ | :----------------------------------------------------------------------------------------------- |
| Memory footprint pasting _Moby Dick_ (Automerge 2 vs 3.0)               | **700 MB -> 1.3 MB** (~538x reduction)                 | Verified upstream benchmark     | [Automerge 3.0 Release](https://automerge.org/blog/automerge-3/)                                 |
| Heavy-history document load time (pathological case)                    | **>17 hours (timeout) -> 9 seconds**                   | Verified upstream report        | [Automerge 3.0 Release](https://automerge.org/blog/automerge-3/)                                 |
| `get_marks` at end of 100k-char run (`#1571` mark index)                | **9.05 ms -> 1.6 µs** (~5,656x speedup)                | Verified upstream PR benchmark  | [This Month in Automerge: Sep '26](https://automerge.org/blog/2026-september/)                   |
| Production Rust backend migration from Node `automerge-repo` to `samod` | 100% Rust backend in CatColab v0.5                     | Verified third-party deployment | [Topos Institute CatColab v0.5](https://topos.institute/blog/2026-03-23-catcolab-0-5-sandpiper/) |
| Keyhive + Subduction production readiness                               | Experimental / alpha; canonical codec still finalizing | Verified upstream caveat        | [This Month in Automerge: Nov '26](https://automerge.org/blog/2026-november/)                    |

## 4. Failure Modes & Security Considerations

- **Unverified Peer Identity on Relays**: Without transport-bound peer authentication, a malicious peer can spoof peer IDs during sync. `samod` v0.15.0 added binding transports to authenticated peer IDs, and Subduction requires explicit peer pinning (`connect(url, expectedPeerIdHex)`) when server identity is known.
- **Revocation Lag in Offline-First CRDTs**: Author masking (`#1581`) hides revoked authors locally, but true cryptographic confidentiality after revocation requires Keyhive's **BeeKEM** CGKA (hardened in Nov 2026 for concurrent membership changes `#252`/`#256`/`#305`/`#306` and certificate verification `#295`/`#302`/`#303`).
- **"World Public" Key Anti-Pattern**: Keyhive removed its legacy `"World Public"` well-known shared member (`#284`, Nov 2026) because modeling public documents via a known secret key complicated access-control invariants.
- **Subscription Fan-Out Storms**: Prior to Subduction `#298`, relay hubs fanned subscriptions to all peers; large topologies must enforce directional upstream-only subscription routing.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm & Browser**: `@automerge/automerge` 3.5 and `@automerge/subduction` v0.23.0 ship Rust-compiled Wasm packages (`automerge_subduction_wasm`), using WebCrypto (`createWebCryptoSigner()`) in browsers and Node.js 22+.
- **Android / Mobile**: Because `automerge` core and `samod-core` are pure Rust with a sans-IO architecture, they compile cleanly to `aarch64-linux-android` (with 16 KB ELF page alignment) and can be wrapped via UniFFI or JNI without embedding a JS engine.
- **Multi-Language Parity**: Verified V2 wire interop now spans Rust (`samod`), TypeScript/Wasm (`automerge-repo`), Python (`automerge-py`), and Go (Probo's pure-Go engine).

## 6. Relevance to `developing-today/code` (`id`, Launchpad, Super, Fleet, Cloudflare/Nix)

- **`id` Collaborative Documents & Offline State**: Automerge 3.5's 1.3 MB memory profile makes running CRDT document sync inside Cloudflare Workers / Durable Objects (where per-isolate memory is tightly capped at 128 MB) newly viable for medium-to-large documents.
- **Rust Backend Consolidation (`Super` / `Fleet`)**: `samod` (and `subduction_hyper` with `axum`) eliminates the need to run a sidecar Node.js `automerge-repo` sync server—aligning with our Rust-first backend and Nix flake packaging (`inkandswitch/subduction` already ships NixOS and Home Manager flake modules!).
- **E2EE Local-First Sync**: Pair Automerge 3.5 + Sedimentree/Subduction as a candidate reference architecture for encrypted multi-device sync in `id` and `Launchpad`, while tracking Keyhive's canonical codec stabilization before committing to a wire format.

## 7. Primary Citations & Links

- [Automerge 3.0 Release Announcement (July 2025)](https://automerge.org/blog/automerge-3/)
- [This Month in Automerge: September '26](https://automerge.org/blog/2026-september/)
- [This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)
- [inkandswitch/subduction GitHub Repository](https://github.com/inkandswitch/subduction)
- [alexjg/samod GitHub Repository](https://github.com/alexjg/samod)
- [samod-core on crates.io](https://crates.io/crates/samod-core)
- [CatColab v0.5 Rust/Samod Migration (Topos Institute)](https://topos.institute/blog/2026-03-23-catcolab-0-5-sandpiper/)
