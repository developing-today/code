# Split DWARF (`.dwo`/`.dwp`), `debuginfod` IMA Verification, Rust `-C split-debuginfo`, and Nix `separateDebugInfo` (2025–2026)

- **Status:** Active research synthesis (`research-library-lane3-b147-v1`)
- **Lane:** Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Last Researched:** 2026-12-28
- **Next Refresh:** 2027-03-28
- **Tracking:** `Refs #20785`
- **Relevance:** High — `developing-today/code` Rust/Zig/Android CI link times, release binary sizes, Nix/R2 cache footprint, and Build-ID crash symbolization for `id`, `fleet`, and `launchpad`.

## 1. Executive Summary

Debug information often accounts for 70–90% of unstripped Rust and C++ ELF binary sizes, directly inflating link latency, Nix closure sizes, and CI artifact upload costs. Yet naive stripping breaks production crash symbolization and `perf`/`eBPF` profiling. The modern Linux/macOS/Android debug-info pipeline separates **build-time link speed** from **release-time symbol distribution**, and 2025–2026 brought clear architectural boundaries between the two:

- **Split DWARF (`-C split-debuginfo=unpacked`) is ideal for local/CI incremental linking, but `.dwp` (`packed`) is a poor fit for production symbol servers:** As documented in `rust-lang/rust#105991`, `.dwp` packages lack ELF Build-IDs (making them incompatible with `debuginfod`), leave skeleton units and Rust `std` DWARF inside the executable, and require side-by-side `<binary>.dwp` placement; `rust-lang/compiler-team#721` approved a separate post-link `objcopy --only-keep-debug` model (`-C split-debuginfo=post-link`) for release distribution ([rust-lang/rust#105991](https://github.com/rust-lang/rust/issues/105991); [Cargo Changelog](https://doc.rust-lang.org/cargo/CHANGELOG.html)).
- **`mold` `--separate-debug-file` & `--compact-debug` (2026) offload post-link splitting directly into the linker:** `mold` writes Build-ID-linked separate debug files at link time and compacts DWARF sections (`--compact-debug`), avoiding a slow extra `objcopy` pass on large Rust workspaces ([mold Releases, Dec 2026](https://github.com/rui314/mold/releases)).
- **`debuginfod` IMA cryptographic verification (`elfutils 0.192`–`0.194`, 2025–2026):** Upstream `elfutils` (rebased to `0.194` across RHEL 9.8 / Oracle Linux 9.8 / AlmaLinux 9.8 in 2026) and Fedora's F43 default-enforcing policy (`DEBUGINFOD_URLS="ima:enforcing <url> ima:ignore"`) verify per-file IMA signatures on auto-downloaded DWARF and source files, closing a major developer-workstation supply-chain vector ([Fedora F43 Change Proposal](https://discussion.fedoraproject.org/t/f43-change-proposal-debuginfod-ima-verification-by-default-self-contained/147312); [RHEL 9.8 Release Notes](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/9/html/9.8_release_notes/new-features)).
- **Nixpkgs `separateDebugInfo` pairs cleanly with Build-ID `debuginfod` and `blazesym`:** Keeping `separateDebugInfo = true` in Nix derivations isolates `.debug` outputs keyed by ELF Build-ID without bloating runtime closures or Cloudflare R2 binary cache downloads ([This Week in Package Management, Oct 2026](https://nesbitt.io/2026/10/10/this-week-in-package-management.html)).

---

## 2. Architecture: Build-Time Split DWARF vs. Release-Time Separate Debug Files

### 2.1 How Split DWARF (`.dwo` / `.dwp`) Works
In standard DWARF, the compiler embeds full debug info inside every `.o` object file and the linker must read, relocate, and concatenate gigabytes of `.debug_*` sections into the final binary. **Split DWARF** separates each compilation unit into:
1. A tiny **skeleton compilation unit** left in the `.o` file (and linked into the final binary), containing a 64-bit `DWO ID` and path to the external `.dwo` file.
2. The bulk `.dwo` (**DWARF Object**) file written alongside `.o`, which the linker **never touches**—dramatically cutting link memory and wall-clock time.

Optionally, `llvm-dwp` merges all `.dwo` files into a single `.dwp` (**DWARF Package**). On very large builds, 32-bit CU/TU index tables in `.dwp` can overflow (`llvm-dwp` exposes `-continue-on-cu-index-overflow` to handle overflow conditions; [emdwp(1) / llvm-dwp Manpage](https://manpages.debian.org/trixie/emscripten/emdwp.1.en.html)).

### 2.2 Why `.dwp` (`-C split-debuginfo=packed`) Fails Production Symbol Servers
While Cargo uplifts `.dwp` files next to executables ([Cargo Changelog](https://doc.rust-lang.org/cargo/CHANGELOG.html)), `rust-lang/rust#105991` documents five structural drawbacks for release/production workflows ([rust-lang/rust#105991](https://github.com/rust-lang/rust/issues/105991)):
1. **Three-file sprawl:** Skeleton units and Rust `std` debug info remain inside the binary, so stripping a `.dwp`-built binary yields three artifacts (stripped binary + skeleton/std `.debug` + `.dwp`).
2. **No Build-ID in `.dwp`:** `.dwp` files carry `DWO ID`s rather than an ELF `NT_GNU_BUILD_ID` note, so `debuginfod` cannot index or fetch them by Build-ID.
3. **Directory-coupled lookup:** GDB expects `<binary>.dwp` in the same directory as the binary, preventing pooled Build-ID symbol directories.
4. **Incomplete standalone resolution:** Symbolizers cannot resolve an address from `.dwp` alone—they must open *both* the skeleton/`std` ELF and the `.dwp`.
5. **macOS contrast:** macOS defaults to `-C split-debuginfo=unpacked` (leaving DWARF in `.o` files referenced by the Mach-O debug map) and uses `dsymutil` to build self-contained `.dSYM` bundles for release—avoiding `.dwp`'s limitations.

### 2.3 Post-Link Separate Debug Files (`objcopy`, `mold`, Nix `separateDebugInfo`)
For Linux/Android release builds, **Build-ID-indexed separate debug files** remain the gold standard:
- **Traditional `objcopy`:** `objcopy --only-keep-debug` + `objcopy --strip-debug` + `--add-gnu-debuglink` (approved in Rust `compiler-team#721` as the future `-C split-debuginfo=post-link` mode).
- **Linker-native (`mold --separate-debug-file` & `--compact-debug`):** Splits debug sections directly during linking with Build-ID matching and optional deduplication/compaction ([mold Releases](https://github.com/rui314/mold/releases)).
- **Nix `separateDebugInfo = true`:** Automatically strips runtime outputs (`$out`) while populating `$debug/lib/debug/.build-id/<xx>/<rest>.debug`, directly consumable by `gdb`, `lldb`, `perf`, `blazesym`, and `debuginfod`.

---

## 3. Comparative Matrix (2025–2026)

| Mode / Mechanism | Link-Time Speed | Runtime Binary Size | Build-ID / `debuginfod` Compatible | Multi-File / Server Ergonomics | Best Use Case |
|---|---|---|---|---|---|
| **Inline DWARF (`split-debuginfo=off`)** | Slowest (linker processes all DWARF) | Largest | Yes (self-contained, but unstripped) | Single file | Tiny binaries or simple local repros |
| **Split DWARF Unpacked (`-C split-debuginfo=unpacked`)** | Fastest (linker skips `.dwo`) | Smallest during dev (skeleton only) | No (`.dwo` paths are build-tree relative) | Poor for shipping; great for local disk | **Local dev & incremental CI builds** (Linux & macOS default) |
| **Split DWARF Packed (`.dwp` via `llvm-dwp`)** | Fast link + `llvm-dwp` step | Small + `.dwp` + `std` skeleton | **No** (no ELF Build-ID in `.dwp`) | Requires side-by-side `<bin>.dwp` | Narrow internal workflows without `debuginfod` |
| **Linker Separate Debug (`mold --separate-debug-file`)** | Very fast (parallel linker split) | Stripped release binary | **Yes** (Build-ID linked) | Clean 2-file split (`bin` + `.debug`) | **Release CI builds** (Rust/C++/Zig) |
| **Nix `separateDebugInfo = true` + `debuginfod` (IMA)** | Standard link + Nix strip hook | Minimal runtime closure | **Yes** (`.build-id/` layout + IMA sigs) | Zero-copy R2/HTTP `debuginfod` fetch | **Fleet / NixOS / Cloudflare R2 binary cache** |

---

## 4. `debuginfod` Supply-Chain Hardening (`elfutils 0.192`–`0.194`)

Because `gdb`, `lldb`, `perf`, and `objdump` automatically fetch DWARF and source files over HTTP(S) from `$DEBUGINFOD_URLS`, a compromised or MITM'd `debuginfod` mirror could serve malicious DWARF or misleading source code to developers. Starting in `elfutils 0.192` (and shipped in `elfutils 0.194` across RHEL 9.8, Oracle Linux 9.8, and AlmaLinux 9.8 in 2026), `debuginfod-client` supports **IMA (Integrity Measurement Architecture) per-file signature verification**:
- **Enforcing configuration:** `DEBUGINFOD_URLS="ima:enforcing https://debuginfod.example.org ima:ignore"` forces cryptographic verification against certificates in `/etc/keys/ima/` for the trusted server while allowing downstream users to append local unsigned dev servers without breaking enforcing mode ([Fedora F43 Change Proposal](https://discussion.fedoraproject.org/t/f43-change-proposal-debuginfod-ima-verification-by-default-self-contained/147312)).
- **Failure behavior:** Unsigned or tampered debuginfo fails closed (treated as unavailable with diagnostics under `DEBUGINFOD_VERBOSE=1`).

---

## 5. Cross-Platform, Android, and `developing-today/code` Recommendations

1. **Separate dev/CI vs. release debug-info policies in `Cargo.toml` & Nix:**
   - **Dev & PR CI (`[profile.dev]` / `[profile.test]`):** Enable `split-debuginfo = "unpacked"` on Linux and macOS (and `-C link-arg=-fuse-ld=mold` or `wild`) to keep incremental link times minimal without touching `.dwp`.
   - **Release Linux / `fleet` (`[profile.release]` + Nix):** Keep `debug = "line-tables-only"` (or full DWARF) during compile, then split via `mold --separate-debug-file` or Nix `separateDebugInfo = true` (paired with `strip` on `$out`) so every release binary retains an ELF `NT_GNU_BUILD_ID` (`-C link-arg=-Wl,--build-id=sha1`) and ships stripped while `$debug` is archived to Cloudflare R2 for Build-ID lookup via [`blazesym` / `rust-minidump`](./blazesym-symbolic-and-rust-minidump-2025-2026-stripped-release-symbolization-gsym-and-crash-dumps-for-id-and-launchpad-2026.md).
2. **Avoid `-C split-debuginfo=packed` (`.dwp`) for `fleet` and `id` releases:** Do not upload `.dwp` artifacts to symbol stores; wait for upstream `-C split-debuginfo=post-link` (`compiler-team#721`) or use `mold --separate-debug-file` / Nix `separateDebugInfo` today.
3. **Android (`id` native `.so` libraries):** Always emit `--build-id=sha1` on `aarch64-linux-android` `.so` libraries, strip the APK-bundled `.so` via `llvm-strip`, and archive the matching unstripped `.so` (or GSYM/Breakpad symbols) keyed by Build-ID for `ndk-stack` and Play Console symbolication (see [Android NDK r29–r31-beta1](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)).
4. **Developer workstation hygiene:** On Linux workstations running `elfutils >= 0.192`, audit `/etc/debuginfod/*.urls` to ensure `ima:enforcing` is active for distro `debuginfod` endpoints before attaching `gdb`/`lldb` to production dumps.

---

## 6. Related Catalog Entries

- [`blazesym`, `symbolic`, and `rust-minidump` Stripped Release Symbolization & GSYM](./blazesym-symbolic-and-rust-minidump-2025-2026-stripped-release-symbolization-gsym-and-crash-dumps-for-id-and-launchpad-2026.md)
- [`mold` 3.1.0 Compact Debug, ARM64 BTI/PAC/GCS & `mimalloc` 3.7.2](./mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md)
- [OpenTelemetry eBPF Profiler & Stack Unwinding (DWARF `.eh_frame`, SFrame v3, Frame Pointers)](./opentelemetry-ebpf-profiler-and-stack-unwinding-2025-2026-dwarf-eh-frame-sframe-v3-frame-pointers-and-hardware-gcs-cet-for-rust-zig-and-fleet-2026.md)
- [LLVM BOLT Stripped-ELF PLO & Parallel DWARF](./llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026.md)
- [Crane 0.21–0.24.0 Nix Incremental Rust Builds & R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
- [Nix, Lix & Cloudflare R2 Binary Cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
- [Android NDK r29 to r31-beta1 `ndk-stack` & LLDB APK Fixes](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- [`sccache` 0.20–0.22 Proc-Macro Caching & Cloudflare R2 Nix Builds](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)

## 7. Primary Sources

1. [Are `.dwp` files the right choice for `split-debuginfo=packed` on Linux? — `rust-lang/rust#105991`](https://github.com/rust-lang/rust/issues/105991)
2. [The Cargo Book Changelog (`.dwp` uplifting & macOS `unpacked` default)](https://doc.rust-lang.org/cargo/CHANGELOG.html) (Nov 12, 2026)
3. [`rustc_session` `split-debuginfo` & `split-dwarf-kind` options — Rust Nightly Docs](https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html)
4. [`mold` Releases (`--compact-debug` & `--separate-debug-file`) — GitHub](https://github.com/rui314/mold/releases) (Dec 24, 2026)
5. [Fedora F43 Change Proposal: Debuginfod IMA Verification By Default (`elfutils 0.192+`)](https://discussion.fedoraproject.org/t/f43-change-proposal-debuginfod-ima-verification-by-default-self-contained/147312) (Mar 19, 2025)
6. [Red Hat Enterprise Linux 9.8 Release Notes (`elfutils 0.194` & `debuginfod`)](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/9/html/9.8_release_notes/new-features)
7. [Oracle Linux 9.8 Update (`elfutils-debuginfod-client 0.194`)](https://docs.oracle.com/iaas/images/oracle-linux-9x/oracle-linux-9-8-2026-07-20-0.htm) (Aug 7, 2026)
8. [This Week in Package Management (Nixpkgs `separateDebugInfo` & `debuginfod`) — Andrew Nesbitt](https://nesbitt.io/2026/10/10/this-week-in-package-management.html) (Oct 10, 2026)
9. [`emdwp(1)` / `llvm-dwp` (`-continue-on-cu-index-overflow`) — Debian Manpages](https://manpages.debian.org/trixie/emscripten/emdwp.1.en.html)
