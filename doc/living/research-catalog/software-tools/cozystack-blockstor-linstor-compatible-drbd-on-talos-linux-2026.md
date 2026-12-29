---
slug: cozystack-blockstor-linstor-compatible-drbd-on-talos-linux-2026
title: "Cozystack Blockstor (Aug 2026): CRD-Native LINSTOR-Compatible DRBD 9.3 + LUKS Storage on Talos Linux"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - cozystack-blockstor-vs-piraeus-linstor-on-talos-homelab.md
---

# `Cozystack` `Blockstor` (Aug 2026): CRD-Native `LINSTOR`-Compatible `DRBD 9.3` + `LUKS` Storage on `Talos Linux`

## Summary

In August 2026, **Cozystack** introduced **`Blockstor`**—a Kubernetes-CRD-native, **LINSTOR-API-compatible** storage control plane designed to replace `linstor-server`'s synchronous node-polling controller while keeping existing `linstor` CLI, CSI, and Piraeus integrations intact on **`Talos Linux`** (`ghcr.io/siderolabs/drbd` `9.3.3` system extension) with `DRBD -> LUKS -> STORAGE` layering.

## Architecture & Evolution

- **Why Cozystack Replaced `linstor-server`'s Controller**:
  - After years running LINSTOR in production, Cozystack hit an architectural model limit: the upstream LINSTOR controller is **request-based**, polling nodes synchronously in real time on most API calls to assemble responses.
- **`Blockstor` Components (Aug 4, 2026)**:
  - **Stateless LINSTOR-Compatible REST Frontend**: Backed by Kubernetes CRDs so existing `linstor` CLI, CSI driver, and Piraeus tooling work without client rewrites.
  - **`blockstor-satellite` DaemonSet**: Manages node-level `DRBD -> LUKS -> STORAGE` (`drbdadm`, `lvs`, `zfs`, `cryptsetup`), supporting volume-level LUKS encryption, constraint-based auto-placement (zones, node properties, replica spreading), TieBreaker/quorum policies, and an optional **DRBD-free single-replica** (diskful or diskless) mode.
- **`Talos Linux` Integration**:
  - Immutable `Talos Linux` loads `DRBD` via the official `ghcr.io/siderolabs/drbd` (`9.3.3`) system extension—requiring kernel module enablement in the Talos image factory before deploying Piraeus/Blockstor.
- **Verification Rigor**:
  - Cozystack validates `Blockstor` with 108 `envtest` integration tests against the real `linstor` Python client, Docker loopback `drbdmeta`/`drbdadm` contract tests, **89 end-to-end Talos + QEMU real-DRBD scenarios**, and `v0.1.11` closing **48 upstream `linstor-server` bug-tracker edge cases**.

## Design Trade-Offs & Failure Modes

- **Early Release Maturity**: `Blockstor` (`v0.1.x` in Aug 2026) is far younger than LINBIT's battle-tested `linstor-server`; homelab/production adopters must weigh CRD-native simplicity against upstream LINBIT enterprise support.
- **Talos Extension Pinning**: Upgrading Talos Linux without matching the `siderolabs/drbd` kernel-module extension breaks DRBD volume attachment at boot.

## Cross-Platform, Wasm & Android Implications

- Pure Linux/Kubernetes/Talos bare-metal & KubeVirt infrastructure (x86-64/ARM64); pairs with Drew's Threadripper homelab cluster and declarative Nix/Talos image builds.

## Concrete Relevance to `developing-today/code`

- **Homelab & `Fleet` Storage**: Evaluate **[`Cozystack` `Blockstor` vs. `Piraeus`/`LINSTOR` + `DRBD 9.3` on `Talos Linux` homelab](cozystack-blockstor-vs-piraeus-linstor-on-talos-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Blockstor` architecture (CRD-backed stateless LINSTOR REST frontend, `blockstor-satellite` DaemonSet, `DRBD -> LUKS -> STORAGE`, DRBD-free mode, TieBreaker/quorum, 108 integration tests, 89 Talos+QEMU E2E DRBD scenarios, `v0.1.11` closing 48 `linstor-server` edge cases) and `ghcr.io/siderolabs/drbd` (`9.3.3`) Talos extension are verified from `cozystack.io` (Aug 4, 2026), `kubernetes.io`, and `github.com/container-registry/talos-extensions`.

## Primary Citations

- [Cozystack Blog — `Blockstor`: A `LINSTOR`-Compatible Storage System for Kubernetes (Aug 4, 2026)](https://cozystack.io/blog/2026/08/blockstor-linstor-compatible-storage-for-kubernetes/)
- [GitHub — `container-registry/talos-extensions` (`ghcr.io/siderolabs/drbd` `9.3.3`)](https://github.com/container-registry/talos-extensions/blob/main/README.md)
- [Kubernetes Blog — DIY Cloud with `Talos Linux`, `DRBD` & `Piraeus`/`LINSTOR`](https://kubernetes.io/blog/2024/04/05/diy-create-your-own-cloud-with-kubernetes-part-2/)
