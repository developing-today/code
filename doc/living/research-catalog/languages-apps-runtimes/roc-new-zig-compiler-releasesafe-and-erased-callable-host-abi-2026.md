# Roc New Zig Compiler Nightlies (`-safe` ReleaseSafe) & Erased-Callable Host ABI (Late 2026)

- **Slug**: `roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026`
- **Category**: Compilers, Languages & Host ABIs
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Roc `-safe` Compiler CI & Six-Argument Erased-Callable Host ABI Starter](./roc-safe-compiler-ci-and-erased-callable-host-abi-starter.md)
  - [Zig 0.16 to 0.17-dev Refresh](./zig-016-to-017-dev-2026-refresh-self-hosted-x86-64-backend-30ms-elf-linker-14ms-build-system-and-addtranslatec-2026.md)
  - [Wasmtime Component Model & WASI 0.3.0 Refresh](./wasmtime-component-model-wasi-03-async-and-jco-2026-refresh.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By late December 2026, Roc's Zig-based new compiler reached **424 automated nightly releases** (`nightly-2026-12-22-a966966` latest) in [`roc-lang/nightlies`](https://github.com/roc-lang/nightlies/releases) while Zig itself shipped **v0.17.0** on October 1, 2026 ([JumpGrowth 2026](https://jumpgrowth.com/blog/top-programming-languages/)). Two late-2026 engineering shifts stand out for production platform authors: (1) Roc now publishes parallel **`ReleaseSafe` (`-safe`) compiler binaries** alongside `ReleaseFast` nightlies to defend against untrusted "pure" Roc code exploiting compiler bugs into silent memory corruption or effectful code emission, and (2) Roc platform hosts migrated to the **six-argument erased-callable ABI** with non-null `out_desc` storage across native and `wasm32` (`--opt=size`) targets ([roc-lang/roc #10770](https://github.com/roc-lang/roc/issues/10770)).

## 2. Architecture & 2026 Evolution

### 2.1 Dual `ReleaseFast` vs. `ReleaseSafe` (`-safe`) Compiler Nightlies

- **Threat Model**: Roc's core security pitch is that pure Roc applications/packages cannot perform arbitrary I/O—only the platform host exposes effects. However, a memory-safety bug (out-of-bounds read/write, integer overflow) inside a `ReleaseFast` Zig compiler binary could theoretically be triggered by adversarial pure Roc source to corrupt compiler memory and emit malicious effectful code.
- **Mitigation**: Every nightly (e.g., `nightly-2026-12-22-a966966` and `nightly-2026-12-22-a966966-safe`) ships a `ReleaseSafe` build with Zig's bounds and integer-overflow checks enabled so a compiler bug **panics deterministically** rather than silently corrupting memory ([roc-lang/nightlies](https://github.com/roc-lang/nightlies/releases)). Crucially, `roc version` reports the exact same nightly identifier (`nightly-2026-12-22-a966966`), so apps pinned to a nightly run unchanged under `-safe`.
- **Wasm Distribution**: Nightly assets include compressed WebAssembly artifacts (`echo.wasm.zst`) alongside macOS Apple Silicon, Linux, and Windows source/binary archives.

### 2.2 Six-Argument Erased-Callable Host ABI & Zig `0.16`/`0.17.0`

- **Host ABI Shift**: Platform hosts regenerated against late-2026 nightly glue moved from the older four-argument erased-callable function pointer convention to the **six-argument erased-callable ABI**, requiring explicit non-null `out_desc` storage ([roc-lang/roc #10770](https://github.com/roc-lang/roc/issues/10770)).
- **Zig `0.16` -> `0.17.0` Toolchain Context**: Zig `0.16` (early 2026) and `0.17.0` (October 1, 2026) deliver single-command cross-compilation across 40+ targets without Docker, explicit `std.Io` / async coroutines, and direct C ABI / `@cImport` interop—though pre-1.0 breaking changes require strict version pinning in platform repositories ([Zig 0.16 Review](https://blog.codercops.com/blog/zig-0-16-language-replacing-c-2026)).

## 3. Trade-Offs, Failure Modes & Limitations

- **ABI Drift on Nightlies**: Because Roc has no numbered `1.0` release yet, upgrading a pinned nightly without regenerating platform glue causes immediate runtime traps (`roc_crashed`) or UB from mismatched argument counts (e.g., 4-arg vs. 6-arg erased-callable pointers).
- **`-safe` Build Throughput Trade-Off**: `ReleaseSafe` compiler binaries run slower than `ReleaseFast`; the optimal split is `ReleaseFast` for local interactive dev loops and `-safe` in CI/sandboxed untrusted-cartridge compilation pipelines.
- **Zig Version Pinning**: Pre-1.0 Zig upgrades (`0.16` -> `0.17.0`) introduce breaking standard-library/build-script changes, so Nix flakes or pinned toolchains are mandatory.

## 4. Cross-Platform, Wasm & Android Implications

- **`wasm32` (`--opt=size`) Hosts**: Roc compiles cleanly to `wasm32` with size optimization, routing runtime traps through `roc_crashed` to the host.
- **Single-Toolchain Cross-Builds**: Zig's built-in C/C++ cross-compiler lets a single macOS or Linux CI box produce Linux ARM64, Android, and `wasm32` host artifacts without multi-stage container matrices.

## 5. Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`) Untrusted Cartridge Pipeline**: Use **`nightly-*-safe` (`ReleaseSafe`)** inside Launchpad / CI whenever compiling community-submitted or third-party pure Roc cartridges so compiler bugs fail closed instead of escaping the purity boundary.
- **Host ABI Gate**: Pin the Roc nightly hash and Zig `0.17.0` in Nix and add a CI smoke test verifying the 6-argument erased-callable ABI (including non-null `out_desc`) on both native and `wasm32 --opt=size` targets.

## 6. Verification & Epistemic Notes

- **Verified Facts**: `roc-lang/nightlies` release count (424), `nightly-2026-12-22-a966966` & `-safe` ReleaseSafe semantics, `echo.wasm.zst`, six-argument erased-callable ABI + `out_desc` (`roc-lang/roc #10770`), and Zig `0.17.0` (Oct 1, 2026) are verified from GitHub Releases/Issues and 2026 language trackers.
