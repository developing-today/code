# Starter Draft: Declarative Event-Sheet Cartridge Authoring for ROC Arcade

- **Slug**: `declarative-event-sheet-cartridge-authoring-for-roc-arcade-starter`
- **Category**: Visual / No-Code & Hybrid Arcade Engines
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [GDevelop & Construct 3 Visual Event-Sheet Authoring (2026)](./gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Scope & Hypothesis

Design a minimal JSON/YAML **Event-Sheet IR** (Trigger/Condition → Pure State Delta + Audio/Sprite Command) that compiles cleanly to pure Roc cartridge code and runs in an offline-first browser PWA (inspired by Construct 3's zero-install workflow and GDevelop's open-source behaviors).

## Open Questions

- Which 15–20 core arcade conditions/actions (AABB overlap, tile collision, timer, input edge, spawn/despawn, score delta) cover 80% of classic arcade prototypes without bloating the IR?
