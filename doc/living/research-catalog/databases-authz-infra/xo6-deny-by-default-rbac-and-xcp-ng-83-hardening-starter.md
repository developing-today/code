# Starter Draft: Xen Orchestra 6 Deny-by-Default RBAC & XCP-ng 8.3 LTS Hardening Checklist

- **Slug**: `xo6-deny-by-default-rbac-and-xcp-ng-83-hardening-starter`
- **Category**: Hypervisors, Virtualization & Security Hardening
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [Xen Orchestra `6.1`–`6.10` & Vates VMS Hardening Guide v0.4 (2026)](./xen-orchestra-6-to-610-rbac-vmk-live-mount-and-vates-hardening-2026.md)
- **Tracking**: `Refs #20785`

## Hardening Checklist (Vates Guide v0.4)

1. Upgrade to **XO `6.10+`** on **XCP-ng 8.3 LTS** and enforce **deny-by-default RBAC** on both UI and REST API tokens.
2. Enable Secure Boot + vTPM, credential encryption, immutable backup remotes, and test `XO 6.9+` **live mount** disaster recovery from backups.
3. Keep embedded **XO Lite** restricted to management VLANs for single-pool emergency recovery.
