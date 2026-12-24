# rustc Unstable Compiler Flag: `-Z trace-macros` (Declarative Macro Expansion Tracing)

- **Batch**: `21513-b586` (`Track I`, cells `I775-I777`)
- **Primary References**:
  - The Rust Unstable Book (`trace_macros`): `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/trace-macros.html`
  - The Little Book of Rust Macros -- Debugging (`trace_macros!` and `-Z trace-macros`): `https://lukaswirth.dev/tlborm/decl-macros/minutiae/debugging.html`

## Scope and Purpose

The nightly `rustc` compiler flag `-Z trace-macros` instructs the compiler to emit diagnostic notes logging every declarative (`macro_rules!`) macro invocation and its step-by-step expansion before each recursive expansion step completes. The Rust Unstable Book documents `trace_macros` as an internal compiler flag with no public stabilization tracking issue, intended for diagnosing complex or deeply recursive declarative macros.

## CLI Invocation vs. In-Source `trace_macros!` Directive

Rust provides two ways to enable macro expansion tracing on nightly toolchains:

| Mechanism                                      | Scope of Tracing                                                    | Invocation Form                                                                              |
| ---------------------------------------------- | ------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `-Z trace-macros`                              | Whole-crate (all declarative macro invocations compiled by `rustc`) | `cargo +nightly rustc --profile=check -- -Z trace-macros`                                    |
| `trace_macros!(true)` / `trace_macros!(false)` | Fine-grained lexical region inside source code                      | Requires `#![feature(trace_macros)]` and toggling `true`/`false` around specific invocations |

When combined with `-Z unstable-options --pretty=expanded` (or `cargo expand`), developers can inspect both the intermediate recursive expansion trace and the final expanded source output.

## Diagnostic Mechanics and Practical Use Cases

1. **TT-Muncher and Recursive Macro Debugging**: Deeply recursive `macro_rules!` patterns (such as token-tree munchers that peel one token at a time via `($_tt:tt $($rest:tt)*) => { each_tt!($($rest)*); }`) often fail with opaque "no rules expected the token ..." errors. `-Z trace-macros` prints each `expanding ...` and `to ...` step in order so the exact failing recursion depth and token stream are visible.
2. **Complement to `log_syntax!`**: While `-Z trace-macros` logs every expansion step globally, `log_syntax!` offers targeted token inspection at specific arms; `-Z trace-macros` avoids editing source files when investigating third-party or generated macro invocations.
3. **Whole-Crate Noise Management**: Because `-Z trace-macros` traces standard-library and transitive macro invocations across the crate (such as `println!`, `vec!`, or `format_args!`), redirecting stderr to a file or narrowing with `trace_macros!(true)` / `trace_macros!(false)` is standard practice for large crates.

## Operational Caveats

- **Nightly-Only / Internal**: No stabilization tracking issue exists; trace formatting and diagnostic wording are not part of any stable `rustc` contract.
- **Declarative-Focused**: Primarily targets `macro_rules!` step-by-step expansion tracing rather than arbitrary procedural macro internal logic (for full final expansion of procedural macros, `cargo expand` or `--pretty=expanded` is used alongside it).
