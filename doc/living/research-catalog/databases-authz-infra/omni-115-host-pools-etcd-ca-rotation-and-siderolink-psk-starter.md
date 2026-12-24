# Omni 1.15 Host Pools, Etcd CA Rotation & SideroLink PSK Runbook (Starter Draft)

- **Slug**: `omni-115-host-pools-etcd-ca-rotation-and-siderolink-psk-starter`
- **Category**: Talos Linux & Homelab Fleet Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Sidero Omni 1.14–1.15.1 & Talos 1.15 Contract: FIPS 140-3, Etcd CA Rotation, Host Pools & SideroLink PSKs (2026)](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Capture concrete homelab & `fleet` adoption steps for Omni `1.15.1` + Talos `1.15`:

1. Audit any `omnictl serviceaccount create` scripts for explicit `--role` and strip legacy `cluster.etcd.ca` patches before upgrading.
2. Evaluate a Kubernetes-less **Host Pool** on Threadripper hardware for Talos VMs + SMART disk monitoring + SideroLink WireGuard PSKs.
