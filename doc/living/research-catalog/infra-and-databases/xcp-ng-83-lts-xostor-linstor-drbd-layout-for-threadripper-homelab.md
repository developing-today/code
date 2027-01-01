---
slug: xcp-ng-83-lts-xostor-linstor-drbd-layout-for-threadripper-homelab
title: "Architecting an XCP-ng 8.3 LTS + XOSTOR (LINSTOR/DRBD) 3-Node Layout for Threadripper Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - xcp-ng-83-lts-and-xostor-linstor-drbd-2026-live-leaf-coalesce-auto-db-backups-and-xo-lite-2026.md
---

# Architecting an `XCP-ng 8.3 LTS` + `XOSTOR` (`LINSTOR`/`DRBD`) 3-Node Layout for Threadripper Homelab

## Starter Summary

Translates [`XCP-ng 8.3 LTS` + `XOSTOR` (`LINSTOR`/`DRBD`, Live Leaf Coalesce, auto `LINSTOR` DB backups, `XO Lite 0.25`)](xcp-ng-83-lts-and-xostor-linstor-drbd-2026-live-leaf-coalesce-auto-db-backups-and-xo-lite-2026.md) into a concrete bare-metal Threadripper virtualization + GPU-passthrough design.

## Key Questions for `r2` Promotion

1. **Replication Network & NVMe Tiering**: Size dedicated 10GbE/25GbE `DRBD` replication NICs and thin-LVM/ZFS backing pools for `XOSTOR`.
2. **GPU Passthrough & Rolling Updates**: Document PCIe GPU passthrough for `ComfyUI` VMs alongside `XCP-ng` Rolling Pool Update runbooks.

## Primary Citations

- [XCP-ng Blog — October 2026 Updates #1 for `XCP-ng 8.3 LTS`](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)

## Living Roc Host ABI Cross-Reference

Homelab-hosted `id` world sandboxes and browser/CLI clients under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `fdb9afa600c6`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
