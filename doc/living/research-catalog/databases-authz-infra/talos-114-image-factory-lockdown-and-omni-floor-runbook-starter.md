# Talos 1.14 Image Factory, lockdown=integrity & Omni Floor Runbook (Starter Draft)

- **Slug**: `talos-114-image-factory-lockdown-and-omni-floor-runbook-starter`
- **Category**: Immutable Kubernetes OS & Homelab Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Talos Linux 1.14 (sandboxd, lockdown=integrity, Image Factory-Only & Omni Floor) vs. AWS Bottlerocket TUF (2026)](./talos-114-sandboxd-image-factory-only-and-bottlerocket-tuf-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Standardize homelab Talos `1.14+` upgrades for the Threadripper cluster:

1. **Image Factory Migration**: Replace any remaining `ghcr.io/siderolabs/installer` URIs with pinned `factory.talos.dev` schematic IDs carrying signed system extensions compatible with Secure Boot `lockdown=integrity`.
2. **Omni Version-Floor Guard**: Script a pre-upgrade inventory check ensuring all registered machines exceed Omni `v1.11.0+`'s minimum Talos floor before upgrading Omni.
