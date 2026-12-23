# MAME CHD v5 & RVZ Compressed Lossless Arcade/Disc Preservation Formats

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Scope & Why It Matters

Preserving optical and hard-disk arcade dumps (CD-ROM, GD-ROM, DVD, LaserDisc, HDD) without sacrificing bit-exact archival verification requires seekable, lossless hunk compression. **MAME CHD v5** ("Compressed Hunks of Data")—BSD-licensed in MAME and supported via `libchdr` and pure-managed implementations like [CHDSharp](https://github.com/purelogiccode/CHDSharp)—combines per-media codecs (`cdlz`, `cdzl`, `cdfl`, `zstd`, `lzma`, `flac`, `avhu`), parent/child differential chains, and embedded SHA-1 verification, while enabling direct random-access reads inside RetroArch/libretro and RetroAchievements ([libretro/parallel-dc #54](https://github.com/libretro/parallel-dc/issues/54?timeline_page=1), [RePlayOS Changelog](https://www.replayos.com/changelog/)).

## Research Questions for `r2` Promotion

1. **Hunk Size & HTTP Range Streaming**: Benchmark random-access hunk reads over HTTP Range requests from Cloudflare R2 for browser/Wasm libretro cores.
2. **Parent/Child Differential Chains**: Document how `libchdr` and `CHDSharp` resolve parent CHDs by hash and where RetroArch frontends still have gaps.
3. **CHD v5 vs. Dolphin RVZ**: Compare lossless round-trip guarantees, zstd compression ratios, and metadata preservation (Redump multisession/pregap cues) across arcade and 6th-gen console media.

## Related Catalog Entries

- [libretro Core API & RetroArch Wasm/Android Frontends](../software-tools/libretro-api-retroarch-wasm-android-frontends.md)

## Initial Sources

- [purelogiccode/CHDSharp (GitHub)](https://github.com/purelogiccode/CHDSharp)
- [libretro/parallel-dc Issue #54 — CHD v5 support](https://github.com/libretro/parallel-dc/issues/54?timeline_page=1)
- [RePlayOS Changelog — libchdr & RetroAchievements CHD support](https://www.replayos.com/changelog/)
