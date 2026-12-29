# Cemu (`v2.4`–`v2.6`) & the May 2026 GitHub Release Supply-Chain Compromise: Wii U Emulation & Immutable Binary Distribution Lessons

- **Category**: `games-and-engines`
- **Lane**: `research-library-lane1` (`lane1-b051`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Dolphin `2603`–`2609` Triforce Arcade & Buildbot Security](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
  - [RPCS3 `2025`–`2026` Namco System 357/369 & RSX Rearchitecture](./rpcs3-2025-2026-80pct-playable-namco-system-357-369-arcade-rsx-rearchitecture-and-arm64-atomics-2026.md)
  - [Starter: Cemu May 2026 Release Hijack & Immutable Provenance Gate for ROC Arcade](./starter-cemu-may-2026-release-hijack-and-immutable-provenance-gate-for-roc-arcade-2026.md)

## 1. Executive Summary

[Cemu](https://github.com/cemu-project/Cemu/releases) is the leading open-source Wii U emulator (`v2.4` Nov 2024 → `v2.5` Dec 2024 → `v2.6` Feb 6, 2025, commit `a6fb0a48eb437a8a41c13b782ac8ae0433bf8f98`), featuring multi-platform Linux, macOS, and Windows builds over Vulkan and OpenGL. In **May 2026**, Cemu became the focal point of a major open-source supply-chain incident with direct architectural lessons for ROC Arcade Catalog binary distribution and Nix packaging: **an attacker silently replaced the official Linux `v2.6` GitHub Release assets 15 months after publication without touching git tags, `main`, or CI workflows** ([Cemu Issue #1911](https://github.com/cemu-project/Cemu/issues/1911), [Datadog Security Labs May 14, 2026](https://securitylabs.datadoghq.com/articles/backdoored-cemu-release-teampcp-supply-chain-campaign/)).

## 2. Anatomy of the May 2026 Cemu `v2.6` Supply-Chain Compromise

Verified from [Cemu Issue #1911](https://github.com/cemu-project/Cemu/issues/1911) and [Datadog Security Labs](https://securitylabs.datadoghq.com/articles/backdoored-cemu-release-teampcp-supply-chain-campaign/):

- **Attack Vector**: On **May 7–8, 2026**, GitHub account `MangelSpec` (no prior contributions to `cemu-project/Cemu`; attributed to **TeamPCP**, linked to the TanStack and Mistral supply-chain campaign) deleted the original `github-actions[bot]` Linux assets from the February 6, 2025 `v2.6` release and re-uploaded trojanized replacements:
  - `Cemu-2.6-x86_64.AppImage` (**19,897 downloads** before discovery)
  - `cemu-2.6-ubuntu-22.04-x64.zip` (an evasive variant using a sentinel file and two-stage execution gate)
- **Payload**: Both backdoored Linux archives bundled a malicious Python zipapp (`startup`). Meanwhile, the original macOS (`cemu-2.6-macos-12-x64.dmg`) and Windows (`cemu-2.6-windows-x64.zip`) assets remained untouched.
- **Why Traditional Git Audits Missed It**:
  - The `v2.6` git tag still pointed to commit `a6fb0a48eb437a8a41c13b782ac8ae0433bf8f98`.
  - Zero unauthorized commits landed on `main` or `.github/workflows/`.
  - Out of 44 workflow runs in May 2026, zero were `Deploy release`.
  - **Root structural flaw**: GitHub Release binary attachments are **mutable** after publication; any compromised maintainer/bot token with release-write permissions can swap binaries in place without leaving a git history trace.

## 3. Emulator Engineering & Security Comparison

Alongside [Dolphin's 2026 buildbot security hardening](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md) and [PICO-8's `0.2.7` untrusted cartridge patch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md), the Cemu `v2.6` incident highlights two distinct threat surfaces for game/arcade platforms:

1. **Runtime Sandbox Boundary**: Untrusted cartridges/ROMs executing inside a host VM (mitigated by Wasm/Roc capability sandboxing).
2. **Release Artifact Mutability**: Trusted host binaries or prebuilt cartridges hosted on mutable release pages (mitigated only by **content-addressed digests**, Sigstore/SLSA attestations, or Nix from-source derivations pinned to git commit hashes).

## 4. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

- **Immutable Release Manifests**: Every ROC Arcade host binary and cartridge bundle must ship with immutable SHA-256 digests (`SHA256SUMS` / `MANIFEST.json`) verified out-of-band or via **BLAKE3/`bao-tree`** content addressing—never fetched blindly by mutable GitHub Release asset URL.
- **Nix From-Source & Cloudflare R2 Pinning**: Building emulators/hosts from pinned git commits via Nix (and serving content-addressed NARs from the Cloudflare Nix binary cache) would have completely neutralized the Cemu `v2.6` asset-swap attack because the underlying git tag `a6fb0a48...` was never compromised.
