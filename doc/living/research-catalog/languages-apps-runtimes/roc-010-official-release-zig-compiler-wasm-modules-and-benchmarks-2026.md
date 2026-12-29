# Roc 0.1.0 Official Release: Zig Compiler Milestone, Prebuilt Wasm Modules, Checked Semantics, and Independent Benchmarks (Late 2026)

- **Slug**: `roc-010-official-release-zig-compiler-wasm-modules-and-benchmarks-2026`
- **Category**: Languages, Compilers & Host ABIs
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Verified**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Primary Upstream**: [`roc-lang/roc` Releases](https://github.com/roc-lang/roc/releases) (`0.1.0`, commit `ee83568`, tagged Nov 23 / announced Nov 30, 2026) & [`roc-lang/nightlies`](https://github.com/roc-lang/nightlies) (`nightly-2026-12-22-a966966`)

## 1. Executive Summary

After eight years of development (started in 2018) and the full compiler rewrite from Rust to Zig, Roc shipped its first numbered release—**Roc `0.1.0`**—as an **immutable GitHub Release** (`ee83568`, preceded by `0.1.0_RC1` on Nov 21 and `0.1.0-RC2` on Nov 23, publicly announced Nov 30, 2026, and indexed in `mise` as `roc@0.1.0`) ([`roc-lang/roc` Releases](https://github.com/roc-lang/roc/releases), [Roc Homepage](https://www.roc-lang.org/), [`mise` versions](https://mise-versions.jdx.dev/tools/roc)).

For `developing-today/code` (`id`, `roc-arcade`, `launchpad`, and Nix builds), `0.1.0` changes three operational realities:

1. **Pinned, Attested Immutable Distribution**: `0.1.0` ships signed immutable archives across Linux (`x86_64`, `arm64`), macOS (Apple Silicon, `x86_64`), Windows (`x86_64`), a JSON release attestation, and three zstd-compressed Wasm modules (`echo.wasm.zst` `6.33 MB`, `playground.wasm.zst` `4.73 MB`, `repl.wasm.zst` `5.26 MB`).
2. **Checked Arithmetic & `.I64` Literal Syntax**: Bare integer literals default to `I32`, explicit suffixes use `.I64` (deprecating `0i64`), and integer arithmetic is **checked at runtime** (crashing cleanly on overflow rather than wrapping silently).
3. **Validated Performance Envelope & Tiny Static Binaries**: An independent November 30, 2026 benchmark confirmed runtime parity with `rustc -O` and `Go 1.27.4` on a 100M-iteration integer checksum loop (`772 ms` vs. `829 ms` Rust / `785 ms` Go), warm `roc check` latency of `19–37 ms`, and a **`23 KB`** static musl `--opt=speed` binary ([Frank Chu Benchmark](https://dev.to/frankchu/772ms-roc-010-runs-as-fast-as-rust-on-my-loop-47jf)).

## 2. Release Artifacts & `ReleaseSafe` Security Model

### Official `0.1.0` Immutable Assets (`ee83568`)

| Artifact                                                          | Size                              | Notes                                               |
| ----------------------------------------------------------------- | --------------------------------- | --------------------------------------------------- |
| `roc-linux_x86_64-0.1.0.tar.gz`                                   | `90.6 MB`                         | Linux x86_64 CLI + prebuilt stdlib                  |
| `roc-linux_arm64-0.1.0.tar.gz`                                    | `86.9 MB`                         | Linux ARM64 CLI                                     |
| `roc-macos_apple_silicon-0.1.0.tar.gz`                            | `88.3 MB`                         | macOS Apple Silicon (macOS 13+ floor)               |
| `roc-macos_x86_64-0.1.0.tar.gz`                                   | `93.6 MB`                         | macOS x86_64                                        |
| `roc-windows_x86_64-0.1.0.zip`                                    | `88.6 MB`                         | Windows x86_64                                      |
| `echo.wasm.zst` / `playground.wasm.zst` / `repl.wasm.zst`         | `6.33 MB` / `4.73 MB` / `5.26 MB` | Prebuilt compressed Wasm compiler/REPL/echo modules |
| `roc-source-0.1.0.tar.gz` / `.zip` + `Release attestation (json)` | `31.6 MB` / `34.3 MB`             | Source snapshots + GitHub release attestation       |

### Post-`0.1.0` Nightlies & `-safe` Compiler Variant

Active post-`0.1.0` development continues in [`roc-lang/nightlies`](https://github.com/roc-lang/nightlies) (`424` releases; latest `nightly-2026-12-22-a966966`), with `0.1.1` targeted for late December 2026 ([Daily.dev summary](https://daily.dev/posts/roc-version-0-1-0-eight-years-in-the-making-deqahy1q9)).

- **Dual-Variant `ReleaseSafe` Security Boundary**: Every `nightly-<date>-<commit>` publishes a companion `nightly-<date>-<commit>-safe` binary built with Zig's **`ReleaseSafe`** mode (retaining bounds and integer overflow checks). Per [`roc-lang/nightlies`](https://github.com/roc-lang/nightlies), this defends against adversarial inputs where seemingly pure Roc code exploits a compiler memory-corruption bug to emit effectful code—forcing a clean compiler panic instead of silent memory corruption.
- **Release Gate**: The versioned release workflow enforces that native archives for both variants, both source archives, and all three Wasm modules exist before publishing.

## 3. Language Semantics, Design Trade-Offs & Failure Modes

- **Pure vs. Effectful (`!`) Boundary**: All side effects live in the chosen **platform** and must be invoked through `!`-suffixed effectful functions (fully replacing legacy `Task`). Pure functions with pure inputs evaluate at compile time without a separate `comptime` sublanguage, enabling compile-time regex, template, and SQL validation ([Tildes technical discussion](https://tildes.net/~comp/1x6f/roc_version_0_1_0_eight_years_in_the_making)).
- **Default `I32` & Checked Arithmetic Trap**: In `0.1.0`, bare integer literals default to `I32` and arithmetic is always overflow-checked (crashing with `Integer multiplication overflowed` rather than wrapping). Code migrating from older `0i64` suffixes must switch to `.I64` (`0.I64`), and tight numeric loops must account for checked-arithmetic bounds or explicit wide types ([Frank Chu Benchmark](https://dev.to/frankchu/772ms-roc-010-runs-as-fast-as-rust-on-my-loop-47jf)).
- **Platform Trust & Concurrency Caveats**: `0.1.0` is explicitly **not** `1.0`—platform host code remains lower-level trusted code that still requires memory-safety scrutiny, and pieces of practical platform-managed concurrency remain planned for post-`0.1.0` releases.

## 4. Benchmarks & Performance (Verified Independent vs. Author Claims)

### Independent Measurement (Nov 30, 2026 — AMD EPYC 9D64, 4 vCPUs Linux VM)

100-million-iteration integer checksum loop (`acc = (acc * 31 + n) % 1_000_000_007`, `Roc 0.1.0` vs. `Go 1.27.4` vs. `rustc 1.100.1`, median of 5 runs) ([Frank Chu Benchmark](https://dev.to/frankchu/772ms-roc-010-runs-as-fast-as-rust-on-my-loop-47jf)):

| Toolchain / Mode                      | Runtime (Median) | Warm Build / Check                     | Cold Cache                   | Output Binary Size        |
| ------------------------------------- | ---------------- | -------------------------------------- | ---------------------------- | ------------------------- |
| **Roc `0.1.0` (`--opt=speed`, LLVM)** | `772 ms`         | `435–551 ms` (`roc check`: `19–37 ms`) | `roc check`: `61 ms`         | **`23 KB`** (static musl) |
| **Roc `0.1.0` (`--opt=dev`)**         | `801 ms`         | `57–100 ms`                            | —                            | `617 KB`                  |
| **Go `1.27.4`**                       | `785 ms`         | `148–170 ms`                           | `14,254 ms` (stdlib rebuild) | `2.4 MB`                  |
| **Rust `rustc 1.100.1 -O`**           | `829 ms`         | `164–213 ms`                           | `1,448 ms` (cold page cache) | `4.5 MB`                  |

_Methodological note_: Go's `14.2 s` cold time reflects recompiling Go's standard library from scratch whereas Roc ships a prebuilt stdlib; on warm builds of a single file, `go build` (`148–170 ms`) is faster than `roc build --opt=speed` (`435–551 ms`) and close to `roc build --opt=dev` (`57–100 ms`), while `roc check` (`19–37 ms`) delivers the fastest typecheck loop.

### Author / Community Benchmarks (Project-Reported, Not Independently Reproduced)

- `roc-deflate`: `2.6%` median slowdown vs. C `libdeflate` on M1 MacBook Pro (`8.9%` on Ryzen 3900X) across 144 benchmarks.
- `roc-redis`: `91–96%` of Rust `redis-rs` throughput.
- `roc-regex`: `37–98%` of Rust `regex` crate runtime.
- `roux` (Roc web framework on Zig HTTP server): `99–160%` of Rust `axum` throughput.
- Cold `roc check`: `249–874 ms` across 4,000–66,000 LOC community projects.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm Distribution**: Official `0.1.0` ships `playground.wasm.zst` (`4.73 MB`), `repl.wasm.zst` (`5.26 MB`), and `echo.wasm.zst` (`6.33 MB`), enabling browser-hosted Roc playgrounds and in-browser verification without bespoke compiler builds.
- **Static Linux / Nix Packaging**: Default static musl output (`23 KB` for small programs) and pinned SHA-256 immutable release tarballs (`roc-linux_x86_64-0.1.0.tar.gz`, `roc-linux_arm64-0.1.0.tar.gz`) simplify hermetic Nix flake pinning compared to rolling `alpha4-*` tags.
- **Emerging Ecosystem Platforms**: Active late-2026 community platforms worth tracking include `roc-native-android` ([`roc-native-android`](https://lukewilliamboswell.github.io/roc-native-android/)), `roc-ray` `0.10.0` ([`r/roc_lang`](https://www.reddit.com/r/roc_lang/)), and the `Rocco` 3D engine (`v0.6.0` + web).

## 6. Concrete Relevance to `developing-today/code`

- **Pin `roc 0.1.0` in Nix / CI (`id`, `roc-arcade`, `launchpad`)**: Migrate rolling alpha/nightly pins to the immutable `0.1.0` release (with SHA-256 verification and GitHub release attestation), while keeping a secondary `-safe` nightly CI job for untrusted-cartridge compilation testing (`roc-arcade`).
- **Audit `.I64` & Checked-Arithmetic Hot Paths**: Audit `pkgs/id/packages/*` and ROC Arcade fixed-point math packages for legacy `i64` literal suffixes and ensure intentional overflow wrapping uses explicit wrapping primitives where required.
- **Evaluate `playground.wasm.zst` & `roc-native-android`**: Reuse the official `4.73 MB` `playground.wasm.zst` for browser-based `id` / ROC Arcade docs sandboxes, and track `roc-native-android` alongside our Kotlin/UniFFI Android Launchpad architecture.

## 7. Verification & Epistemic Notes

- **Verified Facts**: `0.1.0` commit (`ee83568`), `0.1.0_RC1` (`15177e9`), `0.1.0-RC2` (`ee83568`), exact asset names/sizes/SHA-256 digests, `roc-lang/nightlies` `ReleaseSafe` `-safe` rationale and `nightly-2026-12-22-a966966` tag, and Frank Chu's independent Nov 30, 2026 benchmark numbers are verified directly from GitHub Releases and the published benchmark report.
- **Author / Vendor Claims**: `roc-deflate`, `roc-redis`, `roc-regex`, `roux`, and 4k–66k LOC `roc check` numbers are author-reported in the release announcement and have not yet been independently reproduced in `developing-today/code`.

## 8. Related Research Catalog Entries

- [Roc Compiler Zig Rewrite (2025–2026): 89–92% Zig Codebase, Wasm Playground & Headerless Echo Platform](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
- [Roc New Zig Compiler `ReleaseSafe` & Erased-Callable Host ABI (2026)](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)
- [Roc Zig Compiler Codegen 10x Shrink & Rust Host C ABI (2026)](./roc-zig-compiler-codegen-10x-shrink-and-rust-host-c-abi-2026.md)
- [Roc Pure App / Rust Host C ABI Boundary for `id` & Arcade (Starter)](./roc-pure-app-rust-host-c-abi-boundary-for-id-and-arcade-starter.md)
- [Roc `-safe` Compiler CI & Erased-Callable Host ABI (Starter)](./roc-safe-compiler-ci-and-erased-callable-host-abi-starter.md)
