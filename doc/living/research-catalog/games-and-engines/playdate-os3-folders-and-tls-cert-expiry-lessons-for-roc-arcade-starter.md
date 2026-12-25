# Playdate OS 3.0 Folders & TLS Cert Expiry Lessons for ROC Arcade (Starter Draft)

- **Slug**: `playdate-os3-folders-and-tls-cert-expiry-lessons-for-roc-arcade-starter`
- **Category**: ROC Arcade Launcher UX & Long-Term Resilience
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Playdate OS 3.0–3.1.2, Season Three & Embedded TLS Expiry Lessons (Late 2026 Refresh)](./playdate-sdk-30-to-312-season-three-and-1bit-crank-contract-refresh-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Apply two concrete Playdate 2025–2026 lessons to the ROC Arcade shell:

1. Build folder/collection indexing (Catalog, Recent, Sideloaded, Custom) and storage quotas from v1 so 100–1,000+ cartridges never require a launcher rewrite.
2. Never pin short-lived TLS certs in standalone launchers; verify cartridges by content hash (BLAKE3/Ed25519) and guarantee 100% offline launch.
