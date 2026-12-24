# GB Studio v4.3.3 (Dec 2026): Live Tilemap Debugger, Eject Web Template & Web Template Plugins

- **Slug**: `gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026`
- **Category**: Retro Cartridge Authoring Tools, Web Export & Debugging UX
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [GB Studio 4.3.3 Eject-Web-Template & Tilemap Debugger UX for ROC Arcade Starter](./gb-studio-433-eject-web-template-and-debugger-for-roc-arcade-starter.md)
  - [GB Studio 4.2–4.3.2 GBVM Bytecode, Web MIDI Music Editor & Plugin Manager (2026)](./gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)
  - [GB Studio 4.3.2 GBVM Constraints & Web Music Tracker Patterns Starter](./starter-gb-studio-432-gbvm-constraints-and-web-music-tracker-patterns-for-roc-arcade-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Released in **December 2026** (commit `7d49d5d`), **GB Studio `v4.3.3`** extends the June 2026 `v4.3.0`–`v4.3.2` Music Editor cycle with three high-leverage authoring and web-distribution features: **live background and overlay tilemap inspection inside the built-in debugger**, **"Eject Web Template"** in Settings for customizing `"Export Web"` HTML5/Wasm packages, and **first-class web template plugins** ([chrismaltby/gb-studio Releases](https://github.com/chrismaltby/gb-studio/releases), [GB Studio Devlog](https://chrismaltby.itch.io/gb-studio/devlog)). Together with `v4.3.x`'s tracker/audio-pipeline upgrades and `v4.2.x`'s frame-spread collision budgeting, GB Studio provides a concrete blueprint for constrained cartridge authoring tools that target both hardware ROMs and customizable web portals.

## 2. Key `v4.2` → `v4.3.3` Capabilities (2026)

| Release                          | Key Capabilities                                                                                                                                                                                               | Design Lesson for ROC Arcade (`#28437`)                                                                                                                    |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v4.3.3`** (Dec 2026)          | Live **background + overlay tilemap viewer** in debugger; **"Eject Web Template"** in Settings; **web template plugins** ([Releases](https://github.com/chrismaltby/gb-studio/releases))                       | Separating default zero-config web export from an explicit "eject" escape hatch + plugin hook lets arcade portal skins evolve without forking the compiler |
| **`v4.3.0`–`v4.3.2`** (Jun 2026) | `.mod` → `.uge` conversion; hUGETracker `.ugi`/`.ugw` import/export; MIDI input; MP3/FLAC/WAV export; **Script editor for instrument subpatterns**; **unused instrument subpatterns stripped at compile time** | Dead-asset stripping on audio subpatterns keeps cartridge ROMs tight without forcing manual cleanup by creators                                            |
| **`v4.2.0`–`v4.2.2`** (Feb 2026) | Configurable **frame-spread projectile collision checks**; `plat_wall_col` read-only field; `scriptBuilder` deprecation; **10-minute plugin compile timeout** (up from 1 min); monochrome sprite preview       | Explicit frame-budgeting knobs (spreading collision checks across frames) expose hardware limits cleanly to non-systems authors                            |

## 3. Failure Modes & Trade-Offs

- **Ejected Template Drift**: Once a creator clicks `"Eject Web Template"`, upstream security or mobile-touch fixes to the default web shell no longer propagate automatically—making **web template plugins** (the composable hook added alongside eject in `v4.3.3`) far safer for long-lived portals.
- **Audio/Editor Stability Under Live Playback**: `v4.3.2`–`v4.3.3` required targeted fixes for freezes when deleting music patterns during playback and palette-editor color-correction mismatches, illustrating why live-preview editors need immutable snapshot handoffs to audio/render threads.

## 4. Concrete Relevance to `developing-today/code`

- **ROC Arcade Web Portal & Authoring (`#28437`)**: Adopt GB Studio `v4.3.3`'s two-tier web packaging model—a managed default web-player shell extendable via declarative **web template plugins** plus an optional eject path—and include a live **background/overlay tilemap inspector** in the ROC Arcade debugger.

## 5. Primary Citations

- [chrismaltby/gb-studio Releases (`v4.3.3` Dec 2026, `v4.2.0`–`v4.2.2` Feb 2026)](https://github.com/chrismaltby/gb-studio/releases)
- [GB Studio Devlog — Chris Maltby (itch.io)](https://chrismaltby.itch.io/gb-studio/devlog)
