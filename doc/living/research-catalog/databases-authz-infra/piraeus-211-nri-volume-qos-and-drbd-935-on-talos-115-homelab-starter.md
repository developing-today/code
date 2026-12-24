# Starter Draft: Piraeus v2.11+ NRI Volume QoS & DRBD 9.3.5 on Talos 1.15 Homelab

- **Slug**: `piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b054`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [DRBD 9.2.20 / 9.3.5, LINSTOR 1.35 & Piraeus Operator v2.11+ (Late-2026 Refresh)](./drbd-92-linstor-and-piraeus-operator-2026-refresh.md)

## Open Questions to Verify in Next Pass

1. **Talos `v1.15.0` Image Factory Extension Parity**: Verify whether Talos `v1.15.0` (Linux `7.3.10`) ships the `siderolabs/drbd` system extension built from `drbd-9.3.5` (with bitmap lifetime & `WRITE_POSTPONE` fixes).
2. **NRI Volume QoS on Talos**: Check whether Talos's `containerd` configuration enables NRI plugins by default so Piraeus `v2.11+` volume IOPS/bandwidth QoS works out of the box.
3. **Evacuation & Cert-Manager Rotation Drill**: Test `maxConcurrentEvacuations: 1` and live `cert-manager` TLS rotation across a 3-node Talos + Piraeus cluster with zero Pod I/O interruption.
