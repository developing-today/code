# Nix 2.30 vs. Lix 2.95 ("Kakigōri") & Cloudflare R2 Binary Caching with Attic (2026)

- **Slug**: `nix-lix-and-cloudflare-r2-binary-cache-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [patchelf 0.19 to 0.19.3 (Jun–Oct 2026): ldcache, PT_LOAD & Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
  - [Starter: Lix 2.95 Parser Hygiene & Attic/R2 Chunked Binary Cache for developing-today/code](./lix-295-parser-hygiene-and-attic-r2-cache-starter.md)

## Executive Summary

For reproducible multi-language toolchains (`Rust`, `Zig`, `Roc`, Android NDK, Wasm) in `developing-today/code`, the Nix ecosystem has bifurcated cleanly between **upstream Nix** (e.g., `nix-2.30.6`, October 13, 2026; [Nix 2.30.6 Releases](https://releases.nixos.org/?prefix=nix/nix-2.30.6/)) and **Lix `2.95` (_Kakigōri_, March 13 / 25, 2026)** ([Announcing Lix 2.95](https://lix.systems/blog/2026-03-25-lix-2.95-release/), [Lix 2.95 Manual](https://docs.lix.systems/manual/lix/stable/release-notes/rl-2.95.html)), while **Attic backed by Cloudflare R2** has become the standard zero-egress self-hosted binary cache pattern for CI/CD ([Attic Docker/R2 Config](https://gist.github.com/lostbean/c26176813d04e525f398d62d8c8be551), [stevedores-org/nix-cache](https://github.com/stevedores-org/nix-cache/blob/main/AGENTS.md)).

## Architectural Comparison: Upstream Nix vs. Lix 2.95 (Verified)

| Dimension                           | Upstream Nix (`2.30.x`)                                    | Lix `2.95` (_Kakigōri_)                                                                                                                                                                                                                                                                                                                   |
| ----------------------------------- | ---------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Core Implementation**             | C++ codebase                                               | C++ + new **`rust-monocrate`** (Rust interoperating with C++ via C ABI) + unified single shared library for Meson                                                                                                                                                                                                                         |
| **CA Derivations & `fetchClosure`** | Retains experimental `ca-derivations` & `fetch-closure`    | **Removed CA derivations and `fetch-closure` / `builtins.fetchClosure`** to cut maintenance debt                                                                                                                                                                                                                                          |
| **Language Strictness**             | Preserves legacy syntax quirks for backwards compatibility | Turns `ancient-let` & `rec-set-overrides` into hard parse errors; deprecates `broken-string-indentation`, `broken-string-escape`, `floating-without-zero` (`.123`), `rec-set-merges`, `rec-set-dynamic-attrs`, `or-as-identifier`, `tokens-no-whitespace`, and shadowing `null`/`true`/`false` (opt-in via `--extra-deprecated-features`) |
| **Daemon Cache Path**               | Legacy `/root/.cache/nix`                                  | Moved to **`/var/cache/nix`**, honoring systemd `CacheDirectory`                                                                                                                                                                                                                                                                          |

## Attic + Cloudflare R2 Binary Cache Design (Verified)

- **Why R2 + Attic Fits `developing-today/code`**: Standard S3 binary caches bill heavily on egress when GitHub Actions runners and homelab/developer laptops pull multi-gigabyte Rust/Zig/LLVM closures. **Cloudflare R2** eliminates egress fees, and **Attic** layers **content-defined NAR chunking** (e.g., `nar-size-threshold = 65536`, `min-size = 16384`, `avg-size = 65536`, `max-size = 262144`) + `zstd` compression + HS256 JWT tokens + automated garbage collection on top ([Attic Config](https://gist.github.com/lostbean/c26176813d04e525f398d62d8c8be551)).
- **Trade-Off vs. Direct `s3://` Store**: Direct `nix copy --to s3://...` requires zero server process, whereas Attic requires hosting a lightweight Rust server (monolithic or split API/GC) in exchange for cross-derivation chunk deduplication, per-cache RBAC tokens, and NAR signing.

## Relevance to `developing-today/code` (Cloudflare/Nix, CI, Homelab)

1. **Lint Flakes Against Lix `2.95` Deprecations**: Avoiding `ancient-let`, `floating-without-zero`, `rec-set-merges`, and `tokens-no-whitespace` keeps `developing-today/code`'s Nix flakes cleanly portable across both upstream Nix `2.30+` and Lix `2.95+`.
2. **Don't Depend on `fetch-closure` / CA Derivations for Portability**: Because Lix `2.95` removed `builtins.fetchClosure` and CA derivations, keeping our Nix flakes on standard input-addressed derivations guarantees both Nix and Lix contributors build identically.
3. **Chunked Attic + R2 Cache**: Ideal for caching `rustc`/LLVM/Roc/Android NDK toolchains across CI and homelab machines with zero R2 egress cost.

## Primary Citations

1. [Announcing Lix 2.95 “Kakigōri” (Lix Blog, Mar 25, 2026)](https://lix.systems/blog/2026-03-25-lix-2.95-release/) — `rust-monocrate`, unified shared library, `/var/cache/nix`, removal of `fetch-closure` & CA derivations, parser deprecations/errors.
2. [Lix 2.95 Reference Manual Release Notes (Mar 13, 2026)](https://docs.lix.systems/manual/lix/stable/release-notes/rl-2.95.html) — Official release timeline (`2.92`–`2.95.0`).
3. [Nix 2.30.6 Official Release Artifacts (nixos.org, Oct 13, 2026)](https://releases.nixos.org/?prefix=nix/nix-2.30.6/) — Upstream Nix 2.30 release line.
4. [Attic Nix Binary Cache with Cloudflare R2 (GitHub Gist)](https://gist.github.com/lostbean/c26176813d04e525f398d62d8c8be551) & [stevedores-org/nix-cache AGENTS.md](https://github.com/stevedores-org/nix-cache/blob/main/AGENTS.md) — Attic chunking parameters (`16 KB`–`256 KB`), `zstd`, HS256 auth, and R2 CI push pattern.
