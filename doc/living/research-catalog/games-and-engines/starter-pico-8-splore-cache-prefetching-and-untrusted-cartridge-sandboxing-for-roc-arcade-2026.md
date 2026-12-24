# Starter: PICO-8 Splore Cache Prefetching and Untrusted Cartridge Sandboxing for ROC Arcade (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `games-and-engines` (Lane 1, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Deep Dive (`r2`)**: [PICO-8 (`0.2.6`–`0.2.7`) Deep Dive](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)

## When to Use This Pattern

Apply these PICO-8 `0.2.6`–`0.2.7` lessons when designing the **ROC Arcade Catalog (`#28437`)** launcher, cartridge ABI freeze, and offline handheld/mobile caching strategy.

## Design Checklist

1. **Sandbox every cartridge by default**: Treat community/catalog cartridges as untrusted code (avoiding native-runtime escape classes like PICO-8 `0.2.7`'s local security patch) using Wasm linear memory + Roc capability-bounded host APIs ([WASM-4](./wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026.md)).
2. **Prefetch into a non-expiring offline cache**: Mirror Splore `0.2.7`'s background prefetch queue (`max_prefetch_threads`) and lazy metadata mending so users can browse feeds on Wi-Fi and play cached cartridges offline on phones/handhelds.
3. **Protect pause-menu & controller handoffs**: Support merged controller slots (`merge_joysticks` pattern for handheld-to-TV docking) and directional-input bitmask filtering on destructive menu items.
4. **Run corpus-wide regression scans**: Before any host API or compiler syntax update, validate all catalog cartridges automatically — matching PICO-8's `z8lua` migration discipline ahead of its `0.3` freeze.
