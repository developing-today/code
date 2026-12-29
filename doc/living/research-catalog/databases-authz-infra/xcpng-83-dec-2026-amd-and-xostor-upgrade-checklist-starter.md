# XCP-ng 8.3 Dec 2026 AMD & XOSTOR Upgrade Checklist (Starter Draft)

- **Slug**: `xcpng-83-dec-2026-amd-and-xostor-upgrade-checklist-starter`
- **Category**: Hypervisor Operations & Homelab Storage
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [XCP-ng 8.3 LTS (Oct & Dec 2026 Updates): Xen 4.17.7-8 AMD Deep-Idle Fix, http-nbd-transfer & XOSTOR Hardening](./xcpng-83-lts-dec-2026-xen-417-amd-idle-http-nbd-transfer-and-xostor-hardening-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Apply the October–December 2026 XCP-ng 8.3 LTS batches safely on AMD/XOSTOR pools:

1. **Pre-Flight Checks**: Update any automation referencing old AlmaLinux template UUIDs (`almalinux-8` → `alma-8`) and audit serial-console VM configs before rolling host reboots.
2. **Post-Upgrade Verification**: Confirm Xen `4.17.7-8` AMD deep-idle behavior, `/var/lib/linstor.d/db-backups` retention, `http-nbd-transfer` write latency improvement, and Windows Guest Tools `9.2.385` rollout.
