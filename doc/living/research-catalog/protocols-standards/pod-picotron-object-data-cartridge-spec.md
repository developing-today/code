# Picotron Object Data (`POD`) & `.p64`/`.p64.png` 256 KB Cartridge Format

- **Slug**: `pod-picotron-object-data-cartridge-spec`
- **Category**: `protocols-standards`
- **Lane**: `lane-1 (games-and-engines)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Picotron Beta (v0.3.0d2) Fantasy Workstation](../software-tools/picotron-beta-fantasy-workstation-pfx6416.md)
  - [id-run-v1 Protocol](./id-run-v1.md)

## Overview

In Lexaloffle's **Picotron** fantasy workstation, every file, save game, sprite sheet, and level map is serialized as **POD (Picotron Object Data)**—a compact representation allowing Lua tables and userdata to be stored and fetched directly via `store()`/`fetch()`. Projects and distributable apps share a single cartridge abstraction: `.p64` (git-friendly text format on host disk, bounded by 16 MB RAM) and `.p64.png` (steganographic PNG cartridge format capped at **256 KB** of ROM data).

## Initial Verified Findings (Late 2026)

- **Unified Project/Bundle Model**: Every Picotron cartridge behaves like a folder inside the virtual filesystem, unifying source code, assets, and custom editors.
- **256 KB Steganographic Distribution**: `.p64.png` expands PICO-8's 32 KB `.p8.png` ceiling by 8x while preserving single-image social sharing and BBS (`Splore`) indexing.

## Open Questions for Deep Research (`r2`)

1. Document the exact POD binary/text wire encoding and LZ4/PX9 compression headers used inside `.p64.png` cartridges.
2. Evaluate adopting a git-friendly text source + compact PNG/Wasm capsule pairing for ROC Arcade (`#28437`) cartridge sharing.

## Primary Links

- [Lexaloffle Official Picotron Page](https://www.lexaloffle.com/picotron.php)
- [Picotron (Wikipedia, 2026)](https://en.wikipedia.org/wiki/Picotron)
