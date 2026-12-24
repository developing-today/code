# Research Supplement: Rust Unstable Book -- `-Z no-codegen`

- **Batch**: `21513-b579` (`code-producer-seat`, backfill of released `21513-b578` cells)
- **Track / Items**: Track I (`I766-I768`)
- **Primary Source**:
  - The Rust Unstable Book: `no_codegen` -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/no-codegen.html
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Compiler-Internal Status and Purpose

In the Rust Unstable Book, `-Z no-codegen` is explicitly documented as having **no tracking issue** and therefore being internal to `rustc` rather than intended for general stabilization or end-user production builds.

When passed to `rustc`, `-Z no-codegen` instructs the compiler to run the compilation pipeline through analysis and MIR/monomorphization checks without running the backend code-generation phase (LLVM/Cranelift object emission). It is used primarily in compiler test suites, frontend/middle-end benchmarking, and diagnostic-only runs where backend codegen cost is unwanted.

## 2. Distinction from Stable `cargo check` (`--emit=metadata`)

While stable `cargo check` (built on `--emit=metadata`) skips codegen for normal user workflows and still produces `.rmeta` artifacts for downstream crates in a dependency graph, `-Z no-codegen` is an internal compiler switch that suppresses codegen directly inside `rustc` invocations (such as `ui` tests or standalone `rustc` harnesses) without guaranteeing `.rmeta` artifact contracts or stable CLI compatibility across nightly toolchains.

## 3. Build-System & CI Specification Takeaways

1. **Prefer Stable `cargo check` in User Pipelines**: Production CI specs and workspace validation rules should rely on `cargo check` / `--emit=metadata` rather than `-Z no-codegen`, which carries no stability commitment.
2. **Compiler-Diagnostic Isolation**: When benchmarking `rustc` front-end/typecheck/borrowck latency independently of LLVM backend time, `-Z no-codegen` provides a clean internal ablation toggle on pinned nightly toolchains.
3. **No-Tracking-Issue Guardrail**: Spec linters should flag any non-diagnostic build profile referencing compiler flags that have no upstream tracking issue.
