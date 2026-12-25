# Rust v0 Symbol Mangling Format (RFC 2603)

- **Batch**: `21513-b242` (`code-producer-seat`)
- **Track / Cells**: Track D (`D319`-`D321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Purpose and Design Properties

Introduced in RFC 2603 and adopted as the default rustc mangling scheme in recent Rust releases, the `v0` symbol mangling format encodes every Rust item that enters a binary's symbol table with four core guarantees:

1. **Unambiguous and reversible generic encoding**: Monomorphized generic arguments, `impl` blocks, and unnameable items are encoded unambiguously so profilers, debuggers, and backtraces can reconstruct concrete instantiations.
2. **Platform-independent ASCII alphabet**: Mangled names restrict themselves to safe identifier characters, avoiding punctuation (such as `.`) that holds special meaning in MSVC `.def` files or platform linkers.
3. **Unicode identifier support**: Non-ASCII Rust identifiers are encoded via a modified Punycode representation.
4. **Compactness and bounded demangling cost**: Backreferences compress repeated paths and types while keeping demangling computationally cheap.

## 2. Grammar and Crate-Root Encoding

A `v0` mangled symbol follows:

```text
symbol-name -> _R [decimal-number] path [instantiating-crate] [vendor-specific-suffix]
```

- **Prefix**: Every `v0` symbol begins with `_R` (optionally followed by a decimal encoding version).
- **Crate-root path (`C` tag)**: A crate root is encoded as `C` followed by a length-prefixed identifier and a base-62 disambiguator so multiple versions of a crate with the same name can coexist in one link unit without symbol collisions.
  - Example: `fn example() {}` in `mycrate` mangles to `_RNvCs15kBYyAo9fc_7mycrate7example` (demangling to `mycrate::example`, or `mycrate[ca63f166dbe9294]::example` in alternate hex disambiguator form).
  - Undisambiguated basic types (such as `f128`, encoded as `C4f128`) reuse crate-root syntax with a zero disambiguator; demanglers omit zero disambiguators (`f128`, never `f128[0]`).

## 3. Compiler Controls and Per-Item Overrides

| Control                         | Behavior                                                                                                                              |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `-C symbol-mangling-version=v0` | Explicitly selects `v0` mangling (now default on modern stable toolchains; `-C instrument-coverage` also enables `v0` automatically). |
| `#[no_mangle]`                  | Disables mangling on a function or static for C-ABI interop.                                                                          |
| `#[export_name = "..."]`        | Sets the exact exported linker symbol name.                                                                                           |
| `#[link_name = "..."]`          | Sets the exact imported symbol name inside an `extern` block.                                                                         |

## 4. Tooling and Compatibility Impact

- **Debuggers and Profilers**: Modern `gdb` and `lldb` include built-in `v0` demangling; older profilers, crash reporters, or flamegraph pipelines expecting legacy `_ZN...` symbols must be updated to link `rustc-demangle` or pipe symbols through `rustfilt` (e.g., `rustfilt _RNvCskwGfYPst2Cb_3foo16example_function` -> `foo::example_function`).
- **Backtrace Formatting**: Switching from legacy to `v0` alters formatted symbol text in stack traces and snapshot tests that match raw backtrace strings.

## 5. Sources

- The rustc book -- v0 Symbol Format: https://doc.rust-lang.org/rustc/symbol-mangling/v0.html
- The rustc book -- Symbol Mangling Overview: https://doc.rust-lang.org/rustc/symbol-mangling/index.html
- Rust Release Notes: https://doc.rust-lang.org/releases.html
  | Control | Behavior |
  | --- | --- |
  | `#[no_mangle]` | Disables mangling on a function or static for C-ABI interop. |
  | `#[export_name = "..."]` | Sets the exact exported linker symbol name. |
  | `#[link_name = "..."]` | Sets the exact imported symbol name inside an `extern` block. |
