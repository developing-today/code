# OpenBao & HashiCorp Vault Secrets Management on Kubernetes & Talos Linux

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

Hardening **Talos Linux** clusters with eBPF runtime controls ([Cilium eBPF & Tetragon Runtime Security](../software-tools/cilium-tetragon-ebpf-kubernetes-runtime-security.md)) requires eliminating static secrets from CLI flags, environment variables, and unencrypted `etcd` manifests. **OpenBao** (the Linux Foundation / OpenSSF MPL-2.0 fork of HashiCorp Vault) provides open-source dynamic secrets, PKI issuance, Raft integrated storage, and Kubernetes CSI / External Secrets Operator integration without BSL licensing constraints.

## Research Questions for `r2` Promotion

1. **Auto-Unseal on Bare-Metal Talos**: Compare Cloud KMS auto-unseal, Transit auto-unseal across clusters, and Shamir/HSM strategies when operating self-hosted Talos nodes.
2. **Delivery Without CLI/Env Exposure**: Evaluate Secrets Store CSI Driver (tmpfs mounts) vs. External Secrets Operator (`ExternalSecret` → Kubernetes `Secret` with KMSv2 `etcd` encryption) so Tetragon `execve` logs never observe secret values.
3. **Storage & HA Topology**: Map OpenBao Raft integrated storage onto LINSTOR/DRBD vs. local NVMe PVCs on Talos, including snapshot backup to R2.
4. **Dynamic DB & SPIFFE/Workload Identity**: Assess Kubernetes ServiceAccount JWT auth and short-lived database credentials for PostgreSQL/CockroachDB/ClickHouse workloads.

## Related Catalog Entries

- [Cilium eBPF & Tetragon Runtime Security on Talos Linux](../software-tools/cilium-tetragon-ebpf-kubernetes-runtime-security.md)
- [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Initial Sources

- [H2 Security — Tetragon Runtime Detection on Talos Linux (Sep 25, 2026)](https://h2security.io/secure/tetragon-runtime-detection-talos/)
