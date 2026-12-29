# Lix 2.95 Parser Hygiene & Attic/R2 Chunked Binary Cache for `developing-today/code`

- **Slug**: `lix-295-parser-hygiene-and-attic-r2-cache-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Nix 2.30 vs. Lix 2.95 ("Kakigōri") & Cloudflare R2 Binary Caching with Attic (2026)](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
- **Related Articles**:
  - [patchelf 0.19 to 0.19.3 (Jun–Oct 2026): ldcache, PT_LOAD & Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)

## Executive Summary

Keeping `developing-today/code`'s Nix flake portable across **upstream CppNix (`2.30.x`)** and **Lix `2.95` ("Kakigōri")** while cutting CI build times for Rust, Zig, and Roc closures requires two complementary practices: (1) enforcing **strict Nix expression hygiene** so Lix's diverging deprecation warnings never silently break dual-evaluator portability, and (2) running a **self-hosted Attic (or its actively maintained Apache-2.0 fork, Atticus) binary cache backed by Cloudflare R2** with immutable FastCDC chunking (`16 KiB`–`256 KiB`) and `zstd` compression. Because Cloudflare R2 charges zero egress and Attic deduplicates globally at both the NAR and FastCDC chunk layers, incremental rebuilds of large Rust/Zig/Roc toolchains only upload and store changed chunks while keeping signing keys strictly server-side.

## 1. Architecture, History & Evolution

### Lix `2.95` ("Kakigōri", March 2026) vs. Upstream CppNix

**Lix `2.95`** (announced March 25, 2026 as Lix's sixth major release) continues Lix's focus on deterministic evaluation, parser/evaluator bugfixes, documentation, and ergonomics—such as promoting `log-format` to a persistent `nix.conf` setting ([Announcing Lix 2.95 Discussion, NixOS Discourse](https://discourse.nixos.org/t/announcing-lix-2-95-kakigori/76635)). Crucially, Lix maintainers explicitly noted in March 2026 that **Lix and CppNix ("OrigNix") no longer share language test suites or deprecation infrastructure**; cross-porting deprecations is now a ground-up re-implementation rather than patch cherry-picking.

### Attic (`zhaofengli/attic`) & Atticus (`matteo-pacini/atticus`)

**Attic** (introduced by Zhaofeng Li in January 2023; [NixOS Discourse Announcement](https://discourse.nixos.org/t/introducing-attic-a-self-hostable-nix-binary-cache-server/24343)) is a multi-tenant, self-hostable Nix binary cache written in Rust that stores compressed NARs and content-addressed chunks in any S3-compatible object store (notably **Cloudflare R2** for zero egress; [Deploying Attic on R2 + Fly.io](https://lgug2z.com/articles/deploying-a-cloudflare-r2-backed-nix-binary-cache-attic-on-fly-io/)) with metadata in SQLite or PostgreSQL. **Atticus** ([`matteo-pacini/atticus`](https://github.com/matteo-pacini/atticus), Apache-2.0) is a wire-compatible fork of Attic preserving full client/server interoperability while tightening JWT defaults (`HS256` >= 32 bytes or post-quantum `ML-DSA-44`, deprecating `RS256`) and expanding storage backends (S3/R2, GCS, Azure Blob).

## 2. Mechanics, Protocols & State Models

### Lix `2.95` Parser Hygiene & Evaluator Compatibility

- **Deprecation Visibility Gap**: As discussed by Lix contributors on NixOS Discourse, `abort-on-warn` (`abort-of-warn`) only halts evaluation on explicit `builtins.warn` calls—it does **not** turn Lix's parser/language deprecation warnings (`broken-string-indentation`, `rec-set-merges`, `ancient-let`, etc.) into hard CI failures ([Announcing Lix 2.95 Discussion](https://discourse.nixos.org/t/announcing-lix-2-95-kakigori/76635)). CI jobs checking flake portability under Lix `2.95` must therefore grep stderr for deprecation diagnostics rather than relying solely on exit codes.
- **Shared Store DB Contract**: Today, `/nix/var/nix/db/db.sqlite` remains the single source-of-truth SQLite database across CppNix and Lix with no known schema divergence as of April 2026—everything else under `/nix/var` (outside `nix-env` state) can be reconstructed. However, Lix maintainers explicitly warn that future CppNix schema changes could break cross-fork switching on the same host ([Announcing Lix 2.95 Discussion](https://discourse.nixos.org/t/announcing-lix-2-95-kakigori/76635)).

### Attic / Atticus Two-Level Deduplication & Split-Mode Architecture

| Component / Setting                | Default / Recommended Value                                                              | Operational Effect                                                                              |
| :--------------------------------- | :--------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------- |
| **Deduplication Level 1 (NAR)**    | Global content-addressed NAR Store                                                       | Exact store-path matches across tenants skip chunking and upload immediately                    |
| **Deduplication Level 2 (Chunks)** | **FastCDC** (`nar-size-threshold = 65536`, `min = 16384`, `avg = 65536`, `max = 262144`) | Splits large NARs (Rust/Zig/Roc binaries) into 16–256 KiB chunks stored once globally           |
| **Compression**                    | `zstd` (default; `brotli` / `xz` optional)                                               | Fast decompression for CI cold pulls; strong ratio on LLVM/Rust debug/archive payloads          |
| **Signing Model**                  | Managed server-side on-the-fly signing                                                   | CI pushers hold scoped upload tokens only—never the cache's private signing key                 |
| **Database Backend**               | PostgreSQL (production) / SQLite (single-node)                                           | Enables horizontal replication of stateless API nodes                                           |
| **Process Split (`--mode`)**       | `api-server` (stateless, replicated) + `garbage-collector` (singleton)                   | Prevents concurrent GC races; default GC interval 12h with LRU retention (`--retention-period`) |

_Sources_: [Introducing Attic](https://discourse.nixos.org/t/introducing-attic-a-self-hostable-nix-binary-cache-server/24343), [Attic R2 Deployment](https://lgug2z.com/articles/deploying-a-cloudflare-r2-backed-nix-binary-cache-attic-on-fly-io/), and [Atticus Documentation](https://github.com/matteo-pacini/atticus).

## 3. Failure Modes & Operational Gotchas

1. **Chunk-Parameter Drift Destroys Deduplication**: Both Attic and Atticus warn that changing `[chunking]` thresholds (`min-size`, `avg-size`, `max-size`) on an active cache shifts FastCDC cut points so newly uploaded chunks no longer align with historical chunks, temporarily collapsing deduplication ratios until old entries expire via GC ([Atticus Docs](https://github.com/matteo-pacini/atticus)). Lock `[chunking]` parameters once at bootstrap.
2. **Replicating the Garbage Collector**: Running multiple `atticd` replicas in monolithic mode or replicating `--mode garbage-collector` causes conflicting GC sweeps; production deployments must isolate a single GC runner (or cron `--mode garbage-collector-once`) alongside stateless `api-server` replicas ([Introducing Attic](https://discourse.nixos.org/t/introducing-attic-a-self-hostable-nix-binary-cache-server/24343); [Atticus Docs](https://github.com/matteo-pacini/atticus)).
3. **JWT Key Rotation Outage**: Editing `[jwt]` settings invalidates all existing CI push/pull tokens immediately unless the previous key is retained under `[[jwt.also-verify]]` during rollover ([Atticus Docs](https://github.com/matteo-pacini/atticus)).
4. **R2 Small-Object Class A Operation Amplification**: Setting `min-size` / `avg-size` too small (e.g., 4–8 KiB) multiplies S3/R2 `PUT` (Class A) request counts on multi-gigabyte closures. Keeping `nar-size-threshold = 65536`, `min-size = 16384`, `avg-size = 65536`, and `max-size = 262144` balances deduplication on Rust/Zig incremental artifacts against R2 Class A request overhead ([Attic R2 Deployment](https://lgug2z.com/articles/deploying-a-cloudflare-r2-backed-nix-binary-cache-attic-on-fly-io/)).
5. **Cross-Fork `/nix/var/nix/db/db.sqlite` Risk**: Switching a persistent CI runner back and forth between CppNix and Lix without resetting the Nix store risks silent breakage if either upstream alters SQLite schema tables ([Announcing Lix 2.95 Discussion](https://discourse.nixos.org/t/announcing-lix-2-95-kakigori/76635)). Pin one evaluator per runner image and run Lix `2.95` checks in an isolated ephemeral CI job.

## 4. Benchmarks, Performance & Cross-Platform / Wasm / Android Implications

- **Rust + Zig + Roc Closure Characteristics**: `developing-today/code` toolchains bundle large static libraries (`rustc`, LLVM, `zig`, `roc`, Android NDK `r29`, `wasm32` sysroots). Because NAR-level deduplication skips re-uploading unchanged store paths completely and FastCDC chunking isolates changed `.rlib`/object sections inside rebuilt workspace derivations, Attic/R2 slashes both CI upload bandwidth and R2 storage footprint—while R2's `$0` egress eliminates download bills when dozens of `Fleet` runners, macOS `aarch64` laptops, and Android/Wasm cross-compile jobs pull closures concurrently.
- **Cross-Platform Binary Coverage**: Both Attic and Atticus serve architecture-agnostic Nix store paths (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, plus cross-compiled `wasm32-unknown-unknown` and `aarch64-linux-android` outputs) from the same global chunk store without platform-specific server logic.

## 5. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - Lix `2.95` ("Kakigōri") shipped March 25, 2026 with persistent `log-format` configuration; Lix and CppNix no longer share language test suites or deprecation machinery, and `abort-of-warn` does not abort on parser deprecation warnings ([Announcing Lix 2.95 Discussion](https://discourse.nixos.org/t/announcing-lix-2-95-kakigori/76635)).
  - Attic performs two-level global deduplication (NAR + FastCDC chunks, default `nar-size-threshold = 65536`, `min-size = 16384`, `avg-size = 65536`, `max-size = 262144`), on-the-fly managed signing, S3/R2 storage, LRU garbage collection, and split `api-server` / `garbage-collector` modes ([Introducing Attic](https://discourse.nixos.org/t/introducing-attic-a-self-hostable-nix-binary-cache-server/24343); [Attic R2 Deployment](https://lgug2z.com/articles/deploying-a-cloudflare-r2-backed-nix-binary-cache-attic-on-fly-io/)).
  - Atticus is an Apache-2.0 wire-compatible fork of Attic adding `ML-DSA-44` JWT signing, `[[jwt.also-verify]]` zero-downtime key rotation, and GCS/Azure backends ([Atticus GitHub](https://github.com/matteo-pacini/atticus)).
- **Vendor / Author Claims**:
  - Attic's original announcement explicitly caveat-tagged early versions as an evolving prototype where APIs or database resets could occur, whereas Atticus positions itself as hardening security defaults and performance fixes on the same protocol ([Introducing Attic](https://discourse.nixos.org/t/introducing-attic-a-self-hostable-nix-binary-cache-server/24343); [Atticus GitHub](https://github.com/matteo-pacini/atticus)).
- **Speculation / Open Validation**:
  - Actual `lix 2.95` stderr warning count across `developing-today/code`'s current `flake.nix` tree and measured deduplication ratio + cold-pull wall-clock time on our Rust + Zig + Roc closures at `16 KiB`–`256 KiB` FastCDC chunking over Cloudflare R2 have not yet been benchmarked live in CI.

## 6. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` (CI/CD & Homelab Infrastructure)**: **Run an ephemeral Lix `2.95` flake-eval lint job** (scanning stderr for parser deprecations) alongside the pinned primary evaluator, and deploy **Attic or Atticus in split `api-server` + singleton `garbage-collector` mode backed by PostgreSQL + Cloudflare R2** with locked `[chunking]` defaults (`16 KiB`–`256 KiB`, `zstd`) and scoped CI upload tokens.
- **`id`, `Roc` & `Launchpad`**: Shared R2 binary caching directly accelerates local dev shells and CI builds for `id` (Rust + Wasm + Android NDK `r29` UniFFI), `Roc` (Zig/Rust arcade hosts), and `Launchpad` (static/Wasm bundles) with zero R2 egress fees.
- **`Super`**: Reuses the same `Fleet` R2 cache to hydrate container/service derivations deterministically across homelab and cloud runners.

## 7. Primary Citations

1. [NixOS Discourse — Announcing Lix 2.95 "Kakigōri" & CppNix Divergence Discussion (Mar–Apr 2026)](https://discourse.nixos.org/t/announcing-lix-2-95-kakigori/76635)
2. [NixOS Discourse — Introducing Attic, a Self-Hostable Nix Binary Cache Server (Zhaofeng Li, Jan 2023)](https://discourse.nixos.org/t/introducing-attic-a-self-hostable-nix-binary-cache-server/24343)
3. [lgug2z — Deploying a Cloudflare R2-Backed Nix Binary Cache (Attic) on Fly.io (Jan 2024)](https://lgug2z.com/articles/deploying-a-cloudflare-r2-backed-nix-binary-cache-attic-on-fly-io/)
4. [matteo-pacini/atticus — Multi-Tenant Nix Binary Cache Fork of Attic (GitHub)](https://github.com/matteo-pacini/atticus)
