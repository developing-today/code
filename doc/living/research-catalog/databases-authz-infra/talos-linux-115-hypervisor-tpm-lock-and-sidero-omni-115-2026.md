# Talos Linux v1.14–v1.15.0 (Talos Hypervisor & CRI TPM Lock) and Sidero Omni 1.15 (2026 Refresh)

- **Slug**: `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b053`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Incus 7.8 and IncusOS (2025-2026)](./incus-78-and-incusos-2025-2026-immutable-hypervisor-linstor-driver-ovn-acls-and-routed-networks-2026.md)
  - [KubeVirt v1.5 to v1.10 (2025-2026)](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)
  - [Cozystack v0.31 to v1.6.0 (2025-2026)](./cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md)
  - [Kubernetes 1.35 Timbernetes (2025-2026)](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
  - [Cilium 1.18 to 1.20 and Tetragon 1.8](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
  - [Starter: Talos 1.15 Hypervisor & Omni 1.15 vs. IncusOS & KubeVirt for Homelab](./talos-115-hypervisor-and-omni-115-vs-incusos-and-kubevirt-for-homelab.md)

## Executive Summary

Between October and December 2026, Sidero Labs transformed **Talos Linux** from a Kubernetes-only immutable OS into a unified API-driven host OS for **standalone containers, bare-metal KVM virtual machines, and Kubernetes**:

- **Talos `1.14`** (Oct 2026, 623 changes / 44 features) introduced multi-document machine configs, **live config apply without reboots**, **Kubernetes workload isolation (`sandboxd`)**, **bootable RAID 1 & declarative LVM**, **built-in BGP**, and **Talos Containers (`ContainerConfig`)** without Kubernetes.
- **Talos `v1.15.0`** (released **December 23, 2026**) ships **Talos Hypervisor** (KVM VMs declared via `VirtualMachineConfig` directly on Talos without Kubernetes), **CRI-waits-for-TPM-lock** (`PCRLockStatus`, PCR 11 `start-the-world` gating), and an updated kernel/K8s stack (**Linux `7.3.10`**, **Kubernetes `1.38.0`**, `containerd 2.3.9`, `runc 1.6.1`, `etcd 3.7.5`, CoreDNS `1.15.0`, Go `1.27.5`).
- **Talos Omni `1.15.0` / `1.15.1`** (Dec 17, 2026) adds VM & detailed container lifecycle views (serial console & VNC via Omni API), **beta Talos config contract upgrades** with locked pre-apply validation, **rolling etcd CA rotation**, expanded security audit logs, **FIPS 140-3** builds, and a **free Omni Hobby tier (up to 10 nodes and 2 users)** announced at TalosCon Amsterdam 2026 alongside an explicit **MPL 2.0** commitment from parent company Yardi.

## Architecture & Evolution

### Talos 1.14 -> 1.15.0: From Kubernetes OS to Unified Immutable Host

1. **Modular Config & Rebootless Apply (`1.14`, Verified)**: Replaced monolithic `machine:`/`cluster:` YAML with granular documents (`UserVolumeConfig`, `LinkConfig`, `KernelModuleConfig`, `KubeAPIServerConfig`, `KubeletConfig`, `BGPInstanceConfig`, `ContainerConfig`, `VirtualMachineConfig`). `talosctl apply-config` now applies changes live without forced node reboots ([TalosCon 2026 Day 1 Recap](https://lucaberton.com/blog/taloscon-2026-amsterdam-day-1-recap/)).
2. **Workload Isolation & Boot Resilience (`1.14`, Verified)**: The container runtime, kubelet, and pods run inside a dedicated `sandboxd` boundary isolated from Talos core services. Nodes can now boot directly from a software **RAID 1 mirror** (booting from either disk), configure declarative LVM, and announce node IPs to upstream switches via **built-in BGP** without external BGP daemons.
3. **Talos Hypervisor (`1.15.0`, Verified)**: Built directly on Linux KVM with no Kubernetes required on the host. Operators declare VMs as `VirtualMachineConfig` documents (CPU, RAM, UEFI firmware, qcow2 disks/pools, guest images — supporting Talos guests that join Omni clusters as well as Windows/Linux guests) and inspect state via `talosctl get virtualmachinestatus` ([TalosCon Amsterdam 2026 Recap](https://www.siderolabs.com/blog/taloscon-amsterdam-2026-recap-the-community-in-one-room)).
4. **CRI Waits for TPM Lock (`1.15.0`, Verified)**: Starting in `v1.15.0`, CRI (and therefore kubelet and all pods) does not start until **PCR 11 is extended with the `start-the-world` phase** (TPM lock), which happens only after `STATE`, `EPHEMERAL`, and _every_ TPM-encrypted volume are ready and `STATE` key slots match machine config. Notably, this state machine applies **even on nodes without a hardware TPM**; a misconfigured disk selector will hold `cri` indefinitely (logging a warning every 5 minutes and visible via `talosctl service cri` and `talosctl get pcrlockstatus`) ([Talos GitHub Releases](https://github.com/siderolabs/talos/releases)).
5. **Talos `v1.15.0` Component Baseline (Verified)**: Linux `7.3.10`, Kubernetes `1.38.0` (kubelet built without cgo by default), `containerd 2.3.9`, `runc 1.6.1`, CoreDNS `1.15.0`, `systemd-udevd 262`, `etcd 3.7.5`, Flannel `0.29.0`, `kube-network-policies 1.1.3`, CNI plugins `1.10.0`, Go `1.27.5`.

### Sidero Omni 1.15.0 / 1.15.1 & Commercial Ecosystem

- **Omni 1.15 Fleet Capabilities (Verified)**:
  - _Virtual Machines Tab_ (for Talos `1.15+` nodes): start, stop, reboot, force-stop, view CPU/RAM/IPs and serial logs, plus Operator/Admin serial console and VNC access via the Omni API. VM creation currently uses machine config patches (no GUI create wizard yet) ([New in Talos Omni 1.15](https://www.siderolabs.com/blog/new-in-talos-omni-1-15)).
  - _Containers Tab_: per-container CPU/memory usage, logs, security settings, mounts, dependencies, and run history alongside Kubernetes and VM summaries on a single machine view.
  - _Config Contract Upgrades (Beta)_: Long-lived clusters no longer stay frozen on the config contract from initial creation; Omni locks the cluster and validates the upgraded contract on every machine before applying.
  - _Security & Compliance_: Rolling **etcd CA rotation** one control-plane node at a time with inter-node health checks (requires Talos `1.15` config contract); **FIPS 140-3** builds for Omni and `omnictl`; audit logs covering `kubeconfig`/`talosconfig` requests (including refusals), OIDC logins, and `kubectl exec`/`attach`/`port-forward` sessions.
- **Governance & Licensing Clarity (Verified)**: At TalosCon Amsterdam (Oct 2026), Sidero President Steve Francis and Yardi founder Anant Yardi affirmed that **Talos Linux, Talos Containers, Talos Hypervisor, and Kubernetes remain free and open source under MPL 2.0**, while **Talos Omni**, **Talos Director** (multi-cluster data-center plane with eBPF micro-segmentation, GA planned Jan 2027), and **Talos Cupar** (AI) are commercial products. **Omni Hobby** is free for **up to 10 nodes and 2 users** (directly fitting homelabs).

## Design Trade-Offs & Failure Modes

| Dimension                        | Talos 1.15 Hypervisor + Omni 1.15                                      | KubeVirt v1.10 on Talos                       | IncusOS + Incus 7.8                             |
| -------------------------------- | ---------------------------------------------------------------------- | --------------------------------------------- | ----------------------------------------------- |
| **Control Plane Dependency**     | Host-native KVM (`VirtualMachineConfig`), zero K8s overhead            | Requires full Kubernetes cluster + CRDs + CDI | Standalone immutable host + Incus API           |
| **VM Lifecycle Maturity**        | First release (`1.15.0`); config-patch creation, no live migration yet | Mature live migration, CBT, TDX, LINSTOR CSI  | Mature live migration, OVN ACLs, LINSTOR driver |
| **Container + K8s Coexistence**  | Native `ContainerConfig` + `sandboxd` K8s + KVM on one OS              | Pods & VMs unified under K8s scheduler        | System containers + OCI + VMs (no native K8s)   |
| **Fleet UI / Homelab Free Tier** | Omni Hobby free <= 10 nodes / 2 users (MPL 2.0 OS)                     | Rancher/Harvester or custom GitOps            | Incus UI / Terraform/OpenTofu                   |

- **Failure Modes to Watch**:
  1. _`v1.15.0` TPM Lock Boot Hang_: Any stale or unmatched disk selector on a TPM-encrypted volume will prevent `cri` and `kubelet` from starting after upgrade — even on TPM-less nodes — until the volume config is fixed or removed. Always audit `UserVolumeConfig` disk selectors before upgrading to `v1.15.0`.
  2. _Hypervisor Feature Gaps vs. KubeVirt/Incus_: Talos Hypervisor `1.15.0` has no Omni UI creation form yet and does not yet match KubeVirt `v1.10` or Incus `7.8` for clustered shared-storage live migration (e.g., LINSTOR/DRBD) or OVN micro-segmentation (which Sidero gates in commercial Talos Director).
  3. _Omni Self-Hosted Upgrades_: Sidero's `1.15` announcement explicitly warns operators to read the _Urgent Upgrade Notes_ in `siderolabs/omni` `v1.15.0` before upgrading self-hosted Omni.

## Benchmarks, Standards & Cross-Platform / Wasm / Android Implications

- **Standards**: TPM 2.0 PCR 11 measured-boot locking, FIPS 140-3 builds (`omni`/`omnictl`), TLS 1.3 for etcd and Kubernetes API, BGP RFC 4271 built-in routing, OIDC audit logging, and CNCF Kubernetes `1.38.0` (cgo-free kubelet).
- **Scale Evidence (Vendor Demo)**: At TalosCon 2026, Yardi demonstrated Talos Director/Omni managing 93 Kubernetes clusters (928 nodes) and thousands of production VMs ([TalosCon Day 1 Recap](https://lucaberton.com/blog/taloscon-2026-amsterdam-day-1-recap/)). Independent benchmarks comparing Talos Hypervisor KVM overhead against IncusOS or Proxmox/XCP-ng are not yet published as of Dec 2026.
- **Cross-Platform / Wasm / Android**: Talos runs on `amd64` and `arm64` bare metal, VMs, and cloud instances; Omni `1.15` made the machine page responsive for phone screens (useful for mobile homelab checks), while `talosctl` and `omnictl` run cross-platform on macOS/Linux/Windows.

## Relevance to `developing-today/code` (Homelab, Fleet, Launchpad)

- **Threadripper Homelab**: The **free Omni Hobby tier (<= 10 nodes, 2 users)** + **Talos `1.14` RAID 1 boot & live config apply** + **Talos `1.15.0` Hypervisor & Containers** eliminate the biggest friction points of running Talos on a small Threadripper cluster: you can replace stray Debian utility VMs with `ContainerConfig`, run isolated Windows/Linux VMs natively via `VirtualMachineConfig` without bootstrapping KubeVirt first, and rotate etcd CAs cleanly from Omni.
- **Fleet & Launchpad**: Talos `1.14` built-in BGP + `sandboxd` K8s isolation + `1.15` PCR 11 TPM-locked CRI provide a hardened bare-metal foundation for Fleet control planes, while `1.15` config-contract upgrades prevent long-lived clusters from drifting onto obsolete config schemas.

## Primary Citations

1. [GitHub — siderolabs/talos Releases (`v1.15.0`, Dec 23, 2026)](https://github.com/siderolabs/talos/releases) — Linux `7.3.10`, K8s `1.38.0`, CRI waits for TPM lock (`PCRLockStatus`).
2. [Talos Omni 1.15 Adds VM and Container Details (Sidero Labs, Dec 17, 2026)](https://www.siderolabs.com/blog/new-in-talos-omni-1-15) — VM tab, Containers tab, beta config contract upgrades, etcd CA rotation, FIPS 140-3, audit log expansion.
3. [GitHub — siderolabs/omni Releases (`v1.15.1`, Dec 17, 2026)](https://github.com/siderolabs/omni/releases) — Self-hosted Omni release stream.
4. [TalosCon Amsterdam 2026 Recap (Sidero Labs, Oct 23, 2026)](https://www.siderolabs.com/blog/taloscon-amsterdam-2026-recap-the-community-in-one-room) — MPL 2.0 commitment, Omni Hobby free (10 nodes / 2 users), Talos 1.14, Talos Hypervisor, Talos Director.
5. [TalosCon 2026 Day 1 Recap (Luca Berton, Oct 15, 2026)](https://lucaberton.com/blog/taloscon-2026-amsterdam-day-1-recap/) — `sandboxd`, RAID 1 boot, built-in BGP, `ContainerConfig`, `VirtualMachineConfig` details.
6. [Kubernetes 1.38 Overview (Ankra, Dec 2, 2026)](https://ankra.ai/blog/kubernetes-1-38) — Kubelet cgo-free default and CoreDNS `1.15.0` context.
