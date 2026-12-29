# shadPS4 Core/Launcher Split, `.zar` Archives & Shader Recompiler Lessons for ROC Arcade

- **Slug**: `shadps4-core-launcher-zar-lessons-starter`
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `lane1-b047` (`research-library-lane1-b047-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [shadPS4 (`v0.8`–`v0.21.0`, 2025–Dec 2026) Deep Dive](./shadps4-v08-to-v021-2025-2026-ps4-x86-direct-exec-gcn-vulkan-scenet-p2p-and-rosetta2-2026.md)
  - [RPCS3 ARM64 LL/SC Contention & RSX Surface-Cache Lessons](./rpcs3-arm64-llsc-contention-and-rsx-surface-cache-lessons-for-roc-arcade-hosts-2026.md)

## Architectural Lessons for `doc/roc-arcade-program/`

1. **Decoupled Core & Launcher**: Keeping the emulator/runtime core headless and CLI-addressable (`--mount`, clean-process launch per game) prevents UI crashes or Qt/WebView dependencies from infecting automated headless soak tests and CI benchmarks.
2. **Direct Compressed Archive Mounting (`.zar`)**: Distributing ROC Arcade cartridges as single-file compressed archives that mount read-only without extraction reduces filesystem churn on Android and Nix store deployments.
3. **Telemetry Overlay Primitives**: Exposing draw-call counts, dispatch counts, and frame-pacing timers directly inside the runtime overlay (as shadPS4 `v0.21+` does) accelerates regression triage far more than external profilers alone.
