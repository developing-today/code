# rcheevos rc_client & Single-Pass HDR Scanline Shader Patterns for ROC Arcade (Starter Draft)

- **Slug**: `rcheevos-rc-client-and-hdr-scanline-patterns-for-roc-arcade-starter`
- **Category**: Arcade Achievements & Display Presentation
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [RetroArch & rcheevos 12.1 (Late 2026 Refresh): rc_client, RVZ Hashing, scRGB HDR16, Single-Pass Scanlines & Cloud Sync](./retroarch-and-rcheevos-121-rc-client-rvz-hashing-scrgb-hdr-and-cloudsync-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Adopt proven RetroArch/`rcheevos 12.1` patterns in the ROC Arcade runtime:

1. **Callback-Driven Achievements**: Mirror `rc_client`'s host-callback split (pure trigger VM + pluggable UI/HTTP/container-hash callbacks) so achievements work offline and in Wasm.
2. **Arcade Shell UX**: Add smart integer scaling, optional single-pass scanline shader, kiosk mode, and confirmation-gated quit/reset hotkeys.
