# Gleam 1.19 TS Variant FFI & Wasm Formatter Patterns for Roc (Starter Draft)

- **Slug**: `gleam-119-ts-variant-ffi-and-wasm-formatter-patterns-for-roc-starter`
- **Category**: Functional Compiler UX & Wasm Tooling
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Gleam 1.16–1.19: Erlang Abstract Forms, TypeScript Variant FFI & Wasm Compiler API (2026)](./gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Apply two Gleam `v1.19` compiler UX lessons to Roc and ROC Arcade web tooling:

1. **Wasm Compiler + Formatter API**: Expose client-side formatting and fault-tolerant diagnostics alongside compilation in browser playgrounds.
2. **Generated TypeScript Variant Helpers**: Auto-generate typed TS discriminator guards for Roc tagged unions crossing Wasm/JS host boundaries.
