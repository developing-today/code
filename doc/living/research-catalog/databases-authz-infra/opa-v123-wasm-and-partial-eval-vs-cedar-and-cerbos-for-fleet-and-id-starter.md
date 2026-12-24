# OPA v1.23 Wasm & Partial Evaluation vs Cedar and Cerbos for Fleet & id (Starter Draft)

- **Slug**: `opa-v123-wasm-and-partial-eval-vs-cedar-and-cerbos-for-fleet-and-id-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter draft — queued for `r2` benchmark & CI policy audit)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [Open Policy Agent (OPA) v1.0–v1.23.2+ Rego v1, Wasm & 2026 Advisories](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)
  - [Cerbos ePDP Wasm PBAC & Query Plan](./cerbos-epdp-wasm-pbac-query-plan-2026.md)
  - [SPIFFE/SPIRE Workload Identity on K8s & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)

## Research Questions for `r2`

1. **Wasm Bundle Size & Cold-Start Latency**: Measure `opa build -t wasm` (`v1.23.3+`) vs. `cedar-policy` Rust/Wasm vs. `Cerbos` ePDP Wasm on Cloudflare Workers and `wasmtime` inside `id`.
2. **Partial Evaluation Pushdown**: Compare OPA Partial Evaluation residual ASTs vs. Cerbos Query Plan for pushing authorization filters into PostgreSQL/SQLite queries in `Super` and `Launchpad`.
3. **AI Agent Tool-Call Enforcement**: Prototype a Rego `v1` + `regal lint` policy bundle for gating `Super` MCP tool invocations alongside SPIFFE workload identities.
