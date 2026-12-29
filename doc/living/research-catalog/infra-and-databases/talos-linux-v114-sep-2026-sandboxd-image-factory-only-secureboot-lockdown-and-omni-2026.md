---
slug: talos-linux-v114-sep-2026-sandboxd-image-factory-only-secureboot-lockdown-and-omni-2026
title: "Talos Linux v1.10–v1.14 (Sep 2026): sandboxd Isolation, Image Factory-Only Installers, UKI SecureBoot (lockdown=integrity), kexec A/B Rollback & Omni Floors"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - talos-v114-self-hosted-image-factory-and-custom-uki-secureboot-for-homelab.md
---

# `Talos Linux` `v1.10`–`v1.14` (Sep 2026): `sandboxd` Isolation, `Image Factory`-Only Installers, UKI `SecureBoot` (`lockdown=integrity`), `kexec` A/B Rollback & `Omni` Floors

## Summary

By **`Talos Linux v1.14.0`** (tagged Sep 3, 2026), Sidero Labs' API-only immutable Kubernetes OS (`<80 MB` SquashFS, Go `machined` PID 1, zero shell/SSH/systemd/GNU utilities) added **`sandboxd` workload isolation**, migrated all installer images exclusively to **`Image Factory`** (retiring `ghcr.io/siderolabs/installer`), defaulted SecureBoot Unified Kernel Images (UKIs) to **`lockdown=integrity`**, and expanded Kubernetes support through `1.36` while keeping sub-second `kexec` A/B rollbacks and short-lived mutual-TLS certificates.

## Architecture & Evolution

- **Release Milestones (`v1.10` -> `v1.14`, Aug 2025 – Sep 2026)**:
  - **`v1.10.0` (Aug 4, 2025)**: Initial SELinux support (permissive mode).
  - **`v1.12.0`**: Tightened Kubernetes API server default TLS cipher suites to match CIS 1.12, and stopped mutating UEFI boot order when an entry already exists (avoiding motherboard firmware boot-loop bugs).
  - **`v1.13.0` (May 18, 2026)**: Kubernetes `1.31`–`1.36` support.
  - **`v1.14.0` (Sep 3, 2026)**: **`sandboxd` workload isolation**; retired `ghcr.io/siderolabs/installer` in favor of **`Image Factory`** (`factory.talos.dev`); SecureBoot images default to **`lockdown=integrity`**.
- **UKI `SecureBoot` & Custom Signing Keys**:
  - Talos bundles kernel + initramfs + cmdline into one signed **Unified Kernel Image (UKI)**. Public `factory.talos.dev` auto-enrolls Sidero keys (with optional `includeWellKnownCertificates: true` for vendor OpROMs), while air-gapped or high-assurance clusters generate custom PK/KEK/db + UKI/PCR keys via `talosctl gen secureboot uki|pcr` and build signed ISOs locally with `imager` or a self-hosted Image Factory.

## Design Trade-Offs & Failure Modes

- **Short Community Support Window & `Omni` Hard Floors**: Sidero's published policy guarantees community support only until the next minor release (even if patch releases overlap briefly), and **`Omni v1.11.0+`** refuses to start if _any_ registered machine runs a Talos version below its minimum supported floor—requiring disciplined rolling upgrades!
- **No Shell Debugging**: Troubleshooting relies entirely on `talosctl` (`dmesg`, `get securitystate`, `logs`, `rollback`), which eliminates configuration drift but demands clean out-of-band console/IP-KVM access on bare metal.

## Cross-Platform, Wasm & Android Implications

- Supports `x86_64` (BIOS/UEFI/SecureBoot) and `aarch64` (UEFI/SecureBoot) across bare metal (ISO/PXE/disk), AWS, and GCP—ideal for Threadripper homelab nodes and `Fleet` Kubernetes clusters.

## Concrete Relevance to `developing-today/code`

- **Homelab SecureBoot & Image Factory**: Design **[self-hosted `Talos v1.14` Image Factory & custom-key UKI `SecureBoot` for Threadripper homelab](talos-v114-self-hosted-image-factory-and-custom-uki-secureboot-for-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Talos v1.10` (SELinux permissive), `v1.12` (CIS 1.12 TLS & UEFI boot-order fix), `v1.13` (K8s `1.31`–`1.36`), `v1.14.0` (Sep 3, 2026: `sandboxd`, Image Factory-only installers, `lockdown=integrity`), `<80 MB` SquashFS, `kexec` A/B rollback, `Omni v1.11` minimum-version startup floor, and `talosctl gen secureboot` + `imager` custom-key UKI workflow are verified from `docs.siderolabs.com/talos/v1.14/`, `github.com/siderolabs/talos/discussions/12469`, `safeguard.sh` (Oct 24, 2026), and `oneuptime.com` (Mar 3, 2026).

## Primary Citations

- [Sidero Labs — `Talos Linux v1.14` Support Matrix](https://docs.siderolabs.com/talos/v1.14/getting-started/support-matrix)
- [Safeguard Security — `Talos Linux` Release History (`v1.10`–`v1.14`, Image Factory, `sandboxd` & `Omni` Floors, Oct 24, 2026)](https://safeguard.sh/resources/blog/bottlerocket-and-talos-linux-release-history-immutable-container-os-versions-updates-and-support)
- [OneUptime — Configuring `SecureBoot` & Custom UKI Keys with `Talos Linux` (Mar 3, 2026)](https://oneuptime.com/blog/post/2026-03-03-configure-secureboot-with-talos-linux/view)
- [GitHub — `siderolabs/talos` `v1.12.0` Discussion #12469 (CIS TLS & UEFI Boot Order)](https://github.com/siderolabs/talos/discussions/12469)
