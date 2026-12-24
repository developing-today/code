# Starter Draft: Ebitengine v2.10 Application VM Host-Guest Harness Pattern for ROC Arcade

- **Slug**: `ebitengine-210-application-vm-host-guest-harness-for-roc-arcade`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [Ebitengine v2.10.0 (Sept 2026 Refresh)](./ebitengine-210-pure-go-desktop-application-vm-and-shader-precomp-2026.md)
- **Related Articles**:
  - [Raylib 6.0 `PLATFORM_MEMORY` Headless Golden-Frame Testing](./raylib-60-platform-memory-headless-golden-frame-testing.md)
  - [ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)

## Evaluation Scope

Translate Ebitengine `v2.10.0`'s **Application Virtualization (VM)** design (host-driven guest stepping, synthetic input injection, in-memory framebuffer + audio capture, opt-in headless build tag for CI and AI agents) into a concrete headless test-runner specification for **ROC Arcade (`#28437`)** cartridges.

## Open Questions to Verify in Next Pass

1. **Audio Buffer Determinism**: Define exact sample-per-tick framing (e.g., 48 kHz / 60 Hz = 800 samples/frame) so headless audio capture hashes deterministically alongside framebuffers.
2. **Agent Playtest API**: Specify a minimal JSON/CLI input-injection + PNG/PCM capture protocol so coding agents can playtest ROC Arcade cartridges in CI without a GPU or Xvfb.
3. **Shader Precompilation**: Evaluate precompiling ROC Arcade's WGSL CRT/scanline shaders at build time to mirror `exp/shaderprecomp`.
