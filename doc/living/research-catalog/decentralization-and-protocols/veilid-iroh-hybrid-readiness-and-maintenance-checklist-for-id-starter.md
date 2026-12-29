# Veilid + Iroh Hybrid Maintenance & Readiness-Retry Checklist for id (Starter Draft)

- **Slug**: `veilid-iroh-hybrid-readiness-and-maintenance-checklist-for-id-starter`
- **Category**: Privacy Overlays & Transport Maintenance
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Veilid 0.5.7, VeilidChat Public Beta & OpenArchive's Production veilid-iroh-blobs Hybrid (Late 2026 Refresh)](./veilid-057-veilidchat-beta-and-openarchive-veilid-iroh-blobs-hybrid-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Capture operational prerequisites before enabling any opt-in Veilid privacy transport in `id`:

1. **Feature-Gated Boundary**: Isolate `veilid-core` (MPL-2.0, ~138K SLoC) behind an optional Cargo feature so default `id` builds avoid fork-patch drift (`[patch.crates-io]`).
2. **Bootstrap Readiness & JNI Hardening**: Implement bounded readiness polling and Android JNI init error guards based on OpenArchive `save-rust` field findings.
