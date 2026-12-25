# Sidero Omni 1.14–1.15.1 & Talos 1.15 Contract: FIPS 140-3, Etcd CA Rotation, Host Pools & SideroLink PSKs (2026)

- **Slug**: `sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026`
- **Category**: Immutable Linux, Bare-Metal Kubernetes & Fleet Control Planes
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Omni 1.15 Host Pools, Etcd CA Rotation & SideroLink PSK Runbook for Homelab Starter](./omni-115-host-pools-etcd-ca-rotation-and-siderolink-psk-starter.md)
  - [Talos 1.15 Hypervisor & Omni 1.15 vs. IncusOS & KubeVirt for Homelab](./talos-115-hypervisor-and-omni-115-vs-incusos-and-kubevirt-for-homelab.md)
  - [Cozystack v0.31–v1.6.0 Bare-Metal Cloud on Talos & LINSTOR](./cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Between **November 24** and **December 17, 2026**, Sidero Labs shipped **Omni `1.14.0`**, **`1.15.0`** (Dec 15), and **`1.15.1`** (Dec 17) alongside the **Talos Linux `1.15`** config contract—transforming Omni from a Kubernetes-only Talos orchestrator into a hardened, FIPS-capable bare-metal fleet & VM/container control plane ([Omni 1.14 Blog](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14), [siderolabs/omni Releases](https://github.com/siderolabs/omni/releases), [Talos Support Matrix](https://docs.siderolabs.com/talos/v1.14/getting-started/support-matrix)). Headline capabilities include **FIPS 140-3** binaries and PKI generation, rolling **etcd CA rotation** (`omnictl cluster secret rotate etcd-ca`), per-machine **SideroLink WireGuard Pre-Shared Keys (PSKs)**, **Kubernetes-less "Host Pools"** (`FEATURE_STATE_DISABLED`) with native **Talos Virtual Machines** (serial console + VNC) and **Containers** inspection, first-boot private CA delivery (`--trusted-roots-file`), and critical RBAC/secret-patch security guardrails.

## 2. Release Breakdown (`1.14.0` -> `1.15.1`)

### 2.1 Omni `1.14.0` (November 24, 2026)

- **Per-Machine Upgrade Stage Visibility**: Tracks exact active stages (draining, rebooting, progress messages) on Talos `1.13+` in both UI and `omnictl cluster status` ([Omni 1.14 Blog](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14)).
- **First-Boot Private CA Injection**: `--trusted-roots-file` (`trustedRootsFile`) automatically embeds internal CAs as `TrustedRootsConfig` into installation media, install images (`Talos 1.12+`), join tokens, and maintenance/cluster configs—eliminating manual air-gapped CA patching.
- **Bare-Metal Storage & Audit Visibility**: Disks page displays MD RAID, LVM, multipath topology, serial/firmware, SSD/HDD, volume failures, and SMART health (on Talos `1.15`); audit logs add client-IP filtering/sorting.

### 2.2 Omni `1.15.0` & `1.15.1` (December 15–17, 2026)

- **FIPS 140-3 Crypto & TLS Hardening**: `omni` and `omnictl` binaries are compiled in FIPS 140-3 mode (using the FIPS 140-3 module for Talos PKI generation while remaining compatible with non-FIPS algorithms) and enforce TLS 1.2/1.3 approved cipher suites ([siderolabs/omni Releases](https://github.com/siderolabs/omni/releases)).
- **Rolling Etcd CA Rotation & Key Rejection**: `omnictl cluster secret rotate etcd-ca` (or `RotateEtcdCA` resource) rotates a cluster's etcd CA one control-plane node at a time on Talos `1.15+` after verifying all etcd members are healthy. Omni now **hard-rejects config patches** containing `EtcdCAConfig` or `cluster.etcd.ca` private keys.
- **Host Pools & Talos Virtual Machines**: Setting `features.kubernetes: FEATURE_STATE_DISABLED` creates a **Host Pool** without Kubernetes or etcd, exposing native VM lifecycle controls (start/reboot/shutdown/force-stop, serial logs, Admin serial console & VNC) and a Containers tab (CPU/memory/logs).
- **SideroLink WireGuard PSKs & Audit Expansion**: Assigns a unique WireGuard pre-shared key per SideroLink connection on Talos `1.15+`; logs all `kubeconfig`/`talosconfig` requests (including refusals), OIDC logins, and K8s `exec`/`attach`/`portforward` sessions; adds request-size caps and OIDC rate limits.

## 3. Breaking Upgrade Notes & Failure Modes

- **Silent Admin Privilege Bug Fixed (`--role` Required)**: `omnictl serviceaccount create` now **requires `--role`** and removes `--use-user-role`. Previously, omitting `--use-user-role=false` silently assigned `Admin` and ignored `--role`! Any existing automation scripts must be updated before upgrading to `1.15.x` ([siderolabs/omni Releases](https://github.com/siderolabs/omni/releases)).
- **Rejected Etcd CA Config Patches**: Clusters with legacy GitOps config patches injecting `cluster.etcd.ca` will be rejected by `1.15+` until migrated to Omni-managed rotation.
- **Talos Contract Coupling**: Host Pools, SideroLink PSKs, etcd CA rotation, SMART disk health, and kernel-reported VM memory all require the **Talos `1.15`** config contract (note Talos `1.14.0` shipped Sep 3, 2026; `1.15.0` community cutover late Dec 2026).

## 4. Cross-Platform, Wasm & Android Implications

- **Mobile Admin Triage**: Omni `1.15` improves phone/mobile browser ergonomics by folding overflowing machine-page tabs into a `More` menu, making on-call VM serial-log and node-health checks usable from Android/iOS browsers.

## 5. Concrete Relevance to `developing-today/code` (Homelab & `fleet`)

- **Homelab Threadripper "Host Pool" Option**: Omni `1.15`'s Kubernetes-less Host Pools + Talos VMs let bare-metal Threadripper nodes run immutable Talos Linux + VMs/containers with SideroLink WireGuard PSKs and SMART monitoring—even for nodes where full K8s/etcd overhead isn't wanted.
- **Security Blueprint for `fleet`**: Omni `1.15`'s explicit `--role` requirement (never defaulting to Admin), automatic per-node WireGuard PSKs, private-key config-patch rejection, and `exec`/`portforward` audit logging are directly portable security invariants for `fleet`.

## 6. Verification & Epistemic Notes

- **Verified Facts**: Omni `1.14.0` (Nov 24, 2026), `1.15.0-beta.0` (Dec 9, 2026), `1.15.0` (Dec 15, 2026), `1.15.1` (Dec 17, 2026), Talos `1.13`/`1.14`/`1.15` support matrix dates, FIPS 140-3 binaries, `RotateEtcdCA`, `--role` breaking change, Host Pools, Talos VMs, and SideroLink WireGuard PSKs are verified directly from Sidero Labs' official blog, docs, and signed GitHub releases.
