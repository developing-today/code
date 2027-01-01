# Meta DotSlash (`v0.5.9`, 2025–2026) — Rust `#!/usr/bin/env dotslash` Executable Launcher, BLAKE3/SHA-256 Verification, Providers, macOS Universal Rosetta Affinity, and vs. `mise`, `cargo-binstall`, and Nix + R2

- **Catalog Lane**: `languages-apps-runtimes` (Research Library Lane 3)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Semi-annual (next refresh: `2027-06-30`)
- **Tracking**: `Refs #20785`
- **Primary Targets**: `developing-today/code` (checked-in zero-bloat CLI/toolchain shims for non-Nix contributors and CI), `id` / `Roc` / `Launchpad` (cross-platform binary distribution without Git LFS or multi-GB machine provisioning), Cloudflare R2 (static `http` provider backing store for private/public release artifacts)

---

## 1. Executive Summary

**DotSlash** ([`facebook/dotslash`](https://github.com/facebook/dotslash), dual-licensed **MIT / Apache-2.0**, latest release **`v0.5.9`** on April 9, 2026) is Meta's lightweight Rust command-line launcher designed to solve a narrow, pervasive DevInfra problem: **how to commit a version-pinned, cross-platform executable into a Git or Sapling repository without committing megabytes of binaries, paying Git LFS overhead, or pre-installing tens of gigabytes of unused tools on every developer machine** ([Engineering at Meta, Feb 6, 2024](https://engineering.fb.com/2024/02/06/developer-tools/dotslash-simplified-executable-deployment/); [GitHub Releases](https://github.com/facebook/dotslash/releases)).

A DotSlash file is a small, executable JSON manifest prefixed with `#!/usr/bin/env dotslash`. When invoked (`./tool --version`), the OS hands the file to `dotslash`, which selects the current platform's artifact entry, checks its local cache, lazily downloads and unpacks the archive on first run, cryptographically verifies **size + BLAKE3 (default) or SHA-256 digest**, and `exec`s the real binary with zero wrapper overhead on subsequent runs.

For **`developing-today/code`**, DotSlash is **not** a replacement for Nix's full dependency graph (`flake.nix` + Cloudflare R2 binary cache), but it is an unusually clean **last-mile companion** for pinning prebuilt cross-platform CLIs (e.g., `buck2`, `buf`, `roc`, `zig`, `hermes`, or internal `id`/`Launchpad` release binaries) on macOS, Linux, and Windows machines where Nix isn't installed—especially because its `http` provider can point directly at immutable Cloudflare R2 URLs alongside GitHub Releases.

---

## 2. Architecture, Manifest Schema & Execution Model

### 2.1 How Execution Works

1. **Shebang Dispatch (`#!/usr/bin/env dotslash`)**: On macOS and Linux, executing `./node --version` invokes `dotslash ./node --version`. On Windows (where `#!` is not natively interpreted by `CreateProcess`), users invoke `dotslash.exe <file>` or ship thin wrappers / `npx fb-dotslash` ([DotSlash Installation Docs](https://dotslash-cli.com/docs/installation/)).
2. **Manifest Fields**: Each platform key (e.g., `macos-aarch64`, `macos-x86_64`, `linux-x86_64`, `linux-aarch64`, `windows-x86_64`) declares:
   - **`size`**: Exact byte length of the downloaded artifact.
   - **`hash` & `digest`**: `"blake3"` (default) or `"sha256"`, verified before extraction/execution ([`dotslash-publish-release` docs](https://meta.github.io/dotslash-publish-release/)).
   - **`format`**: Compression/archive format (`tar.gz`, `tar.zst`, `zst`, `gz`, `zip`, or `null` for raw uncompressed executables).
   - **`path`**: Relative path to the executable inside the unpacked archive (enabling adjacent `.dll`s on Windows or Node.js/Python script trees to unpack intact alongside the entrypoint).
   - **`providers`**: Ordered list of artifact sources tried in sequence—built-in **`http`** (default) and **`github-release`** (shells out to `gh release download` using the user's `gh auth login` credentials for private repositories). Meta internally uses a proprietary `meta-cas` provider that is not open-sourced ([Engineering at Meta](https://engineering.fb.com/2024/02/06/developer-tools/dotslash-simplified-executable-deployment/)).
   - **`arg0` & `readonly`**: Optional `argv[0]` override and read-only cache extraction controls.
3. **Shared Archive Deduplication**: Multiple DotSlash files (for example, `hermes` and `hdb`, or `node` and `npm`) can reference the **exact same archive digest** while specifying different `path` values. DotSlash fetches and unpacks the archive once into its cache and reuses it across all sibling commands.

### 2.2 Binary Footprint & Packaging (`v0.5.9`, Apr 2026)

DotSlash itself is intentionally tiny so it can be installed everywhere without friction:

- **Linux `musl` static builds (`v0.5.9`)**: **`736 KB`** (`aarch64`) and **`821 KB`** (`x86_64`) compressed `.tar.gz` ([GitHub Releases](https://github.com/facebook/dotslash/releases)).
- **macOS**: Single-arch builds are `585 KB` (`arm64`) / `698 KB` (`x86_64`), while the recommended **Universal Binary** (`lipo`-merged `dotslash-macos.tar.gz`) is **`1.25 MB`**.
- **Distribution channels**: Prebuilt GitHub Releases, `cargo install dotslash`, `scoop install dotslash` (Windows), `npm install --save fb-dotslash` / `npx fb-dotslash` (exposing `node_modules/.bin/dotslash` and a programmatic Node API), DevContainer feature (`ghcr.io/meta/devcontainers/features/dotslash:latest`), and GitHub Action (`facebook/install-dotslash`).

### 2.3 Automated CI Generation (`facebook/dotslash-publish-release@v1`)

Meta ships [`facebook/dotslash-publish-release`](https://github.com/facebook/dotslash-publish-release) to run in a `workflow_run` job right after primary release artifacts are uploaded. Driven by a repo-local JSON config (`regex`/`name` asset matching per platform), it computes BLAKE3/SHA-256 digests, attaches optional CI build metadata (repo, commit SHA, run ID, workflow name, actor, timestamp, job URL), and uploads one DotSlash file per executable onto the GitHub Release ([DotSlash GitHub Docs](https://dotslash-cli.com/docs/github/)).

---

## 3. Design Trade-Offs & Comparison vs. `mise`, `cargo-binstall`, and Nix + R2

| Dimension                          | Meta `dotslash` (`v0.5.9`)                                                                                                | `jdx/mise` (`v2026.12.x`)                                                                | `cargo-binstall` (`1.31`)                                                                 | Nix Flakes + Cloudflare R2                                                              |
| :--------------------------------- | :------------------------------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- |
| **Core Model**                     | Checked-in executable manifest (`#!/usr/bin/env dotslash`) lazily fetches & `exec`s a single artifact                     | Polyglot runtime/tool version manager (`mise.toml`, shims, PATH activation, task runner) | Rust crate prebuilt binary installer with Sigstore/PQ signing & `cargo install` fallback  | Full hermetic dependency graph, reproducible builds, and content-addressed `/nix/store` |
| **Granularity**                    | Per-executable file (zero global PATH mutation; two tools in one repo can even pin different versions side-by-side)       | Per-directory/project environment (`PATH` + env vars)                                    | Global/local Cargo bin directory                                                          | Per-derivation closure (shared libraries, headers, compilers, system tools)             |
| **Integrity Model**                | Mandatory exact `size` + **BLAKE3 / SHA-256** digest checked into Git                                                     | Lockfile checksums + registry/GitHub Attestations (opt-in/backend-dependent)             | GitHub Attestations / TUF / minisign / PQ signing (no repo-checked-in hash unless locked) | Cryptographic NAR hashes + signed binary cache (`nix-store` signatures)                 |
| **Dynamic Library / ABI Handling** | **None** beyond bundling `.dll`/`.so` inside the archive; Linux binaries must target static `musl` or a low `glibc` floor | Backend-dependent (precompiled binaries still face `glibc`/dynamic-link host mismatch)   | Probes host `glibc` (e.g., `glibc 2.36`) to pick compatible prebuilt target               | **Complete** (`patchelf` / RPATH isolation, exact `glibc` & OpenBLAS/LLVM closures)     |
| **Windows & Non-Nix Friction**     | Very low (`~700 KB`–`1.25 MB` single binary, Scoop, `fb-dotslash` npm)                                                    | Low (native Windows support, single Rust binary)                                         | Low (where Rust/Cargo is present)                                                         | High on native Windows (requires WSL2)                                                  |
| **Private Artifact Hosting**       | Built-in `github-release` (`gh` CLI auth) or signed/private `http` URLs (e.g., Cloudflare R2)                             | GitHub token / custom registries / HTTP backends                                         | GitHub Releases / custom `binstall` metadata                                              | Native S3/R2 Nix binary cache (`attic` / `nix copy`)                                    |

---

## 4. Failure Modes, Platform Quirks & Security Boundaries

1. **macOS Rosetta 2 Architecture Mismatch**: Meta explicitly warns against installing a single-arch `dotslash` binary on Apple Silicon (including via `cargo install dotslash`, which does not build a universal binary). If an `x86_64` parent process running under Rosetta 2 spawns a single-arch `arm64` `dotslash`, DotSlash will resolve the `macos-aarch64` artifact—potentially breaking parent/child ABI assumptions (e.g., native Node addons or dynamic libraries). Running the **Universal Binary** ensures macOS selects the slice matching the parent process ([DotSlash Installation Docs](https://dotslash-cli.com/docs/installation/)).
2. **macOS Gatekeeper Quarantine**: Downloading the `dotslash` release tarball via a web browser attaches `com.apple.quarantine`, causing macOS to block execution until stripped with `xattr -r -d com.apple.quarantine`. CLI fetches (`curl -LSfs`) avoid the quarantine xattr.
3. **No Shared-Library Isolation (Dynamic Linking Floor)**: Because DotSlash simply unpacks an archive and `exec`s it against the host OS, Linux binaries distributed via DotSlash fail on older distros or Alpine/NixOS if dynamically linked against a newer `glibc` or unbundled `.so` (such as `libopenblas.so`). For Linux portability, DotSlash artifacts should be statically linked (`musl` or `cargo-zigbuild` pinned to an old `glibc` floor) or ship self-contained `.so` trees with `$ORIGIN` `RPATH`.
4. **Windows Shebang Gap**: Windows does not execute `#!/usr/bin/env dotslash` files natively from `cmd.exe` or PowerShell without invoking `dotslash.exe <file>` (or pairing with a `.cmd`/`.ps1` shim or `fb-dotslash` npm wrapper).
5. **Android / Wasm Applicability**: DotSlash targets desktop/CI developer hosts (Linux, macOS, Windows); it is **not** a runtime loader for Android apps (where W^X / SELinux prohibit downloading and executing native binaries from app data directories on modern Android API levels) or browser Wasm sandboxes. However, it _is_ well-suited for pinning Android NDK / `cargo-ndk` / `roc` / `wasm-tools` host build binaries in CI and developer repos.

---

## 5. Concrete Relevance to Our Projects (`developing-today/code`, `id`, `Roc`, `Launchpad`, `Fleet`)

1. **Zero-Bloat Checked-In Tool Shims for Non-Nix Contributors & CI**: While Nix + Cloudflare R2 remains the canonical hermetic build system for `developing-today/code`, adding `facebook/dotslash-publish-release@v1` to `id` and `Launchpad` GitHub Releases lets external users and non-Nix macOS/Windows contributors vendor exact, BLAKE3-verified versions of our CLIs by copying a single ~500-byte executable file—with zero Git LFS cost.
2. **Cloudflare R2 as a Secondary `http` Provider**: DotSlash supports multiple ordered `providers` per platform entry. Release manifests can list our **Cloudflare R2** bucket URL first (zero GitHub API rate limits, fast edge caching) and fall back to **GitHub Releases** (`http` or `github-release`), gaining automatic resilience with zero client-side configuration because integrity is enforced strictly by the BLAKE3 digest.
3. **Coexistence with `mise` and `cargo-binstall`**: Use **Nix + R2** for hermetic builds and C/C++/OpenBLAS/LLVM native closures; use **`mise`** for interactive multi-language developer environments; and use **DotSlash** specifically for self-contained, repo-checked-in executable shims (like CI helper tools or `Launchpad` bootstrap binaries) where per-file version pinning and BLAKE3 verification matter more than `PATH` management.

---

## 6. Verification Status & Epistemic Boundaries

- **Verified Facts**: `facebook/dotslash v0.5.9` release date (`Apr 9, 2026`, PR `#126`), asset sizes (`736 KB` `linux-musl.aarch64`, `821 KB` `linux-musl.x86_64`, `1.25 MB` `macos` Universal Binary), dual MIT/Apache-2.0 license, `#!/usr/bin/env dotslash` execution flow, BLAKE3 default / SHA-256 hash verification, `http` + `github-release` providers, `fb-dotslash` npm package, `facebook/dotslash-publish-release@v1` CI metadata, macOS Universal Binary Rosetta affinity, and `com.apple.quarantine` caveat are all directly verified from Meta's official GitHub releases, engineering blog, and documentation.
- **Open Gaps / Future Refresh**: Benchmark cold-cache vs. warm-cache `exec` latency of `dotslash v0.5.9` against `mise` shims and direct binaries; track whether upstream adds native Windows shim generation or Sigstore/attestation verification alongside static BLAKE3 digests.

---

## 7. Cross-References & Primary Citations

### Related Research Library Articles

- [`cargo-binstall` `1.29`–`1.31` (Dec 2026): PQ Signing, GitHub Attestations, TUF & vs. DotSlash, `mise`, Nix R2](./cargo-binstall-129-to-131-dec-2026-post-quantum-signing-github-attestations-tuf-zip-hardening-glibc236-probing-and-vs-dotslash-mise-nix-r2-for-developing-today-code-2026.md)
- [`cargo-dist` `0.29`–`0.34` (2025–2026): Linkage/ABI Auditing, CI Release Pipelines & vs. Nix R2](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)
- [`crane` `0.21`–`0.24.0` (2025–2026): Nix Incremental Rust Builds & R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
- [`cargo-zigbuild` `0.20`–`0.25`: Rust Cross-Compilation, `glibc` Pinning & macOS `universal2`](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- [Cosmopolitan `libc` `5.0`–`5.1`: APE, `tlscc` & `cosmo_dlopen` Foreign ABI](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)
- [Astral Rust Python Toolchain (`ty` 1.0 GA, `uv` `0.13.17`, PEP 751) & Nix CI](./astral-rust-python-toolchain-2025-2026-ty-10-ga-lsp-uv-01317-pep751-pylock-vs-uvlock-and-pyo3-nix-ci-for-developing-today-code-2026.md)

### Primary External Sources

- [`facebook/dotslash` (`meta/dotslash`, GitHub repository & dual MIT/Apache-2.0 license)](https://github.com/facebook/dotslash)
- [`facebook/dotslash` Releases (`v0.5.4`–`v0.5.9`, Apr 2026 asset sizes & checksums)](https://github.com/facebook/dotslash/releases)
- [DotSlash: Simplified executable deployment — Engineering at Meta (Feb 6, 2024)](https://engineering.fb.com/2024/02/06/developer-tools/dotslash-simplified-executable-deployment/)
- [DotSlash Installation Documentation (macOS Universal Binary Rosetta note, musl, npm `fb-dotslash`, Scoop)](https://dotslash-cli.com/docs/installation/)
- [Generating DotSlash files Using GitHub Actions (`facebook/dotslash-publish-release@v1`)](https://dotslash-cli.com/docs/github/)
- [`meta/dotslash-publish-release` Documentation (BLAKE3 default, SHA-256, build metadata)](https://meta.github.io/dotslash-publish-release/)
