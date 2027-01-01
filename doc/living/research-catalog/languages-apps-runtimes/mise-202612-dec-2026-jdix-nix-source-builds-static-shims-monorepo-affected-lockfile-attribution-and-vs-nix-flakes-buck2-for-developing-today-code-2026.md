# `mise` (`jdx/mise` `v2026.12.1`–`v2026.12.22`, Dec 2026): `jdix 1.7` Nix Source Builds, `0.71 ms` Static Shims, Monorepo `--affected` Lockfile Attribution, `mise.lock` Cooldowns, and vs. Nix Flakes + `Buck2` for `developing-today/code`

- **Category**: Languages, Apps & Runtimes (`languages-apps-runtimes`, Research Library Lane 3)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane3-b204-v1`
- **Refs**: `#20785`

---

## Executive Summary

**`mise-en-place`** ([`jdx/mise`](https://github.com/jdx/mise), MIT-licensed Rust dev-tool manager, environment manager, and task runner; source-build MSRV Rust `1.97+` as of `v2026.12.1`) shipped a rapid December 2026 release wave culminating in **`v2026.12.22`** (released `2026-12-30`, [`jdx/mise` Releases](https://github.com/jdx/mise/releases), [NewReleases.io mirror](https://newreleases.io/project/github/jdx/mise/release/v2026.12.22)). Rather than competing solely with `asdf` or `direnv`, late-2026 `mise` now spans three domains directly adjacent to `developing-today/code`:

1. **Experimental `nix:` Backend on `jdix 1.7.0` (`#17593`, `#17808`, `#17849`, `#17896`)**: Supports local Nix source builds (`build = true`, including unfree packages with license disclosure), raises the macOS local-build input ceiling from ~`1,000` to ~`3,500` inputs, detects macOS nightly `/tmp` cleanup corruption, adds `mise nix store gc` across Btrfs/ZFS/F2FS/tmpfs, and caches unchanged flake shells (`#17852`, `#17899`).
2. **Experimental Static Shims (`#17779`) & Monorepo Scaling Fix (`0ac5155`)**: Opt-in `shim = "static"` bypasses `mise` startup for global tools—cutting `rg --version` on Linux from **`13.3 ms` to `0.71 ms` (~18.7x faster)**—while eliminating an $O(N^2)$ monorepo task-reloading bug cut `mise run -n` on a 200-task M4 Pro monorepo from **`9.90s` to `0.34s` (~29x faster)** ([`jdx/mise` commit `0ac5155`](https://entire.com/gh/jdx/mise/commit/0ac5155f1c995ab746571f334d6a523b490f0fb8)).
3. **Monorepo `--affected` Lockfile Attribution (`v2026.12.1`, `#16350`–`#16354`)**: Attributes changes inside `Cargo.lock`, `uv.lock`, `pnpm-lock.yaml`, and `go.work` to only the affected workspace members and their transitive dependents, emitting structured task graphs via `--affected-json` (`#16351`).
4. **Supply-Chain Lockfile Hardening (`mise.lock`)**: Enforces checksum + provenance pinning (rejecting silent artifact re-uploads), `--minimum-release-age` cooldown filtering, symlink-escape guards on lockfile writes, and a `2027.6.0` rollout to unified monorepo root lockfiles ([`mise.jdx.dev/dev-tools/mise-lock.html`](https://mise.jdx.dev/dev-tools/mise-lock.html)).

For `developing-today/code`, **Nix Flakes + `crane` + Cloudflare R2** remain the canonical hermetic build and CI substrate, while `mise 2026.12.x` offers a compelling optional developer-ergonomics layer (especially for non-Nix contributors, Android `adb`/`fastboot` provisioning, and lightweight `--affected` CI planning) provided its experimental boundaries and coding-agent secret-redaction rules are respected.

---

## 1. Architecture & December 2026 Evolution

`mise` unifies three traditionally separate layers—tool version resolution (`aqua`, `cargo-binstall`, `ubi`, `npm`, `pypi`, and experimental `nix:` via `jdix`), scoped environment variables (`[env]` + shell hooks/shims), and a DAG-aware monorepo task runner (`//path:task`, `:task`).

| Subsystem                       | Prior State (`< 2026.12`)                                           | Late-2026 State (`v2026.12.1`–`v2026.12.22`)                                                                                                                                            | Operational Impact                                                                  |
| :------------------------------ | :------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------- |
| **Shim Dispatch**               | Every shim invocation spawned `mise` (~`13.3 ms` overhead on Linux) | Experimental `shim = "static"` (`#17779`) emits a thin direct wrapper (`0.71 ms` for `rg --version` on Linux; Unix-only, non-script tools)                                              | Near-zero shell latency for global CLI tools without losing per-project overrides   |
| **Monorepo Task Planning**      | Lockfile edits triggered full-repo runs; $O(N^2)$ task-list reloads | Transitive `Cargo.lock` / `uv.lock` / `go.work` / `pnpm-lock.yaml` attribution (`#16350`, `#16348`); `--affected-json` (`#16351`); $O(1)$ task-list load (`9.90s` → `0.34s`, `0ac5155`) | Viable CI planner for multi-language workspaces without standing up Bazel/Buck2     |
| **Experimental `nix:` Backend** | `jdix 1.6.0`; cache-only; ~1,000-input macOS ceiling                | `jdix 1.7.0` (`#17593`); `build = true` local builds (`#17808`); ~3,500 macOS inputs; `mise nix store gc` (`#17849`); cached flake shells (`#17852`)                                    | Bridges `mise.toml` workflows to `nixpkgs` / flakes without full Nix CLI ergonomics |
| **Lockfile & Supply Chain**     | Per-subproject lockfiles; manual updates                            | Root monorepo lockfile rollout (`2026.12.0` warn → `2027.6.0` default); `--minimum-release-age`; provenance mismatch hard-fail; `mise deps upgrade` for GitHub/GitLab/Forgejo/Gitea     | Stronger supply-chain parity with `cargo-deny` / Cargo `min-publish-age`            |

_Verification note_: All PR numbers, benchmarks (`13.3 ms` → `0.71 ms`; `9.90s` → `0.34s`), and version schedules (`2027.6.0`) are verified directly from [`jdx/mise` Releases](https://github.com/jdx/mise/releases), [YADOC `mise 2026.12.1` release notes](https://rwatcher.yadoc.fr/components/85c3a1f7-4c9a-4166-900c-0eb1ca8bd6c9/99e6fbcd-ee84-44df-bd51-b87fb755e126), [`jdx/mise` commit `0ac5155`](https://entire.com/gh/jdx/mise/commit/0ac5155f1c995ab746571f334d6a523b490f0fb8), and [`mise.jdx.dev`](https://mise.jdx.dev/dev-tools/mise-lock.html).

---

## 2. Deep Dive: Monorepo `--affected`, `mise.lock`, and `jdix 1.7`

### 2.1 Precision `--affected` Selection Without a Full Build Graph

In `v2026.12.1`, `mise run --affected` parses ecosystem lockfiles (`Cargo.lock`, `uv.lock`, `pnpm-lock.yaml`) and workspace manifests (`Cargo.toml`, `pyproject.toml`, `go.work`/`go.mod` `require` directives including `// indirect`) to select only the workspace members impacted by a bumped dependency and their transitive dependents (`#16350`, `#16348`). When attribution is ambiguous (new/deleted lockfile, member added/removed, non-package metadata edit), it safely falls back to selecting all projects of **that ecosystem only** rather than the entire monorepo. Paired with `[monorepo].affected_ignore` (e.g., `["README.md", "docs/**/*.md"]`) and local `include = [...]` config tracking (`#16352`, `#16354`), this gives Rust + Go + Python + JS monorepos a low-friction CI filter.

### 2.2 `mise.lock` Trust & Cooldown Mechanics

Per [`mise.jdx.dev/dev-tools/mise-lock.html`](https://mise.jdx.dev/dev-tools/mise-lock.html), `mise.lock` is explicitly a **security trust input**:

- When an entry records both a checksum and provenance (e.g., Sigstore / GitHub Attestation), `mise install` verifies the checksum on every download and skips re-running provenance verification—meaning **PR reviewers must audit `mise.lock` diffs** just like `flake.lock` or `Cargo.lock`.
- If an upstream release tag is silently re-uploaded with different bytes and `mise` cannot establish equivalent provenance, `mise lock` refuses to overwrite the entry.
- `mise lock --minimum-release-age 90d` filters floating version requests (`node = "24"`, `latest`) by age while preserving already-locked entries so cooldowns never trigger accidental downgrades.

### 2.3 Failure Modes & Operational Caveats (`v2026.12.22`)

1. **Unencrypted Coding-Agent `[env]` Cache (`#17726`, `#17778`)**: The Claude Code, OpenCode, and Pi `mise` plugins cache resolved `[env]` maps on disk (user-readable, **unencrypted**) until inputs change. Any secret in `[env]` _must_ carry `redact = true` to avoid plaintext disk persistence.
2. **Nix Lockfile Version Skew (`#17872`)**: `v2026.12.22` includes `nixpkgs` man pages in newly locked entries; teammates running older `mise` versions will silently drop those entries on plain `mise install`, forcing synchronized `mise` upgrades across shared repos.
3. **Static Shim Boundaries (`#17779`)**: Static shims are Unix-only (unavailable on Windows), unsupported for script-based tools or tools requiring `mise`-injected environment variables, and require `mise reshim` after config edits.
4. **`mise ls --monorepo` Cache-Key Trap**: Per [`mise.jdx.dev/tasks/monorepo.html`](https://mise.jdx.dev/tasks/monorepo.html), `mise ls --monorepo` omits a root tool version if every subproject overrides it, even though `mise install` still installs it—so `mise ls --monorepo` must never be hashed alone as a CI cache key.
5. **Experimental `nix:` Disk Footprint**: Local `nix:` builds (`build = true`) can consume multiple gigabytes; teams must schedule `mise nix store gc` (or `--now --dry-run`) on CI runners.

---

## 3. Comparative Matrix: `mise 2026.12.22` vs. Nix Flakes, `Buck2`, and `dotslash`

| Dimension                   | `mise` (`v2026.12.22`)                                      | Nix Flakes + `crane` + R2                                     | Meta `Buck2`                                      | Meta `dotslash` (`0.5.9`)                     |
| :-------------------------- | :---------------------------------------------------------- | :------------------------------------------------------------ | :------------------------------------------------ | :-------------------------------------------- |
| **Primary Strength**        | Fast polyglot dev-tool + env + monorepo task orchestration  | Full transitive-closure hermeticity + NAR binary cache        | Fine-grained DICE incremental build graph + REAPI | Zero-dependency git-committed binary pointers |
| **Hermetic C/System Libs**  | Partial (via experimental `nix:` / `jdix 1.7`)              | **Complete** (exact `glibc`/`musl`/`LLVM`/`OpenBLAS` closure) | High (when paired with Nix/toolchains)            | None (relies on host ABI / static binaries)   |
| **Monorepo `--affected`**   | Built-in (`Cargo.lock`, `uv.lock`, `go.work`, `pnpm`)       | External (`nix-eval-jobs` / path filters)                     | Native target-graph query (`buck2 targets`)       | N/A                                           |
| **Windows / macOS / Linux** | Native Rust binary; Windows container daemons (`2026.12.1`) | Linux + macOS native; Windows via WSL2                        | Linux + macOS + Windows                           | Linux + macOS + Windows                       |
| **License & Source MSRV**   | MIT (Rust `1.97+`)                                          | LGPL-2.1 (Nix) / MIT (`crane`)                                | MIT / Apache-2.0                                  | MIT / Apache-2.0                              |

---

## 4. Cross-Platform, Wasm & Android Implications

- **Android (`id` mobile app)**: `v2026.12.22` added `android-platform-tools` (`adb` and `fastboot`) directly to the core `mise` registry (`#17804`), simplifying non-Nix developer setup for sideloading and debugging `id` Android builds, though NDK r30/r31 + Gradle/AGP 9.6 remain managed via Gradle/Nix rather than `mise`.
- **Windows & macOS**: Container daemons work on Windows as of `v2026.12.1` (`#16347`), `eza` switched to the `aqua` backend on Windows x64 (`#17804`), and macOS `jdix 1.7.0` fixes large-input Nix builds (~3,500 inputs) and `/tmp` cleanup races (`#17593`).
- **Wasm**: `mise` is a host CLI orchestrator (installing `wasm-tools`, `wasmtime`, `cargo-component`, or `roc` toolchains via `aqua`/`cargo-binstall`), not a Wasm runtime.

---

## 5. Concrete Relevance & Actionable Recommendations for `developing-today/code`

1. **Keep Nix Flakes + `crane` + Cloudflare R2 as the Source of Truth**: Do not migrate `developing-today/code`'s canonical CI or `fleet`/`launchpad` production builds from Nix Flakes to `mise`'s experimental `jdix` backend—`jdix` is still experimental and lacks R2 `narinfo` signing integration maturity compared to native Nix/Lix + `crane 0.24.0`.
2. **Enforce `redact = true` If Using `mise` With Coding Agents**: If Drew or contributors use `mise` alongside Claude Code / OpenCode / Pi plugins, audit `[env]` blocks so API keys and tokens are marked `redact = true` (`#17726`, `#17778`).
3. **Evaluate `mise run --affected --affected-json` as a Lightweight Monorepo Filter**: For multi-language helper scripts or non-Nix contributor tasks spanning Rust (`Cargo.lock`), Python (`uv.lock`), and JS (`pnpm-lock.yaml`), `mise 2026.12.22` provides zero-setup lockfile attribution without Buck2's migration cost.
4. **Standardize on Root Lockfiles Early (`[monorepo] lockfile = true`)**: Any future `mise.toml` adoption in a monorepo should set `[monorepo] lockfile = true` and `--minimum-release-age` from day one to align with `mise`'s `2027.6.0` default switch.

---

## 6. Newly Queued Related Items (Lane 3 Follow-Ups)

- **`jdix` (`1.6.0` → `1.7.0`) Pure-Rust/Embedded Nix Store Engine**: Inspect how `jdix` evaluates and realizes Nix derivations inside `mise` compared to `snix` (`castore`/NAR bridge) and `Lix`.
- **Meta `dotslash 0.5.9` Deep-Dive**: Content-addressed executable pointer files (`SHA-256`/`BLAKE3`), custom R2/S3 fetchers, and offline caching vs. `mise.lock` and Nix.
- **`cargo-binstall` + `aqua` Registry Provenance Convergence**: Tracking shared Sigstore/TUF/GitHub Attestation verification across `mise`, `aqua`, and `cargo-binstall 1.31.0`.

---

## 7. Primary Citations & Sibling Cross-Links

### Primary External Sources

- [`jdx/mise` GitHub Repository](https://github.com/jdx/mise) & [`jdx/mise` Releases (`v2026.12.22`, Dec 30, 2026)](https://github.com/jdx/mise/releases)
- [NewReleases.io: `jdx/mise v2026.12.22` Full Release Notes](https://newreleases.io/project/github/jdx/mise/release/v2026.12.22)
- [YADOC Release Watcher: `mise-en-place 2026.12.1` (`--affected`, Windows container daemons, Rust 1.97 MSRV)](https://rwatcher.yadoc.fr/components/85c3a1f7-4c9a-4166-900c-0eb1ca8bd6c9/99e6fbcd-ee84-44df-bd51-b87fb755e126)
- [`jdx/mise` Commit `0ac5155` (Monorepo Task-List Reloading Fix: `9.90s` → `0.34s`)](https://entire.com/gh/jdx/mise/commit/0ac5155f1c995ab746571f334d6a523b490f0fb8)
- [`mise.jdx.dev`: Lockfile (`mise.lock`), Provenance, `--minimum-release-age`, and `2027.6.0` Monorepo Rollout](https://mise.jdx.dev/dev-tools/mise-lock.html)
- [`mise.jdx.dev`: Monorepo Tasks & Config Roots](https://mise.jdx.dev/tasks/monorepo.html)

### Sibling Cross-Links (`doc/living/research-catalog/languages-apps-runtimes/`)

- [`cargo-binstall 1.29`–`1.31.0` (Dec 2026): Post-Quantum Signing, GitHub Attestations + TUF, ZIP Hardening, and `glibc 2.36` Probing](./cargo-binstall-129-to-131-dec-2026-post-quantum-signing-github-attestations-tuf-zip-hardening-glibc236-probing-and-vs-dotslash-mise-nix-r2-for-developing-today-code-2026.md)
- [Nix, Lix, and Cloudflare R2 Binary Cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
- [`Snix` (2025–2026): Rust Nix Evaluator, `castore` Merkle Blobstore, and vs. Lix/CppNix](./snix-2025-to-2026-rust-nix-evaluator-castore-merkle-blobstore-nar-bridge-fuse-virtiofs-and-vs-lix-cppnix-for-r2-cache-fleet-and-launchpad-2026.md)
- [`crane 0.21`–`0.24.0`: Nix Incremental Rust Builds, `buildDepsOnly`, `use_zstd`, and Hakari R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
- [Meta `Buck2` (2025–2026): Rust DICE Incremental Engine, BXL, Reindeer, REAPI, and Nix Flakes](./meta-buck2-2025-2026-rust-dice-incremental-engine-bxl-reindeer-reapi-nix-flake-and-vs-bazel-cargo-sccache-for-developing-today-code-2026.md)
- [`dist` (`axodotdev/cargo-dist`, `0.29.0`–`0.34.0`) vs. Nix + Cloudflare R2](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)
