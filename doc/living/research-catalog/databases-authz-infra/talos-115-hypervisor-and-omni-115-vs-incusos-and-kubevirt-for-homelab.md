# Starter Draft: Talos 1.15 Hypervisor & Omni 1.15 vs. IncusOS & KubeVirt for Threadripper Homelab

- **Slug**: `talos-115-hypervisor-and-omni-115-vs-incusos-and-kubevirt-for-homelab`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b053`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Talos Linux v1.14–v1.15.0 (Talos Hypervisor & CRI TPM Lock) and Sidero Omni 1.15 (2026 Refresh)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
- **Related Articles**:
  - [IncusOS with LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)
  - [Starter: KubeVirt VM Live Migration with LINSTOR/DRBD & Kube-OVN on Talos](./starter-kubevirt-vm-live-migration-with-linstor-drbd-and-kube-ovn-on-talos-2026.md)
  - [Starter: Cozystack v1.6.0 Talos + KubeVirt + LINSTOR Bare-Metal Private Cloud](./starter-cozystack-v160-talos-kubevirt-linstor-bare-metal-private-cloud-evaluation-2026.md)

## Evaluation Scope

Assess whether **Talos `v1.15.0`** (with native **Talos Hypervisor**, **Talos Containers**, RAID 1 boot, and built-in BGP) managed by **Omni Hobby** (free <= 10 nodes / 2 users) simplifies the Threadripper homelab compared to running **IncusOS + LINSTOR** or **Talos + KubeVirt + LINSTOR**.

## Open Questions to Verify in Next Pass

1. **PCIe / GPU Passthrough in `VirtualMachineConfig`**: Check whether Talos `v1.15.0` `VirtualMachineConfig` supports VFIO GPU/PCIe passthrough (for ComfyUI / LLM inference VMs) or remains limited to virtualized devices until `1.16+`.
2. **TPM-less Upgrade Dry Run**: Verify `talosctl get pcrlockstatus` behavior on Threadripper nodes with and without discrete TPM 2.0 modules before upgrading past `v1.14` to `v1.15.0`.
3. **Storage Replication Gap**: Compare local qcow2 pools in Talos Hypervisor `1.15.0` against LINSTOR/DRBD shared-storage live migration in KubeVirt `v1.10` and IncusOS `7.8` for stateful homelab VMs.
