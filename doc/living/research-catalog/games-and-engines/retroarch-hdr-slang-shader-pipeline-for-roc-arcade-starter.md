# Starter Draft: RetroArch HDR/scRGB & Slang Shader Pipeline Lessons for ROC Arcade

- **Slug**: `retroarch-hdr-slang-shader-pipeline-for-roc-arcade-starter`
- **Category**: ROC Arcade Presenter & Display Pipeline
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [RetroArch 1.22.2: HDR/scRGB Pipeline Overhaul, Aggressive Slang Caching & Late-2026 Physics CRT Shaders (VCRT)](./retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026.md)
  - [RetroArch & rcheevos 12.1: rc_client, RVZ Hashing, scRGB HDR & CloudSync (2026)](./retroarch-and-rcheevos-121-rc-client-rvz-hashing-scrgb-hdr-and-cloudsync-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Notes & Actionable Checklist

1. **Decouple SDR & HDR Passes**: Keep ROC Arcade's default CRT/scanline post-process SDR-safe for WebGPU/WebGL2 and standard displays, with an optional RGB-maxing HDR brightness-boost uniform when the host exposes scRGB/HDR16.
2. **Mandatory Pipeline Caching**: Cache compiled presenter shaders keyed by host/presenter version to eliminate first-frame stutter on cabinets and Android devices.
3. **Graceful Preset Error Banner**: Surface invalid shader/preset overrides via an on-screen toast and fall back to crisp integer-nearest scaling.
