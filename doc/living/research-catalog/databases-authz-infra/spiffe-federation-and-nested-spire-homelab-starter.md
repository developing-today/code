# SPIFFE Federation & Nested SPIRE Topologies for Homelab Talos Clusters and Multi-Region Fleet

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [SPIFFE & SPIRE (v1.15–v1.17.0): Workload Identity, ML-DSA, `SO_PEERPIDFD` & WIT-SVIDs](./spiffe-spire-workload-identity-k8s-talos-2026.md)

## Scope & Research Questions

1. Compare **Nested SPIRE** (single trust domain with downstream cluster servers attested via `trust_bundle_spiffe_workload_api` from `v1.15.3`) vs. **SPIFFE Trust Domain Federation** (`/spiffe/bundle` OIDC Discovery endpoint in `v1.17.0`) for linking a bare-metal Talos homelab cluster with cloud `Fleet` clusters.
2. Map hardware `tpm_devid` attestation on bare-metal Threadripper nodes + `k8s_clustertrustbundle` (`v1.16.1`) into CockroachDB 26.4, Cilium mTLS, and OpenBao.
3. Evaluate failure modes during WAN partition between homelab and cloud (SVID TTL sizing, stale federated bundle alerts `#7487`, and local autonomy).

## Initial Takeaways & Gaps

- **Takeaway**: SPIFFE federation preserves blast-radius isolation and local cluster autonomy during WAN splits, whereas nested SPIRE simplifies unified policy authoring within one trust domain.
- **Gap**: Needs `r2` reference Talos/Helm manifest and CockroachDB + Cilium integration runbook.
