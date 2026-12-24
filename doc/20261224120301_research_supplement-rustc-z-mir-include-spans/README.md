# Rust Compiler Flag: `-Z mir-include-spans`

- **Batch / Cell**: `21513-b631` / Track I (`I832-I834`)
- **Primary Sources**: [rustc_session::config::MirIncludeSpans](https://doc.rust-lang.org/beta/nightly-rustc/rustc_session/config/enum.MirIncludeSpans.html); [The Rust Unstable Book -- `mir-include-spans`](https://doc.rust-lang.org/unstable-book/compiler-flags/mir-include-spans.html)
- **Status**: Internal compiler debugging flag (no stabilization tracking issue; intended for compiler development and MIR diagnostics)
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Purpose and `MirIncludeSpans` Modes

When inspecting Rust's Mid-level Intermediate Representation (MIR) via `-Z dump-mir=...` or `--emit=mir`, source-location span comments help map lowered MIR statements and terminators back to original source lines, but they also add diff noise across optimization passes.

`-Z mir-include-spans=<val>` configures `rustc_session::config::MirIncludeSpans`, an internal 1-byte enum with three variants:

| Variant (`-Z mir-include-spans=`) | Behavior                                                                                                                     |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `nll` (Default)                   | Emits extra span comments only during Non-Lexical Lifetimes (NLL) MIR dump passes; treated as `Off` in all other MIR passes. |
| `on`                              | Includes extra span comments in MIR pretty-printing across all MIR dump passes.                                              |
| `off`                             | Disables extra span comments everywhere, including NLL MIR dumps.                                                            |

## 2. Compiler Workflow Usage

- **Debugging MIR Optimization Passes**: Pass `-Z dump-mir=<filter> -Z mir-include-spans=on` when tracing which source expression produced a specific MIR statement or drop terminator across optimization stages.
- **Reducing Snapshot Diff Noise**: Pass `-Z mir-include-spans=off` when comparing MIR structure across line-number edits or writing MIR optimization tests where span changes would clutter diffs.
- **NLL / Borrow-Checker Inspection**: Leaving the default `nll` mode preserves source-span annotations in borrow-checker dumps without bloating general optimization dumps.

## 3. Stability Caveat

Because `-Z mir-include-spans` has no stabilization tracking issue and is explicitly marked internal to `rustc`, its output formatting and accepted values may change between nightly compiler releases. Do not depend on exact span-comment formatting in external tooling without pinning a nightly toolchain.

## 4. References

- [MirIncludeSpans in `rustc_session::config`](https://doc.rust-lang.org/beta/nightly-rustc/rustc_session/config/enum.MirIncludeSpans.html)
- [The Rust Unstable Book -- `mir_include_spans`](https://doc.rust-lang.org/unstable-book/compiler-flags/mir-include-spans.html)
