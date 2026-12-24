# Research Library Status — Lane 3 Batch `b059`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b059`
- **Bundle**: `research-library-lane3-b059-v1`
- **Base Commit**: `ccbc803b5ea95b7aedafe4174376f1a9dd63b813`
- **Completed At**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Batch Items

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `llvm-propeller-and-dtlto-distributed-thinlto-vs-bolt-2026` | Compiler Optimization & Distributed LTO | `languages-apps-runtimes` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `llvm-dtlto-and-propeller-ci-pipeline-for-fleet-and-id-starter`, `llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026`, `cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026` | `Refs #20785` | Integrated `DTLTO` in ELF/COFF LLD distributes ThinLTO backends via JSON job specs (zero extraction for thin archives) but lacks basic-block sections; Propeller upstream targets 5%–10% AutoFDO gains; Linux 7.4 disabled LLVM `Profi` on build-time regressions | Track `rustc` DTLTO/Propeller plumbing; benchmark local/homelab DTLTO distributor |
| `windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026` | Dynamic Linking & PE/COFF ABI | `languages-apps-runtimes` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `windows-lld-link-ghash-and-reproducible-coff-ci-gate-for-rust-starter`, `wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026`, `mold-2421-rust-rewrite-emit-relocs-fix-vs-wild-and-rust-lld-2026` | `Refs #20785` | `wild`/`mold` are ELF-only; PE/COFF needs PDB/CodeView, SEH `.pdata`, `/GUARD:CF`, import libs; `lld-link /DEBUG:GHASH` cut Type Merge 19.21s → 4.20s & hashes PDBs via `xxh3-64`; `rust-lang/rust#71520` stalled purely on a modern benchmark | Run `lld-link` vs `link.exe` Windows workspace benchmark; audit `rust#129080` reproducibility |
| `roc-zig-compiler-codegen-10x-shrink-and-rust-host-c-abi-2026` | Functional Compilers & C-ABI Hosts | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `roc-pure-app-rust-host-c-abi-boundary-for-id-and-arcade-starter`, `roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026`, `zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026` | `Refs #20785` | Roc Zig rewrite cut LLVM codegen 10× (18k Rust → 1.7k Zig) with Canonical IR; `basic-cli v0.20.0` & `basic-webserver v0.13.1` validate pure-Roc + Rust-host C-ABI split (4.7s vs 165s release build); `roc#10317` highlights need for native+Wasm differential CI | Track builtins (`#9596`), refcounting, debug info & Zig 0.17 alignment |
| `llvm-dtlto-and-propeller-ci-pipeline-for-fleet-and-id-starter` | Build-Farm Distributed LTO | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `llvm-propeller-and-dtlto-distributed-thinlto-vs-bolt-2026`, `llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026` | `Refs #20785` | Starter spec for C/C++ DTLTO distributor on homelab Nix + Rust BOLT fallback | Pending homelab DTLTO benchmark |
| `windows-lld-link-ghash-and-reproducible-coff-ci-gate-for-rust-starter` | Windows Linker & Reproducibility | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026`, `wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026` | `Refs #20785` | Starter spec for `lld-link.exe` `/DEBUG:GHASH` + `/Brepro` + `/TIMESTAMP` CI gate | Pending Windows MSVC benchmark |
| `roc-pure-app-rust-host-c-abi-boundary-for-id-and-arcade-starter` | Roc Platform ABI & Dual CI | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `roc-zig-compiler-codegen-10x-shrink-and-rust-host-c-abi-2026`, `roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026` | `Refs #20785` | Starter spec for pinned Roc Zig-compiler Nix flake + native/Wasm differential test matrix | Pending Nix flake pin & `SpecConstr` test case |

## Newly Queued Next-Batch Candidates (Lane 3)

1. `llvm-mempgo-profile-guided-memory-optimization-and-jemalloc-2026` — LLVM MemPGO heap-layout optimization vs. allocator tuning on Rust/C++ servers.
2. `arm64ec-and-arm64x-windows-hybrid-abi-for-rust-and-zig-2026` — Windows ARM64EC/ARM64X hybrid DLL ABI thunks and `lld-link` support.
3. `android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026` — Android 17 WebView GPU pipeline and UniFFI async Kotlin coroutine FFI overhead.
4. `elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026` — Deep dive on ELF symbol version scripts, `RTLD_LOCAL`/`RTLD_DEEPBIND`, and `dlmopen` namespace limits.
