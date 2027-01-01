# Snix (2025–2026): Pure-Rust Nix Evaluator, `snix-castore` Merkle Blobstore, `nar-bridge`, FUSE/virtiofs Lazy Stores & Comparison vs. Lix, C++ Nix, and Determinate Nix for Cloudflare R2, `fleet`, and `Launchpad`

- **Slug**: `snix-2025-to-2026-rust-nix-evaluator-castore-merkle-blobstore-nar-bridge-fuse-virtiofs-and-vs-lix-cppnix-for-r2-cache-fleet-and-launchpad-2026`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Completed (`r2` deep dive, `2026-12-30`)
- **Next Refresh**: `2027-06-30`
- **Related Epic / Issue**: `Refs #20785`
- **Related Catalog Articles**:
  - [Nix, Lix & Cloudflare R2 Binary Cache (2026)](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
  - [Lix 2.95 Parser Hygiene & Attic R2 Cache Starter](./lix-295-parser-hygiene-and-attic-r2-cache-starter.md)
  - [Crane 0.21–0.24.0 Incremental Rust Nix Builds & R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
  - [Meta Buck2 Rust DICE Engine, REAPI & Nix Flakes](./meta-buck2-2025-2026-rust-dice-incremental-engine-bxl-reindeer-reapi-nix-flake-and-vs-bazel-cargo-sccache-for-developing-today-code-2026.md)
  - [sccache 0.20–0.22 Proc-Macro Caching & Cloudflare R2 Nix Builds](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)
  - [cargo-dist 0.29–0.34 Linkage Auditing vs. Nix R2](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)
  - [Trifecta Tech `zlib-rs` & `libzstd-rs-sys` for Nix R2 Builds](./trifecta-tech-zlib-rs-067-bzip2-rs-and-libzstd-rs-sys-2025-2026-memory-safe-c-abi-compression-firefox-151-wasm-and-nix-r2-builds-2026.md)
  - [Roc Overlay & `setup-roc` Nix Flake Supply-Chain Pinning](./roc-overlay-and-setup-roc-nix-flake-github-actions-glue-caching-and-supply-chain-pinning-for-roc-010-2026.md)
  - [Wasmtime 52, Pulley, `.cwasm` & WASI 0.3](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md)

## Executive Summary

**Snix** ([snix.dev](https://snix.dev/about/)) is a modular, pure-Rust re-implementation of the Nix package manager's core components, created in **March 2025** as a community fork of Tvix ([Nix (package manager) — Wikipedia](<https://en.wikipedia.org/wiki/Nix_(package_manager)>)) and funded under the NLnet Foundation's NGI Zero Core program ([NLnet Foundation projects](https://nlnet.nl/project/)). Rather than reproducing C++ Nix's monolithic daemon and NAR-centric store layout, Snix decomposes evaluation (`snix-eval`, `snix-glue`), Nix format compatibility (`nix-compat`), content-addressed filesystem storage (`snix-castore`), Nix store metadata (`snix-store`), HTTP binary caching (`nar-bridge`), and sandboxed builds (`snix-build`) across explicit Rust crate and gRPC/IPC boundaries ([Snix Component Overview](https://snix.dev/docs/components/overview/), [Snix Architecture](https://snix.dev/docs/components/architecture/)).

As of late 2026, Snix's maintainers explicitly state that **none of its APIs are stable yet and Snix is not a drop-in replacement for C++ Nix or Lix on developer machines** ([About Snix](https://snix.dev/about/)). However, its **storage and protocol layers**—especially `nix-compat`, `snix-castore`, `snix-store` (with FUSE and `virtiofs` lazy mounts plus `snix-boot` microVMs), and `nar-bridge`—are already architecturally compelling for `developing-today/code`'s Cloudflare R2 binary cache, `fleet` remote builders, and `Launchpad` ephemeral sandboxes. Importantly, Snix is **GPLv3-licensed** ([About Snix](https://snix.dev/about/)), which imposes a strict copyleft boundary on statically linked Rust binaries and favors out-of-process gRPC/HTTP integration (`nar-bridge`, `snix-store` daemon) over embedding GPLv3 crates into permissively licensed proprietary or Apache-2.0/MIT crates unless license compatibility is verified.

## History & Evolution (Tvix → Snix, 2022–2026)

- **Origin in Tvix**: Tvix began as a Rust rewrite of Nix's evaluator, store, and builder inside TVL (The Virus Lounge), introducing a bytecode VM for Nix evaluation and a Nix-agnostic Merkle tree store (`castore`) decoupled from NAR archives.
- **March 2025 Fork to Snix**: In March 2025, contributors forked Tvix into **Snix**, hosted on a self-run Forgejo instance (`git.snix.dev`) with Gerrit code review (`cl.snix.dev`) and NLnet NGI Zero Core backing (`Snix-{Store/Build}`, 2023–2026) ([Wikipedia](<https://en.wikipedia.org/wiki/Nix_(package_manager)>), [NLnet](https://nlnet.nl/project/), [About Snix](https://snix.dev/about/)).
- **2025–2026 Ecosystem Position**:
  - **C++ Nix** remains the reference implementation, though NixOS/Nixpkgs evaluation times grew from ~0.4s (NixOS 15.09) to ~3s (NixOS 25.05) for minimal configurations, with `pkgs/by-name` and Nix daemon RPC overhead emerging as major bottlenecks ([Eelco Dolstra, June 2025](https://discourse.nixos.org/t/a-look-at-nixos-nixpkgs-evaluation-times-over-the-years/65114)).
  - **Lix** (forked from CppNix 2.18 in 2024) focuses on C++ stability, Meson builds, 8–20% evaluation speedups over 2.18, and incremental Rust adoption—explicitly noting openness to integrating Snix components where appropriate ([About Lix](https://lix.systems/about/)).
  - **Determinate Nix** introduced parallel C++ evaluation (achieving 3.0×–4.1× speedups on multi-core workloads like `nix search` and `nix flake show --all-systems`) ([Determinate Systems](https://determinate.systems/blog/parallel-nix-eval/)).
  - **Commercial / Cache Ecosystem**: Cachix maintains a public development fork ([`cachix/snix`](https://github.com/cachix/snix)) tracking upstream Snix and contributing web/protocol work such as the Snix-flavoured Nix Binary Cache Protocol.

## Architecture & Component Map

Snix's defining engineering decision is strict vertical decomposition across crates and gRPC services ([Snix Component Overview](https://snix.dev/docs/components/overview/), [Snix Architecture](https://snix.dev/docs/components/architecture/)):

| Crate / Binary     | Role                                                               | Key Primitives & Interfaces                                                                                                                                                                             |
| :----------------- | :----------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`nix-compat`**   | Standalone Nix format & protocol library (zero internal Snix deps) | ATerm, Derivation format, NAR parser/writer, Nix daemon wire (`nixwire`), `nixbase32`, StorePath, NARInfo parser/writer, fingerprints/signatures, `nix.conf`, Nix hash parsing, output path calculation |
| **`snix-castore`** | Nix-agnostic content-addressed Merkle filesystem & blobstore       | `Node::{File, Symlink, Directory}`, `Directory` Protobuf Merkle DAG, `PathComponent` validation, chunked verified streaming, `BlobService` & `DirectoryService` traits                                  |
| **`snix-store`**   | Nix store metadata layer over `snix-castore`                       | `PathInfoService` (store path names, NAR hashes, references, signatures, castore root node), gRPC daemon, FUSE and `virtiofs` lazy mounts                                                               |
| **`nar-bridge`**   | Read-write Nix HTTP Binary Cache frontend for `snix-store`         | Serves and ingests standard Nix NAR/NARInfo requests plus Snix-flavoured castore-infused NAR URLs                                                                                                       |
| **`snix-build`**   | Pluggable sandboxed build protocol & runners                       | Standardized gRPC build protocol, OCI builder (with `passAsFile` support), bubblewrap `BuildService` work in Gerrit, local or remote execution                                                          |
| **`snix-eval`**    | Pure-Rust bytecode compiler and VM for the Nix language            | Core Nix semantics, pluggable builtins, `EvalIO` trait for sandboxed/virtualized IO, `NixString` context tracking                                                                                       |
| **`snix-glue`**    | Connects `snix-eval` to `snix-store` and `snix-build`              | Store/builder builtins, derivation instantiation, `known paths` tracking                                                                                                                                |
| **`snix-cli`**     | Evaluator CLI and REPL                                             | Evaluates Nixpkgs to diff against C++ Nix (explicitly not yet a `nix-build` drop-in)                                                                                                                    |
| **`snix-serde`**   | Rust `serde` serialization/deserialization for Nix                 | Embed a subset of Nix as an application configuration language                                                                                                                                          |
| **`snix-boot`**    | MicroVM boot tooling                                               | Boots Linux microVMs directly off `snix-store` via `virtiofs`                                                                                                                                           |
| **`snixbolt`**     | Browser-based Wasm bytecode explorer                               | Compiles `snix-eval` to WebAssembly for interactive inspection of Nix bytecode                                                                                                                          |

### 1. `snix-castore` Data Model & Verified Chunked Streaming

Unlike C++ Nix, which serializes every store path as an opaque sequential NAR archive (requiring full-archive download before extracting a single file), `snix-castore` models filesystem trees as a **Protobuf-encoded Merkle DAG** ([Snix Castore Data Model](https://snix.dev/docs/components/castore/data-model/)):

- **Unnamed Nodes**: `Node::File`, `Node::Symlink`, and `Node::Directory` carry no names themselves; basenames live inside their parent `Directory` as validated `PathComponent` values (forbidding `/`, `\0`, `.`, `..`, empty strings, and names `> 255` bytes).
- **Inode-Friendly Metadata**: `Node::Directory` stores both the child `Directory` digest and a `size` field counting total child elements, enabling deterministic inode allocation for FUSE and `virtiofs` mounts without walking the entire subtree.
- **Logical vs. Physical Chunking**: `snix-castore` separates the **content identifier** from **physical chunk boundaries** ([Blobstore: Chunking & Verified Streaming](https://snix.dev/docs/components/castore/blobstore-chunking-verified-streaming/)). Using a BLAKE3-style hash tree, clients can verify arbitrary byte-range reads on aligned logical blocks (e.g., `[0..=3]`, `[4..=7]`) even when the remote server splits files into different physical chunks for deduplication. If an untrusted third-party cache serves corrupt data, the client detects the mismatch on the first bad range and terminates early rather than hashing an entire multi-gigabyte NAR.

### 2. Composable Stores & Object Storage (`object_store`, `redb`, `grpc`, `nix`)

Snix allows composing `BlobService`, `DirectoryService`, and `PathInfoService` pipelines via TOML/serde configuration (`--experimental-store-composition` under `snix-store/xp-composition-cli` or programmatically via `snix_castore::composition` and `snix_store::composition`) ([Store Configuration / Composition](https://snix.dev/docs/guides/store-configuration-composition/)):

- **Local Defaults**: Local filesystem backend for blobs plus `redb` (pure-Rust embedded key-value store) for `DirectoryService` and `PathInfoService`.
- **Tiered Caching**: `combined` / `cache` combinators pair a fast `near` store (e.g., local `objectstore` or `lru` cache) with a `far` store (`grpc+http://...`, S3/R2/GCS via `object_store_url`, or an upstream `nix` HTTP binary cache like `https://cache.nixos.org` with `trusted_public_keys` and on-the-fly NAR ingestion).
- **Remote Builder Bandwidth Savings**: Mounting `snix-store` into remote builders or microVMs via FUSE or `virtiofs` streams only the files and byte ranges actually read during a build ([Snix Store Responsibilities](https://snix.dev/docs/components/store/responsibilities/)).

### 3. Snix-Flavoured Nix Binary Cache Protocol (`nar-bridge`)

To bridge legacy Nix clients and castore-aware clients without breaking standard HTTP caches, Snix defines the **Snix-flavoured Nix Binary Cache Protocol** ([Snix-flavoured Nix Binary Cache Protocol](https://snix.dev/docs/components/store/snix-flavoured-nix-binary-cache-protocol/)):

- `NARInfo` responses set `Compression: none`, omit `FileHash`/`FileSize`, and encode the URL-safe base64 Protobuf castore root node directly inside the relative NAR URL:
  `nar/snix-castore/$castore-root-node?narsize=$nar_size`
- **Legacy Nix compatibility**: Standard C++ Nix / Lix clients fetch that URL transparently, using HTTP content negotiation for compressed streaming rendered on the fly by `nar-bridge`.
- **Castore client upgrade & verification**: Snix-aware clients parse `$castore-root-node`, fetch only missing directories/blobs from any known castore peer, **must compute and verify the NAR hash and size once locally** against the signed `NARInfo` (since the URL pointer itself is unsigned), and **must fall back non-fatally** to fetching the conventional NAR URL if any castore step fails.

### 4. `snix-eval` Bytecode VM & String Contexts

`snix-eval` compiles Nix expressions into bytecode executed by a stack VM rather than tree-walking an AST. To match C++ Nix derivation semantics accurately, `snix-eval` tracks **string contexts** privately on every `NixString` (`SingleOutput(OutputName, DrvPath)`, `DrvClosure(DrvPath)`, `Path(StorePath)`) alongside `known paths` from path literals, `builtins.derivationStrict`, and `builtins.path` ([Build references in derivations](https://snix.dev/docs/components/eval/build-references-in-derivations/)).

## Performance, Benchmarks & Known Optimization Gaps

_Verification note: Snix tracks continuous benchmarks in Gerrit (`snix/glue/benches/eval.rs`, using `criterion` and `mimalloc`), but does not publish a single canonical cross-implementation benchmark table against C++ Nix 2.28+ or Lix 2.95 on `snix.dev`. Treat comparative speed claims cautiously until measured on your own flake._

- **Documented `snix-eval` Bottlenecks** ([Known Optimisation Potential](https://snix.dev/docs/components/eval/known-optimisation-potential/)):
  1. **Closed-over upvalues**: Currently eagerly cloned into `Closure::upvalues` rather than using open upvalues backed by stack indices for non-escaping locals.
  2. **Nested `VM::run` recursion**: Invoking Nix thunks/closures currently nests Rust stack frames, mirroring the Nix call stack; an earlier flattening attempt was reverted due to complexity.
  3. **Constant & thunk overhead**: Duplicate literals are not yet interned in `Chunk::constants`, `with` expressions duplicate `NixAttrs` on the stack, and some constructs wrap in unnecessary thunks purely for identifier closing.
  4. **Missing operator inlining**: Unshadowed fully applied builtins (e.g., `builtins.sub`, `builtins.hasAttr`) are not yet lowered directly to primitive VM opcodes.
- **Comparison vs. C++ Nix, Lix & Determinate Nix**:

| Dimension                | C++ Nix (2.28+)              | Lix (2.9x)                               | Determinate Nix                                 | Snix (2025–2026)                                                      |
| :----------------------- | :--------------------------- | :--------------------------------------- | :---------------------------------------------- | :-------------------------------------------------------------------- |
| **Implementation**       | C++ (monolithic)             | C++ + gradual Rust                       | C++ (parallel eval)                             | Pure Rust (modular crates + gRPC)                                     |
| **Production Readiness** | Reference / GA               | Production drop-in                       | Production drop-in                              | Early stage; unstable APIs; not drop-in                               |
| **Eval Concurrency**     | Single-threaded              | Single-threaded (8–20% faster than 2.18) | Multi-threaded (3×–4.1× faster on large flakes) | Single-threaded bytecode VM; active optimization backlog              |
| **Store Format**         | NAR + SQLite                 | NAR + SQLite                             | NAR + SQLite                                    | Merkle DAG (`snix-castore`) + chunked verified blobs + `redb`/S3/gRPC |
| **Lazy Mounting**        | No native lazy FUSE/virtiofs | No native lazy FUSE/virtiofs             | Linux builder uses VirtioFS                     | Native FUSE + `virtiofs` (`snix-store`, `snix-boot`)                  |
| **License**              | LGPL-2.1                     | LGPL-2.1                                 | LGPL-2.1 (core) / commercial                    | **GPLv3**                                                             |

## Failure Modes, Risks & Design Trade-Offs

1. **GPLv3 Copyleft Boundary**: Unlike `nix-compat`-style permissive Rust crates elsewhere, Snix as a project is **GPLv3** ([About Snix](https://snix.dev/about/)). Linking Snix crates directly into non-GPLv3 binaries creates licensing obligations; deploying `nar-bridge` or `snix-store` as standalone daemons over HTTP/gRPC preserves clean process isolation.
2. **Nix Language Edge-Case Drift**: Because Nix lacks a formal specification, `snix-eval` still surfaces subtle laziness and Nixpkgs evaluation discrepancies against C++ Nix ([`git.snix.dev` issue #220](https://git.snix.dev/snix/snix/issues/220)). Relying on `snix-cli` for production NixOS/flake evaluation is premature.
3. **Unsigned Castore Pointers in `NARInfo`**: In the Snix-flavoured binary cache protocol, the castore root node embedded in the NAR URL is not independently signed; clients must still verify the full NAR hash once locally until a castore-native signature format exists ([Snix-flavoured protocol](https://snix.dev/docs/components/store/snix-flavoured-nix-binary-cache-protocol/)).
4. **FUSE / `virtiofs` Build Semantics**: Lazy mounts minimize network transfer, but builds that stat/read thousands of small header files over high-latency remote object stores (like S3/R2 without a warm local `near` cache) can suffer severe metadata latency; tiered `near` (`redb` + local NVMe) + `far` (R2/gRPC) composition is mandatory.

## Cross-Platform, Wasm & Android Implications

- **WebAssembly (`snixbolt`)**: `snix-eval` compiles cleanly to `wasm32` (`snixbolt` runs the Nix bytecode compiler and VM inside the browser) ([About Snix](https://snix.dev/about/)). Combined with `EvalIO` trait abstraction, pure Nix configuration evaluation can run inside Wasmtime/WASI sandboxes or browser developer tools without a native Nix installation.
- **Linux MicroVMs & macOS Builders**: `snix-boot` boots Linux microVMs directly from `snix-store` over `virtiofs` ([About Snix](https://snix.dev/about/)), mirroring the VirtioFS-backed Linux builder pattern used on macOS ([nix-darwin linux-builder notes](https://sparkles-docs.pages.dev/research/linux-on-macos/nix-darwin-linux-builder)).
- **Android**: `snix-castore`'s pure-Rust Merkle DAG and verified streaming blobstore (without FUSE kernel requirements) is portable to Android/ARM64 as a userspace content-addressed asset/package fetcher, though `snix-store`'s FUSE/virtiofs mounts and `snix-build` OCI/bubblewrap sandboxes target Linux hosts.

## Relevance to `developing-today/code` (`id`, `fleet`, `Launchpad`, `Super`, Cloudflare R2 / Nix)

1. **Cloudflare R2 Binary Cache Evolution (`nar-bridge` + `snix-castore`)**: Today's Nix binary cache on Cloudflare R2 stores monolithic `.nar.zst` files (see [Nix, Lix & Cloudflare R2 Binary Cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)). Running `nar-bridge` backed by `snix-castore` (`objectstore` pointing at R2 + local `redb`/`lru` near cache) enables **file- and chunk-level deduplication** across incremental Rust/Crane rebuilds while remaining 100% compatible with existing C++ Nix and Lix clients.
2. **`fleet` & `Launchpad` Ephemeral Builders (`snix-boot` + `virtiofs`)**: Mounting `/nix/store` lazily into `fleet` CI runners or `Launchpad` microVMs via `snix-store` + `virtiofs` eliminates multi-gigabyte store-path hydration before a build starts, pulling only touched compiler/toolchain bytes on demand.
3. **Post-Store Content-Addressed Primitives (`snix-castore` vs. `composefs`)**: As noted in July 2026 ecosystem analyses ([nrdxp, July 2026](https://nrd.sh/blog/store-was-never-the-point.html)), `snix-castore` is a clean, Nix-agnostic Merkle filesystem primitive that pairs naturally with BLAKE3 content addressing and `composefs`/EROFS verification for immutable `fleet` node images and `Super`/`id` bundle distribution.
4. **Evaluator Strategy**: Keep **Lix** (or C++ Nix) as the authoritative evaluator for `developing-today/code` flakes and Crane builds today; adopt Snix **from the bottom up** (starting with `nar-bridge` / `snix-castore` storage experiments as isolated services) rather than replacing `nix eval` / `nix build` prematurely.

## Primary Citations & References

1. [About Snix](https://snix.dev/about/) — Project mission, current maturity warnings, binaries (`snix-store`, `nar-bridge`, `snix-boot`, `snix-cli`, `snixbolt`), GPLv3 license, and NLnet funding.
2. [Snix Component Overview](https://snix.dev/docs/components/overview/) — Crate-by-crate breakdown (`nix-compat`, `snix-castore`, `snix-store`, `snix-build`, `snix-eval`, `snix-glue`, `snix-serde`, `nar-bridge`, `snixbolt`).
3. [Snix Architecture](https://snix.dev/docs/components/architecture/) — Component decoupling and gRPC/IPC service boundaries.
4. [Snix Castore Data Model](https://snix.dev/docs/components/castore/data-model/) — Protobuf Merkle DAG (`Node`, `Directory`, `PathComponent`, inode size accounting).
5. [Snix Blobstore: Chunking & Verified Streaming](https://snix.dev/docs/components/castore/blobstore-chunking-verified-streaming/) — Logical vs. physical chunking and authenticated range verification.
6. [Snix Store Configuration / Composition](https://snix.dev/docs/guides/store-configuration-composition/) — Composable `objectstore`, `redb`, `lru`, `grpc`, and `nix` fetch-through store configs.
7. [Snix-flavoured Nix Binary Cache Protocol](https://snix.dev/docs/components/store/snix-flavoured-nix-binary-cache-protocol/) — Castore-infused NAR URLs, NAR verification requirement, and fallback rules.
8. [Snix Store Responsibilities](https://snix.dev/docs/components/store/responsibilities/) — Remote substitution and backend responsibilities.
9. [Snix Build References in Derivations](https://snix.dev/docs/components/eval/build-references-in-derivations/) — `NixString` contexts, `BuildReference`, `known paths`, and `builtins.placeholder`.
10. [Snix Known Optimisation Potential](https://snix.dev/docs/components/eval/known-optimisation-potential/) — Bytecode VM optimization backlog.
11. [NLnet Foundation — All Projects (`Snix-{Store/Build}`)](https://nlnet.nl/project/) — NGI Zero Core grant record (2023–2026).
12. [About Lix](https://lix.systems/about/) — Lix goals, 8–20% speedup vs. CppNix 2.18, and openness to Snix components.
13. [Parallel Nix Evaluation — Determinate Systems](https://determinate.systems/blog/parallel-nix-eval/) — Multi-threaded Nix evaluator benchmarks (3.0×–4.1×).
14. [A Look at NixOS/Nixpkgs Evaluation Times Over the Years — NixOS Discourse](https://discourse.nixos.org/t/a-look-at-nixos-nixpkgs-evaluation-times-over-the-years/65114) — Eelco Dolstra's June 2025 historical eval latency analysis.
15. [Nix Is Right. Its Cost Is Not. — nrdxp (July 2026)](https://nrd.sh/blog/store-was-never-the-point.html) — Analysis of `snix-castore` as a generic Merkle store alongside `composefs`/EROFS.
16. [Cachix Snix Fork (`cachix/snix`)](https://github.com/cachix/snix) — Ecosystem adoption and binary cache protocol development.
