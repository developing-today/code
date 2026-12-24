---
slug: xcp-ng-8-3-lts-xostor-linstor-xen-orchestra-6-2026
title: "XCP-ng 8.3 LTS, XOSTOR (LINSTOR) & Xen Orchestra 6 (2025–2026): Open-Source Xen Hypervisor, qcow2 & XCP-ng 9.0 Preview"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - xcp-ng-8-3-xostor-vs-talos-kubevirt-homelab.md
  - talos-linux-drbd-linstor-blockstor-cozystack-2026.md
---

# `XCP-ng 8.3` LTS, `XOSTOR` (`LINSTOR`) & `Xen Orchestra 6` (2025–2026): Open-Source Xen Hypervisor, `qcow2` & `XCP-ng 9.0` Preview

## Summary

Vates' open-source Xen hypervisor **`XCP-ng 8.3`** transitioned to **Long-Term Support (LTS)** on **June 16, 2025** (with active security/maintenance updates continuing through **December 2026**), officially supporting **`XOSTOR`** (LINSTOR-backed hyperconverged storage) alongside the launch of **`Xen Orchestra 6.0` / `6.1`** (Dec 2025 – Jan 2026), early **`qcow2`** work to escape the 2 TiB VHD cap, and an early **`XCP-ng 9.0`** demonstrator.

## Architecture & Evolution

- **`XCP-ng 8.3` LTS (Jun 2025 – Dec 2026)**:
  - Upgraded almost all host scripts to Python 3, added `smartmontools 7` JSON disk telemetry for Xen Orchestra, IPv6 VM netboot, IPMI DCMI power metrics, `XO Lite` SVG support, and faster multi-VIF VM startup.
  - **`XOSTOR` (LINSTOR Hyperconverged Storage)**: Officially supported on `8.3` LTS since Jun 16, 2025, with a dedicated upgrade ISO for `8.2.1` pools to satisfy LINSTOR's strict requirement that all hosts in a pool run the exact same LINSTOR version during upgrades.
  - **Limits & Hardening**: Supports up to **32 vCPUs** (security-supported) for untrusted VMs and **128 vCPUs** for trusted VMs (**64 vCPUs** for Windows guests); TLS verification is enabled by default on fresh installs (`xe pool-enable-tls-verification` required manually on upgraded pools).
- **`Xen Orchestra 6.0` / `6.1` & `XCP-ng 9.0` Horizon**:
  - `XO 6.0` (Dec 2025) and `XO 6.1` (Jan 2026) modernize the management plane with Kubernetes CCM integration, Pure Storage TAP partnership, and near-GA agentless Veeam support.
  - Upstream engineering is actively testing **`qcow2`** virtual disks to eliminate Xen's legacy **2 TiB VHD ceiling** alongside an early non-production `XCP-ng 9.0` demonstrator.

## Design Trade-Offs & Failure Modes

- **ISO-Only Major Upgrades**: In-place `yum` upgrades across major XCP-ng versions are unsupported—only installation ISO upgrades are supported (and `/etc/multipath.conf` is overwritten on updates; customizations must live in `/etc/multipath/conf.d/custom.conf`).
- **Windows `BitLocker` Measured Boot Warning**: Emulated firmware security updates on the hypervisor can trigger Windows BitLocker recovery prompts (Secure Boot helps mitigate, but BitLocker remains "use at your own risk").

## Cross-Platform, Wasm & Android Implications

- Bare-metal x86_64 hypervisor infrastructure (with ongoing Arm exploration); managed via web-based `Xen Orchestra 6` / `XO Lite` or REST/JSON-RPC APIs.

## Concrete Relevance to `developing-today/code`

- **Homelab Virtualization (`fleet`, Threadripper Cluster)**: Compare **[`XCP-ng 8.3` LTS (`XOSTOR`) vs. `Talos Linux` + `Cozystack`/`KubeVirt`](xcp-ng-8-3-xostor-vs-talos-kubevirt-homelab.md)** for running isolated Linux/Windows VMs alongside Kubernetes workloads.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `XCP-ng 8.3` LTS transition (Jun 16, 2025), Dec 2026 LTS updates, `XOSTOR` official support & pool-wide LINSTOR version-lock upgrade ISO, ISO-only upgrades, `xe pool-enable-tls-verification`, 32/128/64 vCPU limits, `BitLocker` Measured Boot warning, `/etc/multipath/conf.d/custom.conf`, `qcow2` 2 TiB VHD replacement thread, `XCP-ng 9.0` early demonstrator, and `XO 6.0`/`6.1` (Dec 2025 – Jan 2026) are verified from `docs.xcp-ng.org`, `xcp-ng.org/blog`, and `xen-orchestra.com/blog`.

## Primary Citations

- [XCP-ng Docs — `XCP-ng 8.3` LTS Release Notes, `XOSTOR` & Upgrade Caveats (Updated Oct 11, 2026)](https://docs.xcp-ng.org/releases/release-8-3/)
- [XCP-ng Blog — `XCP-ng 8.3` Is Now LTS & `XOSTOR` Support (Jun 16, 2025; Dec 2026 Updates)](https://xcp-ng.org/blog/2025/06/16/xcp-ng-8-3-is-now-lts/)
- [Xen Orchestra Blog — `Xen Orchestra 6.0` & `6.1` Releases (Dec 2025 – Jan 2026)](https://xen-orchestra.com/blog/xen-orchestra-6-1/)
