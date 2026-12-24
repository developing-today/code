# Headless CLI & MCP Agent Game Authoring for ROC Arcade (Starter Draft)

- **Slug**: `headless-cli-and-mcp-agent-game-authoring-for-roc-arcade-starter`
- **Category**: ROC Arcade Authoring & Automation
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [COCOS 4: Full MIT Open-Sourcing, Headless CLI, MCP AI-Native Workflow & PinK (2026)](./cocos-4-mit-open-source-headless-cli-mcp-and-pink-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Translate COCOS 4's `cocos-cli` Full IDE Headless Mode and MCP-first tooling into a minimal **ROC Arcade CLI/MCP contract**:

1. **Headless Deterministic Runner**: Step a cartridge for `N` frames with scripted input vectors, dumping state hashes and optional PNG frame captures for CI regression tests.
2. **Asset & Metadata Mutators**: CLI subcommands (and optional MCP tools) to validate sprite atlases, palette constraints, and cartridge manifests with strict SemVer compatibility checks.

## Open Questions

- What is the smallest JSON schema for frame-stepped replay assertions that works identically in Nix CI and agent-driven playtesting?
- How do we enforce human-readable diffability so agent edits never produce opaque binary scene blobs?
