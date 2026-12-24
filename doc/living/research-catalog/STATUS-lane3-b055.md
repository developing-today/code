# Research Library Status Tracker — Lane 3 Batch `b055`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b055`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane3-b055`

| Slug                                                                       | Category                                                  | Lane                      | Status           | Last Researched | Next Refresh | Related Items                                                                                                                                                                                              | Issue / Tracking | Key Takeaways                                                                                                                                                                                                              | Gaps                                                                       |
| -------------------------------------------------------------------------- | --------------------------------------------------------- | ------------------------- | ---------------- | --------------- | ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| `typescript-7-native-go-compiler-and-71-beta-api-2026`                     | Compilers, Type Systems & Web Toolchains                  | `languages-apps-runtimes` | `r2`             | `2026-12-24`    | `2027-06-24` | `typescript-7-and-71-contentmappers-migration-for-id-web-starter`, `gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026`                                                              | `Refs #20785`    | Native Go TS 7.0 completed (`typescript-go` archived Sep 2026) with parallel parse/check/emit, LSP-native editor backend, `strict` default, and dropped ES5; 7.1 Beta (Oct 20, 2026) adds `typescript/sync                 | async                                                                      | ast`API +`contentMappers` | TS 7.1 GA date; stable `typescript-eslint` / `ts-morph` migration |
| `gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026` | Functional Languages, BEAM/JS Compilers & Wasm Toolchains | `languages-apps-runtimes` | `r2`             | `2026-12-24`    | `2027-06-24` | `gleam-119-ts-variant-ffi-and-wasm-formatter-patterns-for-roc-starter`, `roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026`                                                               | `Refs #20785`    | `v1.16–1.19` (Apr–Oct 2026) added direct Erlang abstract forms emit, TypeScript variant-checking FFI, JS source maps & compact `case`, fault-tolerant compilation, and Wasm compiler formatter API                         | No native AOT backend (BEAM/JS only)                                       |
| `wild-linker-and-rustc-codegen-cranelift-vs-lld-mold-rust-dev-cycles-2026` | Rust Toolchains, Linkers & Performance Engineering        | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24`    | `2027-06-24` | `wild-010-and-cg-clif-local-dev-profile-for-developing-today-code-starter`, `rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026` | `Refs #20785`    | Wild (`wild-linker/wild`) hit `0.10.0` (Aug 2026) with fast multi-core linking & Dioxus hot-patch fix (but avoid BTRFS); `cg_clif` targets 2× speedup in 2026 Rust Project Goal; Ruff enabled Linux x86-64 PGO in Aug 2026 | Wild incremental linking & 1.0 timeline; `cg_clif` stable rustup promotion |

## Starter Drafts Added in `lane3-b055`

- `typescript-7-and-71-contentmappers-migration-for-id-web-starter` (`r1`, refresh `2027-03-24`)
- `gleam-119-ts-variant-ffi-and-wasm-formatter-patterns-for-roc-starter` (`r1`, refresh `2027-03-24`)
- `wild-010-and-cg-clif-local-dev-profile-for-developing-today-code-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane3-b056+`

- `llvm-bolt-bray-tracing-and-stripped-elf-plo-vs-propeller-2026` (LLVM BOLT Oct–Nov 2026 RFCs: BRay execution tracing, stripped ELF optimization, AArch64 `pac-ret`, vs. Propeller basic-block sections)
- `zig-016-to-017-std-io-async-and-incremental-linking-2026` (Zig `std.Io` interface evolution, incremental ELF/Mach-O linking, and C ABI ergonomics)
- `wasm-component-model-wasi-03-async-streams-and-jco-2026` (WASI Preview 3 native async streams/futures and Rust/JS component bindings)
- `android-ndk-r29-16kb-alignment-audit-and-rust-jni-zero-copy-2026` (Feb 2027 Play Store 16KB enforcement readiness and JNI direct-buffer patterns)
