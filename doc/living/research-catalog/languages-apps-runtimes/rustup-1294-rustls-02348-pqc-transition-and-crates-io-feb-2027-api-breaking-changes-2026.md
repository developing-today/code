# `rustup 1.29.4`, `rustls 0.23.48` Post-Quantum Transition & `crates.io` Feb 2027 Breaking API Changes

- **Catalog Lane:** Languages, Apps & Runtimes (`lane3-b232`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`
- **Scope:** December 2026 Rust toolchain, TLS cryptography, and registry-API breaking changes covering [rustup 1.29.4](https://blog.rust-lang.org/2026/12/17/Rustup-1.29.4/) (Dec 17, 2026), [rustls v0.23.48](https://github.com/rustls/rustls/releases/tag/v%2F0.23.48) (Dec 3, 2026), the Rust Foundation's [Rust, Post-Quantum Cryptography, and You](https://rustfoundation.org/media/rust-post-quantum-cryptography-and-you/) guidance (Dec 5, 2026), and [crates.io: API changes for crate versions](https://blog.rust-lang.org/2026/12/18/crates-io-api-crate-versions/) (Dec 18, 2026, hard cutoff **February 1, 2027**) for `developing-today/code` (`id`, `fleet`, `super`, `launchpad`, Nix/CI automation, and cross-platform builds).

## Executive Summary

Three tightly coupled December 2026 releases reshape Rust's transport security, Windows host bootstrapping, and registry automation ahead of early 2027:

1. **`rustup 1.29.4` (Dec 17, 2026) fixes post-quantum key-exchange prioritization and upgrades Windows MSVC auto-install:** Although `rustup` added post-quantum cryptography (PQC) support in `1.28.0` (March 2025), versions `1.28.0` through `1.29.3` failed to prioritize PQ key exchange above classical algorithms when both were available ([Rust Foundation PQC Guidance](https://rustfoundation.org/media/rust-post-quantum-cryptography-and-you/), [rustup #5302](https://github.com/rust-lang/rustup/issues/5302)). `rustup 1.29.4` updates both `rustls` and OpenSSL to prefer PQ key exchange (`X25519MLKEM768`) whenever possible, and updates `rustup-init`'s Windows MSVC auto-installer to default to **Visual Studio 2026** with **ARM64 host** support ([Announcing rustup 1.29.4](https://blog.rust-lang.org/2026/12/17/Rustup-1.29.4/)).
2. **`rustls 0.23.48` (Dec 3, 2026) makes PQC unconditional and deprecates `ring`:** Following the December 2, 2026 NSA advisory urging immediate transition to PQC, `rustls 0.23.48` always prefers PQ key exchange (`X25519MLKEM768`) regardless of `default-features = false`, reprioritizes classical fallback to **P-384** over X25519 and P-256, and **deprecates the `ring` crypto provider** due to missing PQ support ([rustls v0.23.48](https://github.com/rustls/rustls/releases/tag/v%2F0.23.48), [djc announcement](https://bsky.app/profile/djc.ochtman.nl/post/3n3s34tt4nk26)). Downstream HTTP/QUIC crates must audit provider defaults (`ureq 3.6.0` switched from `ring` to `aws-lc-rs`, while `quinn` / `quinn-proto` still default to `ring`).
3. **`crates.io` breaks unpaginated crate-version API queries on February 1, 2027:** To tame ~62 million weekly requests to `GET /api/v1/crates/{name}`—where multi-megabyte version lists inflate ~1 kB metadata payloads—`crates.io` will return `null` for `versions`, `keywords`, and `categories` by default, reject `?include=versions` and `?include=full` with `400 Bad Request`, and enforce pagination (10/page default, max 100) on `GET /api/v1/crates/{name}/versions` ([crates.io API changes](https://blog.rust-lang.org/2026/12/18/crates-io-api-crate-versions/)). `cargo` itself uses the sparse index and is unaffected, but custom CI bots, Nix updaters, and SBOM/advisory scripts that ignore `meta.next_page` will silently drop versions starting `2027-02-01`.

## Architecture, Trade-Offs & Ecosystem Matrix

| Surface                                 | Verified December 2026 State                                                                                                                                                                                                                                 | Key Design Trade-Off / Failure Mode                                                                                                          | Action for `developing-today/code`                                                                                                                                                          |
| :-------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`rustup 1.29.4`**                     | Updates `rustls` + OpenSSL for unconditional PQ KEX preference; `rustup-init` defaults Windows MSVC auto-install to **VS 2026** + **ARM64 hosts**                                                                                                            | Windows anti-malware scanners may temporarily flag fresh `rustup` binaries when unpacking `rust-docs`                                        | Pin `rustup >= 1.29.4` in dev bootstrap docs and Windows ARM64 CI runners                                                                                                                   |
| **`rustls 0.23.48`**                    | Always prefers `X25519MLKEM768`; classical fallback prefers **P-384** over X25519/P-256; **`ring` provider deprecated**                                                                                                                                      | `aws-lc-rs` (default) requires a C compiler & CMake/NASM on some cross targets; `ring` deprecation emits warnings and lacks PQ KEX           | Audit `Cargo.toml` for `default-features = false` + `ring` (especially `quinn` / `quinn-proto`, `hyper-rustls`, `ureq < 3.6.0`); evaluate `aws-lc-rs` vs `rustls-graviola`                  |
| **`cargo` & `native-tls`**              | Linux `cargo` (via rustup) has defaulted to PQC since Rust `1.89` (Aug 2025); **Windows (`#17857`) & macOS (`#17864`) `cargo` still lack default PQC**; `native-tls` has **no PQC on macOS** (deprecated Secure Transport) and needs OpenSSL `3.5+` on Linux | Mixed-OS developer fleets silently downgrade TLS KEX on macOS/Windows even after upgrading `rustup`                                          | Prefer `rustls` (`aws-lc-rs`) over `native-tls` in `id` / `fleet` clients; track Cargo `#17857` / `#17864` and ensure Linux Nix toolchains ship OpenSSL `3.5+`                              |
| **`crates.io` REST API (`2027-02-01`)** | `GET /api/v1/crates/{name}` omits `versions`/`keywords`/`categories` (`null`); `?include=versions` / `full` → `400`; `/versions` paginated (default `10`, max `100`, 1 req/s policy)                                                                         | Clients parsing `versions` as non-null crash; clients ignoring `meta.next_page` (query-string only, not full URL) **silently miss versions** | Migrate version-lookup automation to the rate-limit-free sparse index (`https://index.crates.io/<p1>/<p2>/<name>`) or implement `per_page=100` + `meta.next_page` paging before Feb 1, 2027 |

## Deep Technical Audit

### 1. Why `rustls 0.23.48` Changed Feature-Flag Semantics

Between `rustls 0.23.27` (May 2025) and `0.23.47`, post-quantum key exchange (`X25519MLKEM768`) was enabled through a default-on Cargo feature (`prefer-post-quantum`). During the December 2026 audit triggered by the NSA advisory, the `rustls` and Rust Foundation teams discovered that numerous downstream crates—including `rustup` itself (`1.28.0`–`1.29.3`)—passed `default-features = false` to control TLS backends or minimize dependencies, inadvertently stripping `prefer-post-quantum` ([Rust Foundation PQC Guidance](https://rustfoundation.org/media/rust-post-quantum-cryptography-and-you/), [rustup #5302](https://github.com/rust-lang/rustup/issues/5302)).

`rustls 0.23.48` eliminates that footgun by making PQ preference unconditional in the default key-exchange group order and elevating **P-384** above P-256 and X25519 for classical fallback ([rustls v0.23.48](https://github.com/rustls/rustls/releases/tag/v%2F0.23.48)).

- **Build & Cross-Compilation Implications (Nix, Android, Windows, Wasm):**
  - Moving from `ring` to `aws-lc-rs` introduces a C/assembly build dependency that must be wired cleanly into Nix derivations, Android NDK cross-builds, and Windows cross-toolchains (`cargo-xwin` / `cargo-zigbuild`).
  - For pure-Rust or constrained cross-compilation targets where `aws-lc-rs` is burdensome, the Rust Foundation explicitly cites **`rustls-graviola`** as an alternative PQ-capable provider, and notes **`RustCrypto`** crates (`ml-kem`, `ml-dsa`, `slh-dsa`) for lower-level application-layer PQC ([Rust Foundation PQC Guidance](https://rustfoundation.org/media/rust-post-quantum-cryptography-and-you/)).
  - **QUIC (`quinn` / `quinn-proto`) Watchout:** Because `quinn` and `quinn-proto` still default to `ring`, any `id` or `fleet` QUIC/Iroh transport using `quinn` must verify whether `aws-lc-rs` is explicitly selected rather than inheriting `ring`.
  - **Wasm & Android Implications:** Browser/Wasm targets delegate TLS to the host (`fetch` / WebTransport), whereas Android native Rust libraries using `reqwest` or `hyper-rustls` must bundle `aws-lc-rs` compiled against the target NDK ABI (respecting 16 KB page alignment) rather than relying on platform `native-tls`.

### 2. `crates.io` February 1, 2027 Migration & Sparse Index Architecture

`GET /api/v1/crates/{name}` handles roughly **62 million requests per week**, and for long-lived crates with hundreds of releases, embedding every version's full feature map turns a ~1 kB metadata lookup into a multi-megabyte JSON payload ([crates.io API changes](https://blog.rust-lang.org/2026/12/18/crates-io-api-crate-versions/)).

Starting **February 1, 2027**:

- **Sparse Index First (Zero Rate Limits):** For version enumeration, dependencies, features, SHA-256 checksums, yanked status, MSRV, and publish timestamps, fetch the single newline-delimited JSON file at `https://index.crates.io/<prefix>/<crate>` (for example, `https://index.crates.io/se/rd/serde`). This is the exact backend `cargo` uses and carries no 1 req/s API rate limit.
- **When REST API Is Still Required:** Download counts, license strings, and crate descriptions are not in the sparse index.
  - Metadata only (`max_version`, `default_version`): tolerate `null` for `versions`, `keywords`, and `categories`.
  - Keywords/categories: pass `?include=keywords,categories,downloads`.
  - Default or specific version details: use `?include=default_version` or `GET /api/v1/crates/{name}/{version}`.
  - Exhaustive version walk: query `GET /api/v1/crates/{name}/versions?per_page=100` and iterate `meta.next_page` until `null`, remembering that `meta.next_page` is a **query string only** (not a full URL) and every page counts toward the **1 request/second** data access policy.

### 3. Verified Facts vs. Speculation

- **Verified Facts:** Release dates, version numbers, `rustls 0.23.48` PQ/P-384/`ring` deprecation, `rustup 1.29.4` VS 2026 + Windows ARM64 MSVC support, Cargo `#17857`/`#17864` non-Linux PQC gaps, Rust infrastructure OpenSSL `3.5+` / AES-256-GCM status, and the `2027-02-01` `crates.io` endpoint payload/pagination changes are directly verified from official Rust Blog, Rust Foundation, and GitHub sources.
- **Open / Unverified:** Exact timeline for Cargo `#17857` (Windows) and `#17864` (macOS) PQC parity, GitHub Trusted Publishing PQC JWT rollout, and whether `quinn` will flip its default crypto provider from `ring` to `aws-lc-rs` in its next minor release remain upstream work in progress.

## Concrete Relevance to `developing-today/code`

1. **`id` & `fleet` Transport Audit:** Run `cargo tree -i ring` and `cargo tree -i rustls` across `developing-today/code` workspaces to locate any `default-features = false` or `quinn` edges pinning `ring` or `rustls < 0.23.48`. Upgrade `rustls` to `>= 0.23.48` and `ureq` (if present) to `>= 3.6.0`.
2. **Nix & CI Supply-Chain Scripts:** Audit any release-monitoring, SBOM, or dependency-update scripts that query `https://crates.io/api/v1/crates/{name}` before **February 1, 2027**; switch version lookups to `https://index.crates.io/...` to avoid `400 Bad Request` failures or silent truncation at 10 versions.
3. **Windows ARM64 & Nix Dev Toolchains:** Align Windows contributor setup docs with `rustup 1.29.4` (VS 2026 default + ARM64 MSVC auto-install) and verify Nix Linux shells provide OpenSSL `3.5+` wherever `openssl-sys` / `native-tls` remains in the dependency graph.

## Related Catalog Entries

- [`rustup 1.29.0`–`1.29.3` & `1.30` Roadmap](./rustup-1290-to-1293-and-130-roadmap-cve-2026-111943-rustls-concurrency-and-xdg-2026.md)
- [`Rust 1.101.0` Dec 2026 Release Audit](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
- [`cargo-binstall 1.29`–`1.31` Post-Quantum Signing & Attestations](./cargo-binstall-129-to-131-dec-2026-post-quantum-signing-github-attestations-tuf-zip-hardening-glibc236-probing-and-vs-dotslash-mise-nix-r2-for-developing-today-code-2026.md)
- [`cargo-deny 0.21`–`0.22.3` & `cargo-vet` Supply-Chain Audit](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
- [`cargo-xwin 0.21`–`0.24.2` Windows MSVC Cross-Compilation](./cargo-xwin-021-to-0242-2026-rust-windows-msvc-cross-compilation-clang-cl-sysroot-cmake-ninja-and-vs-cargo-zigbuild-for-developing-today-code-2026.md)
- [`cargo-auditable 0.7.8` & SBOM Provenance](./cargo-auditable-078-dep-v0-wasm-sbom-scanner-matrix-and-scipy-openblas32-provenance-2026.md)

## Newly Encountered Queue Candidates

- **`roc-lang/roc-compiler-fuzz`** ([GitHub](https://github.com/roc-lang/roc-compiler-fuzz)): TigerBeetle-inspired continual CI fuzzing harness for the Zig-based Roc compiler (`tokenize`, `parse`, `canonicalize` targets, cached corpus, rolling x86_64 Linux archive).
- **NVIDIA CUDA Rust** ([Rust Foundation announcement](https://bsky.app/profile/rustfoundation.org), Dec 2026): Native Rust GPU kernel compilation straight to PTX (two-track architecture; compare against `cubecl` and `rust-gpu`).

## Primary Citations

1. The Rustup Team, [Announcing rustup 1.29.4](https://blog.rust-lang.org/2026/12/17/Rustup-1.29.4/), Rust Blog (Dec 17, 2026).
2. `rust-lang/rustup`, [Issue #5302: 1.29.4 release planning](https://github.com/rust-lang/rustup/issues/5302) (Dec 4, 2026).
3. The Rust Foundation, [Rust, Post-Quantum Cryptography, and You](https://rustfoundation.org/media/rust-post-quantum-cryptography-and-you/) (Dec 5, 2026).
4. `rustls/rustls`, [Release v0.23.48](https://github.com/rustls/rustls/releases/tag/v%2F0.23.48) & [Dirkjan Ochtman release summary](https://bsky.app/profile/djc.ochtman.nl/post/3n3s34tt4nk26) (Dec 3, 2026).
5. Tobias Bieniek / crates.io team, [crates.io: API changes for crate versions](https://blog.rust-lang.org/2026/12/18/crates-io-api-crate-versions/), Rust Blog (Dec 18, 2026).
