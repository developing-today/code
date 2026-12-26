# `musl` `1.2.5`–`1.2.6` (2025–Dec 2026): Security Advisories (`CVE-2025-26519`, `CVE-2026-107891`, `CVE-2026-6042`, `CVE-2026-40200`), Rust `1.93+` Bundled Sysroot, `-crt-static` glibc Leakage (`#135244`), and `dlopen` Boundaries vs. `glibc 2.44` for `id` and `fleet`

- **Catalog lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Captured**: 2026-12-26
- **Upstream project**: [musl libc](https://musl.libc.org/) ([Release History](https://musl.libc.org/releases.html)) & [Rust `*-linux-musl` targets](https://blog.rust-lang.org/2025/12/05/Updating-musl-1.2.5/)
- **Tracked releases**: `musl 1.2.5` (bundled in Rust `1.93+` as of Jan 22, 2026), `musl 1.2.6` (2026-03-20, shipped in Alpine 3.24)
- **Relevance to `developing-today/code`**: Direct security, static-vs-dynamic ELF linking, and plugin-ABI guidance for `id` and `fleet` Linux binaries alongside [Rust musl Static Linking & mimalloc](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md), [`glibc 2.43–2.44` Dynamic Linker Breakthroughs](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md), and [`cargo-zigbuild` glibc Pinning](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)

## Executive Summary

Static Linux binaries built with `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` remain the simplest way to ship single-file Rust services for scratch/distroless containers in `fleet` and portable CLIs in `id`. However, 2025–2026 upstream developments in `musl` (`1.2.5` → `1.2.6`) and `rustc` (`1.93+`) expose three operational realities that teams often miss:

1. **Active 2025–2026 `musl` CVE exposure—including through `1.2.6`**: `musl 1.2.6` (March 20, 2026) rolled up the fix for **`CVE-2025-26519`** (out-of-bounds write CWE-787 in `iconv` EUC-KR → UTF-8 affecting `0.9.13`–`1.2.5`, CVSS 7.0–8.1) ([musl releases](https://musl.libc.org/releases.html); [Feedly CVE-2025-26519](https://feedly.com/cve/CVE-2025-26519)). Even on `1.2.6`, upstream lists three active advisories requiring patches across *all releases through `1.2.6`*: **`CVE-2026-107891`** (`regcomp` with untrusted regexes), **`CVE-2026-6042`** (`iconv` DoS on untrusted input), and **`CVE-2026-40200`** (`qsort` on 32-bit architectures) ([musl.libc.org](https://musl.libc.org/)).
2. **Rust `1.93+` bundled `musl 1.2.5` sysroot**: Starting with Rust `1.93` (January 22, 2026), `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, and `powerpc64le-unknown-linux-musl` upgraded from `musl 1.2.3` to **`1.2.5`**—delivering critical `1.2.4`/`1.2.5` DNS resolver fixes (large DNS records and recursive nameservers) and pinning `1.2.5` as the minimum across all Rust musl targets ([Rust Blog](https://blog.rust-lang.org/2025/12/05/Updating-musl-1.2.5/)). Pure-Rust code using `regex` and `encoding_rs` avoids musl's C `regcomp`/`iconv`, but any statically linked C/C++ FFI dependency calling `libc::iconv` or `libc::regcomp` on untrusted data inherits the bundled sysroot's vulnerability surface unless built against a patched `musl` sysroot.
3. **Dynamic linking & `-C target-feature=-crt-static` pitfalls (`rust#135244` and `lld`)**: Attempting to produce dynamically linked musl executables or `cdylib` plugins on a glibc host via `-C target-feature=-crt-static` silently links against the host's **glibc** (`rust-lang/rust#135244`), and passing `-Clink-args=-fuse-ld=lld` on `aarch64-unknown-linux-musl` can unexpectedly emit a dynamic `/lib/ld-musl-aarch64.so.1` interpreter unless the sysroot is built `--disable-shared` and verified with `readelf -l` ([rust#135244](https://github.com/rust-lang/rust/issues/135244); [StackOverflow #79841600](https://stackoverflow.com/questions/79841600/why-does-fuse-ld-lld-when-targeting-aarch64-unknown-linux-musl-cause-the-bi)).

**Bottom-line guidance for `developing-today/code`**: Use static `*-unknown-linux-musl` (paired with [`mimalloc` v3](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md) to bypass musl's allocator contention) **only** for pure-Rust or audited static binaries that do not load native `dlopen` plugins and do not pass untrusted input to C `iconv`/`regcomp`. For host binaries that dynamically load Roc/native `.so` plugins or rely on `dlmopen`/versioned symbols, target `glibc` (pinned via [`cargo-zigbuild`](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md) or Nix `glibc 2.43–2.44`) instead of fighting musl dynamic linking.

## Security Advisories Matrix (`musl 1.2.5`–`1.2.6`)

| CVE | Affected Versions | Component & Impact | Relevance to Static Rust `musl` Binaries |
| :--- | :--- | :--- | :--- |
| **`CVE-2025-26519`** | `0.9.13` – `1.2.5` (fixed in `1.2.6`, Mar 20, 2026) | `iconv` EUC-KR → UTF-8 out-of-bounds write (CWE-787, CVSS 7.0–8.1; potential memory corruption / RCE) ([Feedly](https://feedly.com/cve/CVE-2025-26519); [musl releases](https://musl.libc.org/releases.html)) | Only reachable if linked C/FFI code invokes `iconv()` on untrusted input; Rust's bundled `1.2.5` sysroot predates `1.2.6` |
| **`CVE-2026-107891`** | All releases through `1.2.6` (patch required) | `regcomp` with untrusted regular expressions ([musl.libc.org](https://musl.libc.org/)) | Bypassed by pure-Rust `regex` crate; affects C/FFI deps calling POSIX `regcomp` |
| **`CVE-2026-6042`** | All releases through `1.2.6` (patch required) | `iconv` exposed to untrusted data (DoS) ([musl.libc.org](https://musl.libc.org/)) | Bypassed by pure-Rust `encoding_rs`; affects C/FFI deps calling `iconv` |
| **`CVE-2026-40200`** | All releases through `1.2.6` (patch required) | `qsort` on 32-bit architectures ([musl.libc.org](https://musl.libc.org/)) | Does not affect 64-bit `x86_64` / `aarch64` `fleet` targets; relevant only to 32-bit embedded/ARMv7 builds |

## Rust `*-linux-musl` Toolchain & ELF Linking Failure Modes

### 1. Rust `1.93` `musl 1.2.5` Upgrade (Jan 2026)
Prior to Rust `1.93`, the three "Tier 2 With Host Tools" targets (`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `powerpc64le-unknown-linux-musl`) still bundled `musl 1.2.3`, while other musl targets had silently drifted to `1.2.5` via `crosstool-ng` ([Rust Blog](https://blog.rust-lang.org/2025/12/05/Updating-musl-1.2.5/)). Rust `1.93` unified all musl targets on `musl 1.2.5`, resolving long-standing static-binary DNS failures with large records and recursive resolvers, and explicitly pinned the bundled version to prevent future silent drift.

### 2. `-C target-feature=-crt-static` Silent glibc Leakage (`rust#135244`)
By RFC 1721, `x86_64-unknown-linux-musl` defaults to `+crt-static` ([Rust RFC 1721](https://rust-lang.github.io/rfcs/1721-crt-static.html)). When developers pass `-C target-feature=-crt-static` on a glibc host (Debian, Ubuntu, Arch, NixOS) to enable `dlopen` or build a `cdylib`, `rustc` disables its self-contained musl bundle without suppressing host library search paths—silently linking the resulting binary or `.so` against **glibc** and failing on missing musl-built `libgcc_s.so` / `libunwind` ([rust#135244](https://github.com/rust-lang/rust/issues/135244)). Dynamic musl builds must be executed inside a true musl sysroot/container (for example, Alpine 3.24+ with patched `musl 1.2.6` and `libgcc`) or avoided in favor of `glibc`.

### 3. Cross-Link `lld` Dynamic-Interpreter Surprise
On `aarch64-unknown-linux-musl`, forcing `-Clink-args=-fuse-ld=lld` against a musl sysroot that contains both `libc.a` and `libc.so` can produce an ELF with `PT_INTERP` pointing to `/lib/ld-musl-aarch64.so.1` instead of a static binary ([StackOverflow #79841600](https://stackoverflow.com/questions/79841600/why-does-fuse-ld-lld-when-targeting-aarch64-unknown-linux-musl-cause-the-bi)). Always gate static release artifacts in CI with `readelf -l <bin> | grep -q INTERP && exit 1`.

## Comparison: Linux C Runtime & Linking Choices for `id` and `fleet`

| Target Strategy | Portability | `dlopen` / Native Plugin ABI | Allocator & Memory Behavior | Security / Patching Model | Best Fit in `developing-today/code` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Static `musl` (`+crt-static`) + `mimalloc` v3** | Single-file, scratch/distroless ready | **No** (static musl cannot reliably `dlopen` foreign `.so`s) | Must override `mallocng` with `mimalloc` / `jemalloc` for multithreaded Rust ([allocator audit](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)) | Static libc baked in; rebuild required for musl CVEs if C FFI calls `iconv`/`regcomp` | Pure-Rust `fleet` daemons & `id` CLI tools with zero native `.so` plugins |
| **`glibc` via [`cargo-zigbuild`](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md) (pinned floor)** | Broad Linux distro compatibility (e.g., glibc 2.28/2.31+) | **Yes** (`dlopen`, `dlmopen`, `DT_VERDEF` symbol versioning) | Host glibc `ptmalloc` or `mimalloc` v3 global allocator | Host distro patches glibc; clean separation of libc CVEs | `id` desktop / Roc host binaries loading dynamic `.so` plugins |
| **Nix-managed [`glibc 2.43–2.44`](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)** | Hermetic inside Nix/Talos container closures | **Yes** (chained fixups, direct binding, `DT_VERDEF`) | Modern glibc + `mimalloc` v3 | Reproducible Nix flake pin + R2 binary cache | `fleet` Nix-packaged services & CI environments |
| **[Cosmopolitan `5.1` (`cosmo_dlopen`)](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)** | Cross-OS APE single binary | Experimental `cosmo_dlopen` foreign ABI | Custom APE runtime | Upstream Cosmopolitan cadence | Specialized cross-OS zero-install tools, not primary `fleet` runtime |

## Recommendations for `id` and `fleet`

1. **Audit C/FFI crates before shipping static `musl` binaries**: For every `*-unknown-linux-musl` release binary in `fleet` or `id`, verify via `nm` / `cargo-auditable` that no C dependency pulls in `iconv` or `regcomp` on untrusted input—or compile against a Nix-patched `musl 1.2.6+` sysroot carrying the fixes for `CVE-2026-107891` and `CVE-2026-6042`.
2. **Add a `readelf -l` static-binary CI assertion**: Enforce that static `musl` artifacts have zero `PT_INTERP` / `NEEDED` glibc entries, catching both `#135244` (`-crt-static` glibc leakage) and `aarch64` `lld` dynamic-interpreter regressions immediately.
3. **Keep dynamic plugin hosts on `glibc`, not dynamic `musl`**: Any `id` or Roc Arcade Linux host that uses `dlopen` / `dlmopen` / `DT_VERDEF` ([ELF symbol versioning](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)) should target `glibc` (via Nix or `cargo-zigbuild`) rather than dynamic `musl`.

## Related Catalog Entries

- [Rust `musl` Static Linking, `mimalloc`, and `cargo-auditable`](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)
- [`glibc 2.43`–`2.44` Dynamic Linker Breakthroughs](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
- [Rust Allocators 2026 (`jemalloc`, `mimalloc` v3, musl vs. glibc RSS)](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)
- [`mimalloc` v3.6.1–v3.7.2 Refresh](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)
- [`cargo-zigbuild` 0.20–0.25 (glibc Pinning & Cross-Compilation)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
- [Cosmopolitan Libc 5.0–5.1 (`cosmo_dlopen`)](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)
- [`patchelf` 0.19–0.19.3 & Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)

## References

- [musl libc Home & Security Advisories](https://musl.libc.org/) — Active advisories through `1.2.6` (`CVE-2026-107891`, `CVE-2026-40200`, `CVE-2026-6042`, `CVE-2025-26519`)
- [musl libc Release History](https://musl.libc.org/releases.html) — `musl-1.2.6.tar.gz` (March 20, 2026)
- [Rust Blog: Updating Rust's Linux musl targets to `1.2.5` (Dec 5, 2025)](https://blog.rust-lang.org/2025/12/05/Updating-musl-1.2.5/) — Rust `1.93` `1.2.5` sysroot bump, DNS resolver fixes, and minimum requirement
- [Feedly CVE-2025-26519 Tracker](https://feedly.com/cve/CVE-2025-26519) — CWE-787 `iconv` EUC-KR → UTF-8 out-of-bounds write details and CVSS timeline
- [Safeguard: Alpine Linux Release History & musl `1.2.6` (Oct 23, 2026)](https://safeguard.sh/resources/blog/alpine-linux-release-history-branches-musl-apk-and-security-support-dates) — Alpine 3.24 `musl 1.2.6` adoption
- [`rust-lang/rust#135244`](https://github.com/rust-lang/rust/issues/135244) — `x86_64-unknown-linux-musl` with `-C target-feature=-crt-static` silently linking glibc
- [Rust RFC 1721 (`crt-static`)](https://rust-lang.github.io/rfcs/1721-crt-static.html) — Target-feature specification for static vs. dynamic CRT linkage
- [StackOverflow #79841600](https://stackoverflow.com/questions/79841600/why-does-fuse-ld-lld-when-targeting-aarch64-unknown-linux-musl-cause-the-bi) — `aarch64-unknown-linux-musl` + `-fuse-ld=lld` dynamic-interpreter caveat
