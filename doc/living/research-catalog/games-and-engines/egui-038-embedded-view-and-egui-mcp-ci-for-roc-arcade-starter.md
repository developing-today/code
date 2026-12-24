# egui 0.38 EmbeddedView & egui_mcp CI Verification for ROC Arcade Launcher (Starter Draft)

- **Slug**: `egui-038-embedded-view-and-egui-mcp-ci-for-roc-arcade-starter`
- **Category**: Launcher UI & Automated Testing
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [egui 0.35–0.38.1: AccessKit Trees, egui_mcp Agent Inspection, Skrifa/vello_cpu & EmbeddedView for Arcade Launchers (2026)](./egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Prototype a pure-Rust ROC Arcade launcher shell using `egui 0.38+`:

1. **Accessibility & CI Inspection**: Annotate launcher navigation with `Response::accessible_name` / `Area::role` and wire `egui_inspection` (`kittest`) behind a dev-only Cargo feature for headless CI smoke tests.
2. **Canvas Compositing**: Test `EmbeddedView` (`Shape::Clear`) for rendering game viewports cleanly beneath transparent `egui` HUD overlays.
