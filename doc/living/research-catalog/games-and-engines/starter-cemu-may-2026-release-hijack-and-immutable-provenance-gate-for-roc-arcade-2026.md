# Starter Draft: Cemu May 2026 Release Hijack & Immutable Provenance Gate for ROC Arcade

- **Category**: `games-and-engines`
- **Lane**: `research-library-lane1` (`lane1-b051`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Research**: [Cemu `v2.4`–`v2.6` & May 2026 Supply-Chain Compromise](./cemu-24-to-26-and-may-2026-github-release-supply-chain-compromise-wii-u-emulation-and-immutable-binary-lessons-2026.md)

## Defense-in-Depth Checklist for ROC Arcade & `fleet`

1. **Never Fetch Mutable GitHub Release Assets Unverified**: Require pinned SHA-256 / BLAKE3 hashes or GitHub Artifact Attestations (SLSA provenance) for every downloaded host binary, emulator, or toolchain.
2. **Prefer Nix From-Source Builds**: Pin third-party emulators and engines by immutable git commit SHA (`a6fb0a48...` style) + `narHash` in Nix flakes so post-release GitHub asset swaps cannot poison `fleet` or ROC Arcade builds.
3. **Audit Release-Write Permissions**: Restrict GitHub Release asset mutation to short-lived OIDC release workflows and enable immutable-release protections where supported.
