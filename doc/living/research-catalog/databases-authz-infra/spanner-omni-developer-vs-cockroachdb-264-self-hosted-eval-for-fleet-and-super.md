# Starter Draft: Spanner Omni Developer vs. CockroachDB 26.4 Self-Hosted Evaluation for Fleet & Super

- **Slug**: `spanner-omni-developer-vs-cockroachdb-264-self-hosted-eval-for-fleet-and-super`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b053`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [CockroachDB v26.2 LTS / v26.4 GA and Google Cloud Spanner Omni (2026 Refresh)](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
- **Related Articles**:
  - [CockroachDB LTS vs. Innovation & C-SPANN Eval for Super](./cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super.md)
  - [Spanner Graph GQL vs. Self-Hosted Graph for Atlas & Fleet](./spanner-graph-gql-vs-self-hosted-graph-for-atlas-and-fleet.md)

## Evaluation Scope

Determine whether **Spanner Omni Developer** (`2026.r4-lts` / `2026.r5.2`, single-server macOS/Linux) can serve as a high-fidelity local integration test target for GCP Spanner Graph + relational workloads in **Atlas/Fleet**, and benchmark **CockroachDB `v26.4`** post-quantum TLS (`X25519MLKEM768`) + secondary-index TTL for self-hosted **Super** deployments.

## Open Questions to Verify in Next Pass

1. **Client TLS Interop**: Verify whether `sqlx`/`tokio-postgres` (Rustls) negotiates `X25519MLKEM768` cleanly against CockroachDB `v26.4` without proxy fragmentation issues behind Cloudflare Tunnel or Envoy/Cilium Gateway.
2. **Spanner Omni Local Footprint**: Measure idle RAM/CPU of Spanner Omni single-server (<= 4 vCPUs) vs. `cockroach start-single-node` inside a Nix devShell on macOS Apple Silicon and Linux CI.
3. **Developer Edition Security Boundary**: Reconcile the `2026.r4-lts` release note enabling TLS/mTLS in Developer edition against the product page's exclusion list before deciding whether staging clusters can use Developer edition.
4. **Upgrade Path Verification**: Document a repeatable `v25.4 -> v26.2 -> v26.4` upgrade checklist so any future self-hosted cluster lands on the annual `.4` skip-level track.
