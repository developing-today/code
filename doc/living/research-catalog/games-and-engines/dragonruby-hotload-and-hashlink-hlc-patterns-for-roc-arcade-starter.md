# Starter Draft: DragonRuby Hot-Reload & HashLink `hl/c` Patterns for ROC Arcade

- **Slug**: `dragonruby-hotload-and-hashlink-hlc-patterns-for-roc-arcade-starter`
- **Category**: 2D Game Engines & Toolkits
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [DragonRuby GTK & Heaps.io 2D Arcade Engines (2026)](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Scope & Hypothesis

Combine two proven developer-experience patterns for the ROC Arcade platform (`doc/roc-arcade-program/`):

1. **DragonRuby-Style Pure `tick` + Live Hot-Reload**: Preserve serialized cartridge `State` across live Roc recompiles so developers tweak physics/gameplay constants at 60 FPS without restarting a level.
2. **HashLink-Style Dev/Release Split**: Pair fast dev reloads (interpreted/Wasm hot-swap) with AOT native/Wasm32 release bundles from a single CLI command.

## Open Questions

- What is the minimum state-schema migration rule needed so adding a field to Roc `State` doesn't break live hot-reload during playtesting?
