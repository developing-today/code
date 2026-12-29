# Starter: OpenBao Declarative Self-Init and HA Secrets on Kubernetes (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [OpenBao (`v2.4`–`v2.7.3`) Deep Dive](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md)

## When to Use This Pattern

Use OpenBao **`v2.7.3+`** when you want an MPL-2.0, zero-root-token secrets & PKI control plane on Kubernetes/Talos with declarative audit logging from boot and native Valkey/PostgreSQL/JWT-CEL integration.

## Minimal Day-0 Architecture Checklist

1. **Auto-unseal first**: Configure cloud KMS auto-unseal (preferred) or the supported `static` seal (do not use the removed `aead` seal). Declarative `initialize` blocks require auto-unseal.
2. **Bootstrap single-node, then join HA**: Run initial `initialize` blocks on node 0 only (to avoid split-brain Raft), then scale to 3 Raft voters — or point OpenBao at HA PostgreSQL using `physical.FencingHABackend`.
3. **Declare audit devices in HCL**: Configure file or HTTP webhook audit sinks declaratively so every request (including self-init) is audited and `SIGHUP`-reloadable.
4. **Wire workload identity**: Mount JWT/OIDC auth backed by [SPIFFE/SPIRE](./spiffe-spire-workload-identity-k8s-talos-2026.md) SVIDs with `v2.5+` CEL program roles instead of static Kubernetes tokens.
5. **Plan Day-2 reconciliation & upgrades**: Manage post-bootstrap roles/policies via OpenTofu/Crossplane, and schedule quarterly minor upgrades to stay inside OpenBao's active security-support window.

## Verification Gates

- Confirm zero unrevoked root tokens exist after first boot (`bao token lookup` fails for root, audit log records full `initialize` sequence).
- Test `SIGHUP` audit reload and verify dynamic credential minting (e.g., `database/valkey` or PKI `allowed_ip_sans_cidr`).
