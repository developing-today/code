# LibGodot Embedding & AccessKit Patterns for ROC Arcade (Starter Draft)

- **Slug**: `libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter`
- **Category**: ROC Arcade Host & Accessibility Patterns
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Godot 4.5–4.6 Production Milestones: Jolt, LibGodot, AccessKit & Android GABE (2026 Refresh)](./godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Evaluate two concrete patterns surfaced by Godot 4.5–4.6 for the **ROC Arcade** Rust/Wasm host:

1. **AccessKit Integration**: Wire the Rust `accesskit` crate into the ROC Arcade launcher shell (game picker, keybind remapper, scoreboard, pause overlay) so screen readers work natively on Linux, Windows, macOS, and Android.
2. **Host-Embeddable Library Lifecycle**: Mirror LibGodot's explicit `init` / `step` / `render` / `shutdown` library boundary so ROC Arcade cartridges embed cleanly inside `id`, desktop launchers, or standalone native binaries without owning the process `main()`.

## Open Questions

- How should AccessKit tree updates throttle during 60 FPS gameplay overlays without allocating per frame?
- Can AOT shader baking (WGSL -> target IR) run as a reproducible Nix build step for ROC Arcade hosts?
