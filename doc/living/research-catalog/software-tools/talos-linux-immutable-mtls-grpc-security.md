# Talos Linux: Immutable, API-Driven Kubernetes OS Security Model

- **Status**: Starter Draft
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`b010`)
- **Last Verified**: 2026-12-21
- **Related Issues**: `#20785`
- **Related Catalog Entries**:
  - [CockroachDB Multi-Region Architecture](cockroachdb-multi-region-pebble-survival-goals.md)
  - [Lane 4 Batch 010 Status](../STATUS-lane4-b010.md)

## Summary

**Talos Linux** (MPL-2.0, Sidero Labs) is an immutable, minimal Linux distribution purpose-built for Kubernetes nodes—eliminating SSH, interactive shells, and package managers (`< 50` OS binaries, ~100 MB footprint) in favor of a single declarative machine YAML and a mutual-TLS (**mTLS**) gRPC API.

## Security & Lifecycle Highlights

- **Zero Drift & Atomic Upgrades**: The root filesystem is read-only and ephemeral; OS and Kubernetes upgrade together as a single atomic, rollback-safe OCI image, with SELinux, CIS defaults, and trusted boot enabled out of the box.
- **Fleet & Enterprise Layer**: Open-source Talos Linux (MPL-2.0) keeps all core security features ungated, while Talos Omni / Enterprise add fleet lifecycle orchestration, FIPS 140-3 builds, schematic-specific SBOMs, curated VEX, and signed build attestations.

## Open Research Questions

- Integrating Talos Linux schematic image factory extensions (DRBD/LINSTOR/iSCSI/NVIDIA) with reproducible Nix-managed homelab cluster definitions.

## Verified References

- [Talos Linux: Immutable OS for Bare Metal Kubernetes — Sidero Labs](https://www.siderolabs.com/talos-linux)
