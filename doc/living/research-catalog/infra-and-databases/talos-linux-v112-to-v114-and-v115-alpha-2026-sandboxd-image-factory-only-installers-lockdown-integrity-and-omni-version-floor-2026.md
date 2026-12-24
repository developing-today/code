---
slug: talos-linux-v112-to-v114-and-v115-alpha-2026-sandboxd-image-factory-only-installers-lockdown-integrity-and-omni-version-floor-2026
title: "Talos Linux v1.12–v1.14 & v1.15 Alpha (2026): sandboxd Workload Isolation, Image Factory-Only Installers, lockdown=integrity Secure Boot, K8s 1.33–1.37 & Omni Support Floor"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - talos-v114-image-factory-and-sandboxd-upgrade-plan-for-homelab.md
  - kubernetes-v136-haru-apr-2026-user-namespaces-stable-dra-prioritized-list-partitionable-gpus-and-device-taints-2026.md
---

# `Talos Linux` `v1.12`–`v1.14` & `v1.15` Alpha (2026): `sandboxd` Workload Isolation, `Image Factory`-Only Installers, `lockdown=integrity` Secure Boot, K8s `1.33`–`1.37` & `Omni` Support Floor

## Summary

Through **`Talos Linux v1.12`**, **`v1.13`** (Apr–May 2026), **`v1.14`** (Sep 18, 2026; `v1.14.4` Oct 16, 2026), and **`v1.15` Alpha** (late 2026), Sidero Labs hardened its `<80 MB` SquashFS, shell-free, API-driven Kubernetes OS with **`sandboxd` workload isolation**, **`Image Factory`-exclusive installer images** (retiring `ghcr.io/siderolabs/installer`), default **`lockdown=integrity`** on Secure Boot builds, CIS `1.12` API-server TLS cipher suites, non-destructive UEFI boot-entry creation, and **Kubernetes `1.33`–`1.37`** support.

## Architecture & Evolution

- **Zero-Shell Immutable Core (`machined` PID 1)**:
  - No `systemd`, no SSH, no GNU utilities, no `busybox`, no passwords—all control-plane actions flow through mutual-TLS `talosctl` APIs, with machine secrets isolated on `STATE`, disposable container state on `EPHEMERAL`, and fast `kexec` A/B upgrades.
- **2026 Release Milestones (`v1.12` -> `v1.14` -> `v1.15` Alpha)**:
  - **`v1.12`**: Hardened default Kubernetes API-server TLS cipher suites (CIS `1.12`) and stopped overwriting existing UEFI boot order (creating an entry only if absent).
  - **`v1.13` (Apr–May 2026)**: Supported Kubernetes `1.31`–`1.36`.
  - **`v1.14` (Sep 2026)**: Added **`sandboxd`** workload isolation, defaulted Secure Boot images to **`lockdown=integrity`**, moved installer images exclusively to **`factory.talos.dev`** (`Image Factory`), and expanded Kubernetes support to **`1.33`–`1.37`**.

## Design Trade-Offs & Failure Modes

- **Short Community Support Window**: Sidero Labs ships ~3 minors/year and officially ends community support for a minor when the next minor lands (even when occasional backport patches ship). Never skip multiple minors in a single jump—large gaps (e.g., `1.7` -> `1.11`) can trigger `"no space left on device"` boot failures.
- **`Omni v1.11.0+` Strict Version Floor**: Starting with `Omni v1.11.0`, `Omni` refuses to start if _any_ registered machine runs a Talos release below its minimum supported version—plan rolling minor upgrades before upgrading `Omni`.

## Cross-Platform, Wasm & Android Implications

- `x86_64` and `aarch64` bare-metal, AWS, and GCP Tier-1 support—with `Image Factory` schematics bundling `DRBD`/`LINSTOR`, NVIDIA/AMD GPU, or `iSCSI` system extensions cleanly into reproducible bootable images.

## Concrete Relevance to `developing-today/code`

- **Homelab Upgrade Runbook**: Document **[a `Talos v1.14` `Image Factory` + `sandboxd` rolling upgrade plan for the Threadripper homelab](talos-v114-image-factory-and-sandboxd-upgrade-plan-for-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Talos v1.12` CIS `1.12` TLS cipher defaults & UEFI boot-order fix (`github.com/siderolabs/talos/discussions/12469`), `v1.13` (K8s `1.31`–`1.36`), `v1.14.0` (Sep 18, 2026; `sandboxd`, `Image Factory`-only installers retiring `ghcr.io/siderolabs/installer`, Secure Boot `lockdown=integrity`, K8s `1.33`–`1.37`), `v1.15` alpha, `<80 MB` SquashFS, `kexec` reboots, and `Omni v1.11.0+` minimum-version startup gate are verified directly from `docs.siderolabs.com`, `github.com/siderolabs/talos`, and `safeguard.sh` (Oct 24, 2026).

## Primary Citations

- [Sidero Labs Docs — `Talos Linux v1.14` Support Matrix (K8s `1.33`–`1.37` & `v1.15` Window)](https://docs.siderolabs.com/talos/v1.14/getting-started/support-matrix)
- [Safeguard — `Talos Linux` `v1.12`–`v1.15` Alpha Release History, `sandboxd`, `Image Factory` & `Omni` Floor (Oct 24, 2026)](https://safeguard.sh/resources/blog/bottlerocket-and-talos-linux-release-history-immutable-container-os-versions-updates-and-support)
- [GitHub — `siderolabs/talos` `v1.12.0` Discussion (CIS `1.12` Cipher Suites & UEFI Boot Order Fix)](https://github.com/siderolabs/talos/discussions/12469)
