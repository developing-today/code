# Track H Supplement (H55-H57): Rust Release Profiles (LTO, Strip, Panic) & Static C-Runtime Linkage (crt-static)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Build, Packaging, Release & Distribution) -- `H55`, `H56`, `H57`
- **Created**: 2026-12-12T04:07:00Z

## 1. Scope & Motivation

Distributing ID as a single self-contained CLI/server binary across Linux distributions,
containers, and developer workstations requires balancing runtime speed, binary size,
compile time, and C-library (`glibc` vs. `musl`) portability. Cargo's release profile
settings and `rustc`'s `crt-static` target feature give fine-grained control over both
binary footprint and runtime linkage.

## 2. Cargo Release Profile & Linkage Controls (`H55`)

| Setting / Flag                                               | Effect                                             | Key Behavior & Caveats                                                                                                                                                                      |
| ------------------------------------------------------------ | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`strip = true`** (or `"symbols"` / `"debuginfo"`)          | Strips symbol table / debug info from final binary | `strip = true` is equivalent to `strip = "symbols"`; `strip = false` (`"none"`) disables stripping                                                                                          |
| **`lto`** (`"thin"`, `"fat"`, `"off"`) & **`codegen-units`** | Cross-crate Link-Time Optimization                 | Per Cargo Reference, no LTO is performed if `codegen-units = 1` is absent with `opt-level = 0`; `lto = "thin"` balances build speed and optimization                                        |
| **`panic = "abort"` vs. `"unwind"`**                         | Controls `-C panic` strategy                       | `"abort"` removes unwinding tables to shrink binaries, but disables `catch_unwind` recovery                                                                                                 |
| **`-C target-feature=+crt-static`**                          | Controls static vs. dynamic C runtime linkage      | Static by default on `x86_64-unknown-linux-musl` and other `musl` targets; on MSVC pass `RUSTFLAGS='-C target-feature=+crt-static'`; targets that do not support switching ignore this flag |

Primary references:

- The Cargo Book -- Profiles (`strip`, `lto`, `panic`, `debug-assertions`): https://doc.rust-lang.org/cargo/reference/profiles.html
- The Rust Reference -- Linkage (`crt-static`, `musl` targets, `staticlib` vs. `rlib`): https://doc.rust-lang.org/reference/linkage.html

## 3. Verifying Static Linkage & Build-Script Detection (`H56`)

- **Always Inspect the Output Binary**: Because targets that do not support switching
  CRT linkage silently ignore `+/-crt-static`, the Rust Reference recommends inspecting
  the resulting binary (e.g., `ldd` / `readelf -d`) in CI to verify expected linkage.
- **Compile-Time & Build-Script Detection**: Crates can branch on static CRT linkage
  via `#[cfg(target_feature = "crt-static")]` in Rust source or by checking whether
  `CARGO_CFG_TARGET_FEATURE` contains `"crt-static"` inside `build.rs`.
- **Separate Debug Symbols Before Stripping**: When shipping stripped release binaries
  for production servers, retain unstripped symbols (or split debuginfo) in a private
  symbol store so crash backtraces remain symbolizable.

## 4. Release Profile Recommendations for ID (`H57`)

1. **Define a Dedicated `[profile.dist]` Inheriting `release`**: Keep `[profile.release]`
   fast for local iteration, and put heavier release settings (`lto = "thin"`,
   `codegen-units = 1`, `strip = "symbols"`) in `[profile.dist]` for CI release builds.
2. **Ship Static Linux `musl` Artifacts for Zero-`glibc` Portability**: Build Linux
   CLI/container release binaries against `x86_64-unknown-linux-musl` /
   `aarch64-unknown-linux-musl` and assert static linkage in CI.
3. **Keep `panic = "unwind"` for Multi-Tenant Server Binaries**: Use `panic = "abort"`
   only for standalone CLI tools where a single task crash should exit immediately; keep
   `unwind` on servers if request handlers isolate panics per connection.
