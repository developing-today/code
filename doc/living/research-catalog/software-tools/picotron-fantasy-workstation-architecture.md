# Picotron Fantasy Workstation: 480×270 Display, 64-Color Palette & Process Model

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Scope & Why It Matters

**Picotron** is Lexaloffle's successor to [PICO-8](../software-tools/pico8-fantasy-console-architecture-clones.md), expanding the fantasy-console philosophy into a "fantasy workstation" with a larger widescreen framebuffer, expanded palette, multi-process desktop/window manager, and user-extensible tools. Studying where Picotron relaxes PICO-8's 8,192-token and 64 KiB limits—and where it preserves tight constraints—helps calibrate the scope boundaries for larger ROC Arcade (`#28437`) applications.

## Research Questions for `r2` Promotion

1. **System Specs & Memory Model**: Verify exact Picotron display modes (`480×270`), 64-color palette/userdata arrays, Lua 5.4 runtime, and 64-instrument audio synth.
2. **Multi-Process Sandboxing & IPC**: Document how Picotron isolates windowed tools/games and exchanges structured messages/files.
3. **Export & Web Portability**: Check Picotron HTML5/Wasm export size, performance, and mobile touch ergonomics.

## Related Catalog Entries

- [PICO-8 Fantasy Console Architecture](../software-tools/pico8-fantasy-console-architecture-clones.md)
- [MML & WebAudio Chiptune](../software-tools/mml-webaudio-chiptune.md)

## Initial Sources

- [PICO-8 API Cheatsheet](https://pico-8.github.io/pico8-api/)
