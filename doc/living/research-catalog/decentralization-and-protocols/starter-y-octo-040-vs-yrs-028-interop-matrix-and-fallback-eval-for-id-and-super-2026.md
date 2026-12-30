# Starter Draft: `y-octo 0.4.0` vs. `yrs 0.28.2` Interop Matrix & Fallback Eval for `id` and `super`

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b050`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [`y-octo 0.4.0` vs. `yrs 0.28.2` Deep Dive](./y-octo-040-affine-rust-yjs-crdt-2025-2026-vs-yrs-028-y-crdt-795-wasm-interop-and-lean-formalization-2026.md)

## Concrete CI & Architecture Plan

1. **3-Way Differential Fuzzing**: Run property-based out-of-order merge tests across `yrs 0.28.2`, `y-octo 0.4.0`, and JS `yjs` in CI (inspired by the 238/238 cross-engine smoke suite) to catch convergence regressions like `y-crdt#798` before release.
2. **Decode-Depth Stress Test**: Test `y-octo 0.4.0` against the same 600–5,000-level nested `Any`/shared-type adversarial updates that overflow `yrs 0.28.2` on a 1 MiB stack.
