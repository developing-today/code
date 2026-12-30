---
slug: talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026
title: "Talos Linux v1.12–v1.14 (Dec 2025 – Dec 2026): Atomic A/B Upgrades, Custom TPM PCRs, talosctl image cache-serve, Persistent /var/log & Image Factory Extensions"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - talos-v113-image-factory-and-cache-serve-for-threadripper-k8s.md
  - kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026.md
---

# `Talos Linux` `v1.12`–`v1.14` (Dec 2025 – Dec 2026): Atomic A/B Upgrades, Custom TPM PCRs, `talosctl image cache-serve`, Persistent `/var/log` & Image Factory Extensions

## Summary

Sidero Labs' API-driven, immutable Kubernetes OS **`Talos Linux`** (`v1.12` Dec 2025 -> `v1.13`/`v1.14` in 2026) eliminates SSH, shells, and package drift across bare-metal and VM fleets via content-hashed **atomic A/B partition upgrades** (with automatic boot-failure fallback and `talosctl rollback`). `v1.12+` added configurable **TPM disk-encryption PCRs** (`options.pcrs`), deterministic `/dev/mapper/luks2-<volume-id>` naming, CIS `1.12` API-server cipher defaults, `talosctl reboot --mode force`, rotated persistent `/var/log`, and **`talosctl image cache-serve`** (`--layout=flat`, multi-arch `--platform=linux/amd64,linux/arm64`) for local/air-gapped OCI registry mirrors.

## Architecture & Evolution

- **Zero-Drift Immutable Appliance Model**:
  - Nodes run a single content-hashed squashfs/UKI image managed exclusively over mTLS gRPC (`talosctl` / `Omni`), removing general-purpose userspace packages that dominate traditional Ubuntu node CVE scans.
  - Custom kernel modules (`DRBD`, NVIDIA/AMD GPU drivers, iSCSI, QEMU guest agent) are compiled cleanly into custom schematic images via the **Talos Image Factory**.
- **`v1.12.0` Operational Milestones (Dec 22, 2025 -> `v1.13`/`v1.14` 2026)**:
  - **Configurable TPM PCRs & LUKS2 Naming**: Replaced hard-coded PCR 7/11 with `options.pcrs` and predictable `/dev/mapper/luks2-<volume-id>` paths.
  - **Local OCI Cache Serving**: `talosctl image cache-create --layout=flat --platform=linux/amd64,linux/arm64` + `talosctl image cache-serve` serves a read-only OCI mirror over HTTP/HTTPS for homelab/edge clusters.
  - **Hardened Defaults & Safety**: Locked `machine.features.rbac`, `apidCheckExtKeyUsage`, and `disablePodSecurityPolicy` to `true`, preserved UEFI boot order when an entry already exists, and added `talosctl reboot --mode force` for stuck kubelet shutdowns.

## Design Trade-Offs & Failure Modes

- **Strict Two-Minor Security Support Window**: Sidero Labs provides security updates only for the **two latest minor releases** (e.g., `v1.13.x` & `v1.12.x`, moving with `v1.14`)—requiring disciplined scheduled A/B upgrades rather than multi-year LTS stagnation.
- **Stateful Node Debugging Requires Mental Shift**: Without SSH/bash on the host, debugging stuck disks, `DRBD` volumes, or GPU PCIe errors relies on `talosctl dmesg`/`read`/`logs` and privileged ephemeral debug pods.

## Cross-Platform, Wasm & Android Implications

- Multi-arch `linux/amd64` + `linux/arm64` schematics run identically on bare-metal Threadripper servers, `XCP-ng 8.3` VMs, ARM SBCs, and cloud VMs.

## Concrete Relevance to `developing-today/code`

- **Threadripper Homelab & `Fleet` Nodes**: Design **[a `Talos v1.13+` Image Factory schematic & `talosctl image cache-serve` layout for Threadripper K8s](talos-v113-image-factory-and-cache-serve-for-threadripper-k8s.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Talos v1.12.0` (Dec 22, 2025) features (CIS `1.12` cipher suites, `options.pcrs`, `/dev/mapper/luks2-<volume-id>`, `talosctl reboot --mode force`, persistent `/var/log`, `talosctl image cache-serve` `--layout=flat` + multi-arch `--platform`, UEFI boot-order fix), `v1.13`/`v1.14` support matrix & two-latest-minor security policy are verified from `github.com/siderolabs/talos/discussions/12469`, `docs.siderolabs.com/talos/v1.14/getting-started/support-matrix`, and `stribog.com` (Jun/Dec 2026).
- **Vendor Claim Attribution**: The "280 critical CVEs vs. zero" comparison against Ubuntu 22.04.05 is explicitly attributed to Sidero Labs' own September 2025 scan against `Talos 1.11.0`.

## Primary Citations

- [GitHub — `siderolabs/talos` `v1.12.0` Release Discussion (`#12469`, Dec 22, 2025)](https://github.com/siderolabs/talos/discussions/12469)
- [Sidero Labs Docs — `Talos v1.14` Support Matrix (`Omni` & Platform Tiers)](https://docs.siderolabs.com/talos/v1.14/getting-started/support-matrix)
- [Stribog — `Talos Linux` Immutable Kubernetes OS Security & Operations Analysis (Jun–Dec 2026)](https://stribog.com/blog/talos-linux-immutable-kubernetes-os-security-case)
