# Xen Orchestra `6.1`–`6.10` & Vates VMS Hardening Guide v0.4 for XCP-ng 8.3 LTS (2026 Refresh)

- **Slug**: `xen-orchestra-6-to-610-rbac-vmk-live-mount-and-vates-hardening-2026`
- **Category**: Hypervisors, Virtualization & Security Hardening
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Xen Orchestra 6 RBAC & XCP-ng 8.3 Hardening Checklist Starter](./xo6-deny-by-default-rbac-and-xcp-ng-83-hardening-starter.md)
  - [XCP-ng 8.3 LTS & XOSTOR Refresh](./xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md)
  - [Comfy Stack Disambiguation: Cozystack vs. ComfyUI on K8s (2026)](./comfy-stack-disambiguation-comfyui-k8s-vs-cozystack-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Throughout 2026, Vates shipped ten monthly **Xen Orchestra 6** releases (`XO 6.1` in January through **`XO 6.10`** on October 29, 2026) alongside **Vates VMS Hardening Guide v0.4** (October 26 / November 10, 2026) targeting **XCP-ng 8.3 LTS** and XO 6 ([XO 6.1 Blog](https://xen-orchestra.com/blog/xen-orchestra-6-1/), [Vates Hardening Guide](https://vates.tech/en/hardening-guide/), [Hardening Guide PDF v0.4](https://docs.vates.tech/guides/vates-vms-hardening-guide.pdf)). Key operational upgrades include **deny-by-default RBAC** across both XO 6 and its REST API, **live mount** (booting a VM straight from its backup in `XO 6.9`), **3x faster full mirror backups** and **live restore** preview (`XO 6.10`), Kubernetes CCM integration, and an early look at **VMK** at KubeCon.

## 2. 2026 Feature & Security Progression (`XO 6.1` → `XO 6.10`)

- **`XO 6.1` (Jan 29, 2026)**: First major XO 6 update; added Kubernetes Cloud Controller Manager (CCM) integration, Pure Storage Technology Alliance partnership, multi-theme UI alongside XO 5, and `packer-plugin-xenserver v10.0.2` (multi-disk + IP change support) ([XO 6.1](https://xen-orchestra.com/blog/xen-orchestra-6-1/)).
- **`XO 6.9` (Sep 30, 2026)**: Introduced **live mount** (boot a VM directly from a backup for instant recovery/testing), hardened **Rolling Pool Update (RPU)**, and expanded REST API + DevOps tooling.
- **`XO 6.10` (Oct 29, 2026)**: Delivered VM console text paste, **full mirror backups up to 3x faster**, **live restore** in preview, native backup management inside XO 6, and a first preview of **VMK** at KubeCon.
- **Vates VMS Hardening Guide v0.4 (Oct 26 / Nov 10, 2026)**:
  - Scoped strictly to **XCP-ng 8.3 LTS + Xen Orchestra 6** (with **XO Lite** embedded per host for single-pool emergency management without XO).
  - Enforces **deny-by-default RBAC** for both XO 6 UI and REST API, credential encryption, network traffic rules, **Secure Boot + vTPM**, guest tools hygiene, **immutable backups**, formal **Vates Security Advisory (VSA)** tracking (e.g., `VSA-2026-004`), and **MCP** security guidance ([Hardening Guide PDF](https://docs.vates.tech/guides/vates-vms-hardening-guide.pdf)).

## 3. Trade-Offs, Failure Modes & Limitations

- **XO 5 vs. XO 6 Transition**: XO 5 remained the default interface during early 2026 while XO 6 reached feature parity (backup management landed in `XO 6.10`), requiring operators to audit RBAC migration carefully when moving automation onto the XO 6 REST API.
- **Backup Agent Ecosystem**: Enterprise third-party backup tools like Veeam Backup & Replication still lack native hypervisor-level XCP-ng API integration and rely on guest OS agents (`KB4703`), making XO's native immutable backups + live mount (`XO 6.9`–`6.10`) the primary recovery path.

## 4. Concrete Relevance to `developing-today/code`

- **Threadripper Homelab Hypervisor Evaluation**: XO 6's deny-by-default REST RBAC, instant backup live-mount (`XO 6.9`), 3x faster full mirrors (`XO 6.10`), and embedded XO Lite strengthen XCP-ng 8.3 LTS as a traditional VM hypervisor—while remaining distinct from Kubernetes-native **Talos 1.15 Hypervisor** / **Cozystack** (`v1.8`).

## 5. Verification & Epistemic Notes

- **Verified Facts**: `XO 6.1` (Jan 29, 2026), `XO 6.9` (Sep 30, 2026), `XO 6.10` (Oct 29, 2026), Vates Hardening Guide v0.4 (Oct 26 / Nov 10, 2026), deny-by-default REST RBAC, live mount, 3x mirror backup claim (vendor-reported), and XO Lite scope are verified from Vates primary blog posts and PDF documentation.
