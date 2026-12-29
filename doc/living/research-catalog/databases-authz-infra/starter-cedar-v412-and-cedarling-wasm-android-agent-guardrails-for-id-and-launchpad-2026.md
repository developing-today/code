# Starter Draft: Cedar `v4.12` & Cedarling Wasm/Android Agent Guardrails for `id` and `launchpad`

- **Category**: `databases-authz-infra`
- **Lane**: `research-library-lane4` (`lane4-b052`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [Cedar Policy `v4.12` Deep Dive](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)

## Goal

Embed Cedar `v4.12` (Rust native + Wasm/Android) as the deterministic ABAC and AI-agent tool-call guardrail layer alongside SpiceDB ReBAC.

## Implementation Sketch

1. **`launchpad` Agent Policy Gate**: Author Cedar `forbid`-overrides-`permit` policies governing autonomous tool calls (repo writes, cluster mutations, external calls), pre-parsed once into an immutable `PolicySet` handle and verified in CI with Cedar's SMT analyzer.
2. **Edge & Mobile Parity**: Compile the same Cedar policy bundle into `@janssenproject/cedarling_wasm` for Cloudflare Workers and `id`'s Rust/Android core (`cargo-ndk`) for offline-capable authorization checks.
3. **Structured Entity IDs**: Always pass JSON/typed `EntityUid` structs—never string-interpolated Cedar syntax—to prevent parser-normalization injection bugs.
