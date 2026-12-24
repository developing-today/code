# Sidero Omni Bare-Metal Infrastructure Providers & KubeCon NA 2026 Agent Substrate (gVisor Suspend/Resume) on Talos 1.14+

- **Slug**: `sidero-omni-bare-metal-providers-and-agent-substrate-gvisor-on-talos-114-2026`
- **Category**: Bare-Metal Kubernetes Provisioning, Sandboxed AI Agents & Talos/Omni Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Agent Substrate gVisor Sysctls & Omni Template for Homelab Starter](./agent-substrate-gvisor-sysctls-and-omni-template-for-homelab-starter.md)
  - [Sidero Omni 1.14 to 1.15.1: FIPS, etcd CA Rotation, Host Pools & SideroLink PSK (2026)](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
  - [Talos Linux 1.15 Hypervisor, TPM Lock & Sidero Omni 1.15 (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By **November 2026**, **Sidero Labs** demonstrated a compelling bare-metal blueprint combining **Omni Infrastructure Providers** (PXE/IPMI/Redfish machine lifecycle without Cluster API), **Omni `1.14`** bare-metal visibility (`TrustedRootsConfig` first-boot private CAs and MD RAID/LVM/multipath disk health), and **Agent Substrate `v1.0.0`** (featured in the **KubeCon NA 2026 keynote**) running on **Talos Linux `1.14+`** ([Run Agent Substrate on Talos & Omni — Nov 10, 2026](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni), [What is new in Talos Omni 1.14 — Nov 24, 2026](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14), [Introducing Omni Infrastructure Providers](https://www.siderolabs.com/blog/introducing-omni-infrastructure-providers)). Rather than dedicating a full idle pod to every AI agent, Agent Substrate runs each agent as an actor inside a **gVisor** sandbox, suspends idle actors to a snapshot (preserving memory, volume files, and rootfs files), and resumes them onto a warm `WorkerPool` in a fraction of a second—requiring three specific Talos kernel/control-plane patches.

## 2. Bare-Metal Provisioning & Agent Substrate Architecture

| Layer | Mechanism | Concrete Configuration / Detail |
| --- | --- | --- |
| **Omni Bare-Metal Provider** | Connects Omni to IPMI/Redfish/PXE via gRPC (`omnictl serviceaccount create --role=InfraProvider`); no Kubernetes bootstrap cluster or Cluster API required ([Omni Infra Providers](https://www.siderolabs.com/blog/introducing-omni-infrastructure-providers)) | Supports in-place OS reinstalls for physical GPU/storage servers rather than CAPI's disposable-VM assumption; **warning**: PXE-accepted machines have local disks wiped |
| **Omni `1.14` Bare-Metal Visibility** | Injects self-hosted private CAs as `TrustedRootsConfig` from first boot (Talos `1.12+`); disks page shows MD RAID, LVM, multipath topology, serial/firmware, SSD/HDD & volume failures ([Omni 1.14 Blog](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14)) | Eliminates blind spots on bare-metal NVMe/RAID nodes without SSHing into hosts |
| **Agent Substrate `v1.0.0` (gVisor Actors)** | Actors execute in gVisor sandboxes on a warm `WorkerPool`, suspend to snapshots when idle, and resume in a fraction of a second; deployed via one Omni cluster template + `kubectl-ate` ([Agent Substrate on Omni](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni)) | Requires **3 Talos `1.14+` machines** (1 control plane + 2 workers); snapshots preserve memory, mounted volume, and rootfs state |
| **Mandatory Talos `1.14+` Patches** | (1) `user.max_user_namespaces: "11255"` (gVisor isolation); (2) `proxy_arp=1`, `proxy_ndp=1`, `net.ipv4.neigh.default.gc_thresh1/2/3 = 4096/16384/32768`; (3) ControlPlane `KubeServiceAccountConfig` setting `issuerURL: https://kubernetes.default.svc` ([Agent Substrate on Omni](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni)) | Fixes two subtle Talos+Omni blockers: Talos disables workload user namespaces by default, and Omni's default SideroLink OIDC issuer URL is unreachable from pods (`invalid bearer token`) |

## 3. Trade-Offs & Failure Modes

- **Omni Default SideroLink OIDC Issuer Gotcha**: Any in-cluster Kubernetes service (including `ate-api-server` or custom authZ/SPIFFE verifiers) that validates ServiceAccount JWTs via the cluster's OIDC discovery URL will fail with `invalid bearer token` on Omni unless `KubeServiceAccountConfig` overrides `issuerURL` to `https://kubernetes.default.svc` on control-plane nodes ([Agent Substrate on Omni](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni)).
- **Neighbor Table Exhaustion Under High Sandbox Density**: Running dense per-agent network namespaces with Proxy ARP/NDP on bare metal overflows Linux's default ARP neighbor table unless `gc_thresh1`/`2`/`3` are raised (`4096`/`16384`/`32768`).
- **Destructive PXE Acceptance**: Accepting a bare-metal node via the Omni Bare-Metal Infrastructure Provider wipes its local disks—operators must guard IPMI/PXE VLANs strictly so production storage nodes are never re-accepted accidentally.

## 4. Concrete Relevance to `developing-today/code` (Threadripper Homelab & `super`/`fleet`)

- **High-Density Sandboxed Agent Workers on Homelab**: Running **Agent Substrate** (`v1.0.0`, gVisor snapshot/resume) on our 3-node Threadripper Talos `1.14+` cluster lets `super` or `fleet` host hundreds of isolated coding/tool agents on warm worker pools without paying per-agent idle RAM—and the free Omni Hobby tier covers a homelab cluster.
- **Reusable Talos Control-Plane OIDC Patch**: Even outside Agent Substrate, recording the `KubeServiceAccountConfig` `issuerURL: https://kubernetes.default.svc` patch prevents `invalid bearer token` failures for any in-cluster OIDC verifier on Omni-managed clusters.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Omni Bare-Metal Infrastructure Provider (IPMI/Redfish/PXE, no K8s/CAPI requirement, `omnictl serviceaccount create --use-user-role=false --role=InfraProvider`, local disk wipe warning), Omni `1.14` (Nov 24, 2026: `TrustedRootsConfig` private CA from first boot on Talos `1.12+`, MD RAID/LVM/multipath/serial/firmware/volume failure UI), and Agent Substrate `v1.0.0` on Talos `1.14+` + Omni (Nov 10, 2026, KubeCon NA 2026 keynote, gVisor actor suspend/resume onto `WorkerPool`, `user.max_user_namespaces: "11255"`, `proxy_arp`/`proxy_ndp`, `gc_thresh1/2/3 = 4096/16384/32768`, `KubeServiceAccountConfig` `issuerURL: https://kubernetes.default.svc`, free Hobby tier) are verified directly from `siderolabs.com/blog`.
