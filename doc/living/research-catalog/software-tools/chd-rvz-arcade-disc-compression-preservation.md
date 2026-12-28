# MAME CHD v5 & RVZ Compressed Lossless Arcade/Disc Preservation Formats

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b014-v1`)
- **Last Verified**: 2026-12-25
- **Tracking**: Refs #20785, #28437

## 1. Architecture & Evolution

Preserving optical and hard-disk arcade dumps (CD-ROM, GD-ROM, DVD, LaserDisc, HDD) alongside 6th-generation console images without sacrificing bit-exact archival verification requires seekable, lossless, block-oriented compression. Two formats dominate modern preservation pipelines:

- **MAME CHD v5 ("Compressed Hunks of Data")**: Evolved across five header versions (on-disk header lengths `76`, `80`, `120`, `108`, and `124` bytes for V1–V5) under MAME's BSD-licensed toolchain (`chdman`), C library (`libchdr`), and pure-managed re-implementations such as [CHDSharp](https://github.com/purelogiccode/CHDSharp) ([CHDSharp 1.7.0 NuGet](https://www.nuget.org/packages/CHDSharp/1.7.0)). A CHD v5 file partitions raw media into fixed-size **hunks** (between `16` bytes and `1 MiB` / `1,048,576` bytes, always a whole multiple of the media's sector/unit size), stores a compressed hunk map for `O(1)` random-access lookup, embeds SHA-1 integrity hashes (`rawsha1`, `sha1`, `parentsha1`), and selects the best codec per hunk from up to 4 codecs in its header table ([chdman Docs](https://docs.mamedev.org/tools/chdman.html)).
  - **Per-Media Defaults**: `createcd` defaults to `8` sectors per hunk (`19,584` bytes for `2,448`-byte raw CD+subcode frames) and codec stack `cdlz,cdzl,cdfl` (LZMA/Zlib for data tracks, FLAC for CD-DA audio tracks); `createdvd` defaults to `2` sectors per hunk (`4,096` bytes) with `lzma,zlib,huff,flac`; `createraw`/`createhd` default to the largest unit multiple `<= 4,096` bytes ([chdman Docs](https://docs.mamedev.org/tools/chdman.html)). Modern encoders including `chdman 0.287+` and `CHDSharp 1.7.0` also support `zstd` and `cdzs` (CD Zstd) with byte-identical parity to MAME ([CHDSharp 1.7.0 NuGet](https://www.nuget.org/packages/CHDSharp/1.7.0)).
- **Dolphin RVZ (derived from WIA v1.00)**: Designed by the Dolphin team specifically for Nintendo GameCube and Wii optical discs (`1.46 GB` / `4.7 GB` / `8.5 GB`) to replace lossy/scrubbed formats (`GCZ`, `WBFS`, legacy `NKit`) ([Dolphin WIA & RVZ Spec](https://github.com/dolphin-emu/dolphin/blob/master/docs/WiaAndRvz.md)). RVZ extends `WIA` by adding **Zstandard** (compression ID `5`, signed compression levels `-22` to `22`), removing lossy `PURGE`, allowing chunk sizes below `2 MiB` down to `32 KiB` (powers of two, with Dolphin's recommended default `128 KiB`), storing Wii partition data decrypted (stripping per-sector hashes into chunk-local `wia_except_list_t` exception lists so Zstd compresses payload efficiently while reconstructing original encrypted sectors bit-for-bit), and encoding pseudorandom disc padding losslessly via **RVZ packing**—storing a 32-bit size flag plus `68` bytes (`17` big-endian `u32` words) of Lagged Fibonacci PRNG seed (`u32 buffer[521]`) instead of compressing gigabytes of random junk ([Dolphin WIA & RVZ Spec](https://github.com/dolphin-emu/dolphin/blob/master/docs/WiaAndRvz.md)).

## 2. Mechanics, Differential Chains & HTTP Range Streaming

### Hunk Size & HTTP Range Streaming Over Object Storage (Cloudflare R2)

Both CHD v5 and RVZ are structurally friendly to HTTP `Range` streaming from immutable object storage (e.g., Cloudflare R2) because every hunk/chunk is independently decompressible once the header and hunk/group map are cached in memory:

- **CHD v5 Hunk Trade-Off**: Default CD hunk size (`19,584` bytes) and DVD/HD hunk size (`4,096` bytes) are small enough for low-latency local disk seeks, but issuing one HTTP `Range` request per `4 KiB`–`19.6 KiB` hunk over WAN incurs high RTT amplification. Browser/Wasm frontends streaming CHD over R2 should either coalesce contiguous hunk ranges into `128 KiB`–`512 KiB` prefetch windows (using the in-memory compressed hunk map to translate logical hunk indices into exact byte ranges) or re-pack streaming-targeted CHD images with larger `--hunksize` (`65,536`–`262,144` bytes) while accepting slightly higher single-seek decompression work ([chdman Docs](https://docs.mamedev.org/tools/chdman.html)).
- **RVZ Chunk Sizing**: Dolphin's `128 KiB` (`131,072` bytes) default chunk size hits a sweet spot for both local random I/O and HTTP `Range` prefetching; third-party converters like `rom-converto` explicitly warn when `--chunk-size` exceeds `1 MiB` because multi-megabyte chunks cause frame-time stutters on weaker playback hardware ([rom-converto GameCube/Wii Docs](https://github.com/DevYukine/rom-converto/blob/main/docs/consoles/gamecube-wii.md)).

### Parent/Child Differential Chains (`libchdr` vs. `CHDSharp` & Frontend Gaps)

- **Mechanics**: A delta/child CHD stores only hunks that differ from its parent CHD; both files must share the same media type, logical size, and hunk size, and the child header embeds `parentsha1` to bind the chain cryptographically ([chdman Docs](https://docs.mamedev.org/tools/chdman.html)).
- **Resolution & Frontend Gaps**: Managed libraries like `CHDSharp` expose both explicit parent paths (`Open("child.chd", parentPath: "parent.chd")`) and hash-based lazy resolvers (`parentResolver: hash => FindParentByHash(hash)`) ([CHDSharp GitHub](https://github.com/purelogiccode/CHDSharp)). By contrast, many libretro cores and RetroArch playlists pass a single file path into `libchdr` without an automated hash-indexed parent resolver, causing delta CHDs (e.g., arcade revision clones or fan-translation patches) to fail to open unless the frontend resolves and mounts the parent CHD explicitly ([libretro/parallel-dc #54](https://github.com/libretro/parallel-dc/issues/54?timeline_page=1), [RePlayOS Changelog](https://www.replayos.com/changelog/)).

## 3. Format Comparison & Trade-Offs

| Dimension               | MAME CHD v5 (`cdlz`/`cdzl`/`cdfl`/`zstd`)                                                          | Dolphin RVZ (`zstd:5`, `128 KiB`)                                                               | Legacy `7z` / `ZIP` Solid Archive                                        |
| :---------------------- | :------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------- |
| **Target Media**        | Arcade HDDs, CD-ROM, GD-ROM, DVD, LaserDisc                                                        | GameCube & Wii optical discs only                                                               | Arbitrary files (cartridge ROMs, raw ISOs)                               |
| **Random Access**       | Direct `O(1)` hunk table lookup                                                                    | Direct chunk/group table lookup                                                                 | Poor (`7z` solid blocks require linear decompress)                       |
| **Audio & Padding**     | FLAC (`cdfl`) for CD-DA; `zstd`/LZMA for data                                                      | Lossless PRNG seed packing (`68`-byte seed) + decrypted Wii partition Zstd                      | Generic dictionary compression; cannot invert Wii crypto or GC PRNG junk |
| **Lossless Round-Trip** | Bit-exact logical/raw image; caveat: CUE/multi-BIN layout metadata differs in cue-sheet formatting | Bit-exact ISO SHA-1 round-trip verified across `dolphin-tool`, `rom-weaver`, and `rom-converto` | Exact byte archive of input files                                        |
| **Compression Ratio**   | ~40–60% on CD/Saturn/PS1/Dreamcast; ~10% smaller than CISO on PSP/DVD                              | Up to ~90% on GameCube/Wii (1.46 GB GC ISO often ~100–160 MB real payload)                      | Highest for cold storage, unusable for direct mount                      |
| **Emulator Support**    | Broad (MAME, RetroArch/`libchdr`, PCSX2, DuckStation, Flycast, PPSSPP `1.17+`, RetroAchievements)  | Dolphin (`5.0-12188+`), `rom-weaver`, `rom-converto`, `bodgit/rvz`                              | Requires full extraction for optical media                               |

## 4. Benchmarks, Performance & Failure Modes

- **Extraction & Compression Speed**: Independent CLI benchmarks in [rom-weaver](https://github.com/rom-weaver/rom-weaver/blob/main/docs/development/performance.md) comparing Rust `rom-weaver` against reference `chdman 0.287` and `dolphin-tool` (RVZ `zstd` level `5`, `128 KiB` chunks) report:
  - **CHD**: `rom-weaver` extracted CD/DVD images `3.1–5.8×` faster than `chdman` (`6–22 s` faster per disc), with compressed output sizes within `0.3%` and extracted data matching `chdman` within `72` bytes (cue-sheet text/line-ending differences only, identical sector payloads).
  - **RVZ**: Sub-second conversion on heavily padded GameCube ISOs because only `~100–160 MB` of real payload out of a `1.46 GB` disc reaches Zstandard after PRNG seed packing; extracted ISOs reproduce the exact source SHA-1 bit-for-bit and output is deterministic across repeated runs ([rom-weaver Performance Docs](https://github.com/rom-weaver/rom-weaver/blob/main/docs/development/performance.md)).
  - **Read Overhead**: Zstandard decompression in RVZ is only marginally slower than uncompressed ISO reads, whereas bzip2/LZMA/LZMA2 incur noticeable runtime latency ([bodgit/rvz README](https://github.com/bodgit/rvz/blob/main/README.md)).
- **Failure Modes & Security Hardening**:
  - **Crafted Metadata Buffer Hazards**: Upstream `libchdr` tracked stack-buffer/metadata parsing hardening (`libchdr #165`); `CHDSharp 1.7.0` mirrors these bounds by capping `TYPE`/`SUBTYPE`/`PGTYPE`/`PGSUB` track fields at `15` characters, rejecting track metadata payloads `> 4 KiB`, and rejecting embedded null bytes ([CHDSharp 1.7.0 NuGet](https://www.nuget.org/packages/CHDSharp/1.7.0)).
  - **Multi-Track Redump CUE Parity**: Extracting a CHD back to single-BIN/CUE does not automatically reconstruct Redump's split multi-BIN per-track layout without external DAT/split tooling, even though the underlying sector stream is lossless.
  - **Hash Matching in Library Managers**: Tools like RomM have encountered bugs matching `.rvz` files directly against external databases (`romm#3649`, `romm#3650`) because hashing the compressed container differs from hashing the logical decrypted/re-encrypted disc stream ([rommapp/romm #3650](https://github.com/rommapp/romm/issues/3650)).

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm / Browser**: `libchdr` (C) and pure-Rust parsers (`rom-weaver`) compile cleanly to WebAssembly, allowing browser libretro hosts to mount CHD/RVZ images via an async HTTP `Range` block cache (backed by OPFS / IndexedDB) without downloading a full `700 MB`–`4.7 GB` disc before boot. Keep hunk/chunk sizes `<= 128 KiB`–`256 KiB` to avoid blocking main-thread Wasm audio/video frame budgets (`16.6 ms` at 60 Hz).
- **Android**: Mobile storage I/O and thermal budgets strongly favor `zstd` (`cdzs` / RVZ `zstd:5`) over `lzma` (`cdlz`) because Zstd decompresses at hundreds of MB/s on ARM64 NEON with minimal battery impact, while keeping large disc libraries within scoped-storage / SD-card quotas.

## 6. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: CHD v5 header lengths (`76`/`80`/`120`/`108`/`124` bytes), hunk-size bounds (`16 B`–`1 MiB`), default CD (`19,584 B`, `cdlz,cdzl,cdfl`) and DVD (`4,096 B`) settings, and parent/child `parentsha1` mechanics (`docs.mamedev.org/tools/chdman.html`); RVZ Zstd ID `5`, `>= 32 KiB` power-of-two chunks, `68`-byte PRNG seed packing, and decrypted Wii partition storage (`dolphin/docs/WiaAndRvz.md`); `CHDSharp 1.7.0` byte-identical parity and `libchdr #165` metadata bounds (`nuget.org/packages/CHDSharp/1.7.0`); `rom-weaver` extraction speedups and exact SHA-1 round-trip verification (`github.com/rom-weaver/rom-weaver`).
- **Vendor / Project Claims**: Up to `90%` RVZ compression ratios depend heavily on per-title GameCube/Wii junk-padding ratios (`retrogamecorps.com`).
- **Speculation / Open Engineering Work**: Exact p95 frame-drop latency of coalesced HTTP `Range` CHD streaming from Cloudflare R2 into an Emscripten/Wasm libretro core remains to be benchmarked in-repo.

## 7. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **ROC Arcade (`#28437`) & Launchpad**: Standardize disc-based archival test assets on **CHD v5** (CD/arcade HDD/GD-ROM/DVD, preferring `cdzs`/`zstd` for fast Wasm/Android seek latency) and **RVZ (`zstd:5`, `128 KiB`)** for GameCube/Wii—never lossy `GCZ` or legacy `NKit`. Build a content-addressed parent-CHD resolver into any future Launchpad/Roc media loader so differential CHDs work seamlessly without manual path wiring.
- **`id` & `Fleet` Object Storage (Cloudflare R2)**: Store immutable CHD/RVZ blobs in R2 keyed by logical content hash (inner `rawsha1` / ISO SHA-1, not container hash) so deduplication and verification match Redump/MAME DATs, and expose CORS-enabled `Range` endpoints for lazy Wasm/Android streaming.
- **`Super` (Archival Indexing)**: Index both container metadata and inner `rawsha1`/track tables during ingest (avoiding the RomM container-hash pitfall) and enforce `libchdr #165`-style `<= 4 KiB` metadata bounds when parsing untrusted user-uploaded CHDs.

## 8. Related Catalog Entries

- [libretro Core API & RetroArch Wasm/Android Frontends](../software-tools/libretro-api-retroarch-wasm-android-frontends.md)
- [WASM-4 & TIC-80 Fantasy Console Architectures](../software-tools/wasm4-tic80-fantasy-console-architectures.md)
- [GGPO & GGRS Rollback Netcode](../protocols-standards/ggpo-ggrs-rollback-netcode-deterministic-arcade.md)

## 9. Primary Citations

- [MAME Documentation — `chdman` (CHD File Manager)](https://docs.mamedev.org/tools/chdman.html)
- [Dolphin Emulator — WIA and RVZ File Format Specification (`WiaAndRvz.md`)](https://github.com/dolphin-emu/dolphin/blob/master/docs/WiaAndRvz.md)
- [purelogiccode/CHDSharp (GitHub)](https://github.com/purelogiccode/CHDSharp)
- [CHDSharp 1.7.0 Release & Codec/Hardening Notes (NuGet, Nov 2026)](https://www.nuget.org/packages/CHDSharp/1.7.0)
- [rom-weaver — CHD, RVZ, 7z, and ZIP Performance & Parity Benchmarks](https://github.com/rom-weaver/rom-weaver/blob/main/docs/development/performance.md)
- [rom-converto — GameCube/Wii RVZ Format & Chunk-Size Notes (Dec 2026)](https://github.com/DevYukine/rom-converto/blob/main/docs/consoles/gamecube-wii.md)
- [bodgit/rvz — Pure Go RVZ Reader & Compression Trade-Offs](https://github.com/bodgit/rvz/blob/main/README.md)
- [libretro/parallel-dc Issue #54 — CHD v5 Support](https://github.com/libretro/parallel-dc/issues/54?timeline_page=1)
- [RePlayOS Changelog — `libchdr` & RetroAchievements CHD Support](https://www.replayos.com/changelog/)
- [rommapp/romm Issue #3650 — Wii `.rvz` Hash Matching Bug](https://github.com/rommapp/romm/issues/3650)
