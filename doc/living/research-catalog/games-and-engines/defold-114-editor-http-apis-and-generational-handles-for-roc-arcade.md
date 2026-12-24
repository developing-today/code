# Starter: Defold 1.14 Editor HTTP APIs & Generational Handles for ROC Arcade

- **Slug**: `defold-114-editor-http-apis-and-generational-handles-for-roc-arcade`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b053`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [Defold 1.13.0 to 1.14.2 & LÖVE 12.0 (Late-2026 Refresh)](./defold-113-to-114-and-love-12-late-2026-refresh.md)

## Research Questions to Resolve

1. **Debug Host Local HTTP / OpenAPI Surface**: Mirroring Defold `1.13.0`–`1.14.1` (`/eval`, `/ref`, `/preview`, OpenAPI discovery), what minimal authenticated localhost endpoints should ROC Arcade's debug host expose for CI and coding agents?
2. **Built-In Debug MP4 Recording**: Can the desktop debug host capture H.264 attract-mode previews and bug-repro clips directly from the framebuffer without external screen recorders?
3. **Generational Entity Handles & Content-Hashed Web Bundles**: How should ROC Arcade standardize generational entity IDs in shared Roc libraries and content-hash web cartridge archives to prevent stale browser-cache mismatches?

## Concrete Next Steps

- Spec an opt-in localhost OpenAPI debug contract (step frame, inject input, dump state, capture PNG/MP4) gated behind a debug flag.
- Verify content-hash cache-busting for Wasm cartridge manifests in the web host.
