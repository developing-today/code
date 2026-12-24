# RetroArch & rcheevos 12.1 (Late 2026 Refresh): rc_client, RVZ Hashing, scRGB HDR16, Single-Pass Scanlines & Cloud Sync

- **Slug**: `retroarch-and-rcheevos-121-rc-client-rvz-hashing-scrgb-hdr-and-cloudsync-2026`
- **Category**: Retro Emulation Frontends, Achievements & CRT/HDR Rendering
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [rcheevos rc_client & Single-Pass HDR Scanline Shader Patterns for ROC Arcade Starter](./rcheevos-rc-client-and-hdr-scanline-patterns-for-roc-arcade-starter.md)
  - [RetroAchievements & rcheevos (2025–2026): Declarative Memory Triggers & Custom Hosts](./retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026.md)
  - [rcheevos-Style Declarative Achievements & Leaderboards for ROC Arcade](./rcheevos-style-declarative-achievements-and-leaderboards-for-roc-arcade.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

By late **2026**, **RetroAchievements' `rcheevos`** C library reached **`12.1`** inside **RetroArch**, consolidating emulator integration around the high-level **`rc_client`** state machine while adding **RVZ disc-image hashing**, clearer expired-token error reporting, and unsupported-achievement notices ([rcheevos GitHub](https://github.com/RetroAchievements/rcheevos), [RetroArch CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md)). In parallel, RetroArch shipped major arcade-display and UX upgrades directly relevant to modern retro frontends: **`scRGB` (HDR16)** and multi-mode **HDR Expand Gamut** on D3D11/D3D12/Vulkan, **fast HDR single-pass scanline simulation**, **`--cloudsync`** CLI sync-and-exit with conflict resolution (plus iCloud Drive support), smart integer scaling with title-safe area handling, and the cycle-accurate **Geolith** Neo Geo core on Steam ([RetroArch CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md), [RetroArch Steam News](https://store.steampowered.com/oldnews/?l=finnish&appids=1118310&appgroupname=RetroArch&feed=steam_community_announcements)).

## 2. `rcheevos 12.1` Integration Architecture

- **`rc_client` Over Raw `rapi`**: `rcheevos` explicitly recommends **`rc_client_t`** (state machine with host-supplied UI and HTTP callbacks) over manually orchestrating `rapi` URL builders (`rc_api_user.h`, `rc_api_runtime.h`), which do not perform HTTP I/O themselves ([rcheevos GitHub](https://github.com/RetroAchievements/rcheevos)).
- **Custom File Handlers (`rc_hash.h`) & RVZ Support**: `rhash` (and `rc_client`) accept custom file open/read callbacks so frontends can hash games inside **ZIP**, **CHD**, or (as of `rcheevos 12.1`) **RVZ** containers without extracting gigabytes to disk ([rcheevos GitHub](https://github.com/RetroAchievements/rcheevos), [RetroArch CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md)).
- **Hardcore & Token Hygiene**: Recent RetroArch/`rcheevos` fixes elevated expired-token alerts from info to error, added unsupported-achievement notices, fixed hardcore-mode state leaks, and reinitialized rewind buffers on achievement-enabled game loads ([RetroArch CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md), [RetroArch Steam News](https://store.steampowered.com/oldnews/?l=finnish&appids=1118310&appgroupname=RetroArch&feed=steam_community_announcements)).

## 3. Display, Input & Cloud Sync Takeaways for Modern Arcade Frontends

| Subsystem                  | Recent RetroArch Capability                                                                                                                                                                                                                                 | Design Lesson for ROC Arcade                                                                                          |
| -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **HDR & CRT Presentation** | `scRGB` (HDR16), RGB-max inverse tone mapping, multi-mode HDR Expand Gamut, **fast HDR single-pass scanline simulation**, smart integer scaling with title-safe area ([RetroArch CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md)) | Single-pass HDR scanlines preserve CRT brightness without multi-pass shader overhead on integrated GPUs and handhelds |
| **Cloud Save Sync**        | `--cloudsync` CLI sync-and-exit, explicit **conflict resolution options**, Linux default cloud sync, iCloud Drive backend ([RetroArch CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md))                                            | Always expose headless CLI save-sync + explicit conflict prompts before overwriting high-score/save files             |
| **Input & Safety**         | Physical-identifier autoconfig matching, gyro/accelerometer axis remapping, confirmation prompts on reset/close-content hotkeys, kiosk mode hiding Settings ([RetroArch CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md))          | Confirmation-gate destructive hotkeys and support kiosk mode for living-room/cabinet arcade setups                    |

## 4. Cross-Platform, Wasm & Android Implications

- **Zero-Network Core Library**: Because `rcheevos` is pure portable C with callback-driven HTTP (`rc_client`) and custom stream readers (`rc_hash`), it compiles cleanly to Android NDK, desktop Linux/macOS/Windows, and Emscripten/Wasm (where RetroArch also added `dice` discrete-logic arcade core support).

## 5. Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

- **Callback-Driven Achievement Engine**: Modeling ROC Arcade's achievement/leaderboard runtime on `rc_client`'s callback boundary (decoupling trigger evaluation from HTTP/UI/container I/O) keeps game logic deterministic and testable offline.
- **Cabinet UX Defaults**: Adopt RetroArch's smart integer scaling, optional single-pass scanline shader, kiosk mode, and confirmation-gated reset/quit hotkeys as baseline ROC Arcade shell requirements.

## 6. Verification & Epistemic Notes

- **Verified Facts**: `rcheevos` `master`-branch stability recommendation, `rc_client_t` callback design, `rapi` URL-only scope, `rc_hash.h` custom ZIP/CHD handlers, `rcheevos 12.1` upgrade + RVZ hashing + expired-token error severity, `scRGB` (HDR16), fast HDR single-pass scanline simulation, `--cloudsync` conflict resolution, kiosk mode, and Geolith core are verified directly from `RetroAchievements/rcheevos`, `libretro/RetroArch/blob/master/CHANGES.md`, and RetroArch Steam announcements.
