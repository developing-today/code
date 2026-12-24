# Starter: XCP-ng `8.3` Live Leaf Coalesce & LINSTOR Rolling Pool Update Runbook for Homelab

- **Slug**: `xcp-ng-83-live-leaf-coalesce-and-linstor-rpu-runbook-for-homelab-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b063`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [XCP-ng `8.3 LTS` (Aug–Dec 2026 Refresh): Live Leaf Coalesce, LINSTOR Auto-Backups, XO Lite `0.27` & Security Advisories](./xcp-ng-83-lts-live-leaf-coalesce-qcow2-linstor-and-xapi-2026-refresh.md)
  - [IncusOS with LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab (2026)](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)

## Goal

Maintain a safe update, backup, and security-hardening runbook for XCP-ng `8.3 LTS` + LINSTOR/XOSTOR homelab pools.

## Proposed Checks

1. **Strict Rolling Pool Update**: Master first (disable → evacuate → update → reboot → next host); never batch-update all hosts before rebooting, and verify LINSTOR DB auto-backups on master + DRBD prior to patching.
2. **Security Baseline**: Confirm `XSA-513`, `XSA-515`, `XSA-521`, `VSA-2026-062` (XOA behind private VPN/Tailscale), and Nov 30 guest memory-retention patches are applied; upgrade Windows VMs to Guest Tools `9.2.445`.
3. **Storage & Hardware**: Leverage `xe vm-migrate image-format:<VDI>=qcow2` for live VHD→QCOW2 conversion and verify ConnectX-4 RDMA + AMD GPU passthrough VM options.
