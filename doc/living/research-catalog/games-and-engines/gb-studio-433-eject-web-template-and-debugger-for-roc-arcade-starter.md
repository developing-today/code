# GB Studio 4.3.3 Eject-Web-Template & Tilemap Debugger UX for ROC Arcade

- **Slug**: `gb-studio-433-eject-web-template-and-debugger-for-roc-arcade-starter`
- **Category**: ROC Arcade Web Packaging & Debugger UX
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (Deep Research & Architectural Design Blueprint)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-06-28`
- **Related Items**:
  - [GB Studio v4.3.3 (Dec 2026): Live Tilemap Debugger, Eject Web Template & Web Template Plugins](./gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md)
  - [GB Studio 4.2–4.3.2 GBVM Bytecode, Web MIDI Music Editor & Plugin Manager (2026)](./gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)
  - [GB Studio 4.3.2 GBVM Constraints & Web Music Tracker Patterns](./starter-gb-studio-432-gbvm-constraints-and-web-music-tracker-patterns-for-roc-arcade-2026.md)
  - [Decker `1.71` HTML Cartridges & Dirty-Rect Lessons for ROC Arcade & `id`](./decker-171-2025-2026-mit-hypercard-fantasy-platform-lil-language-lilt-cli-love-deck-html-cartridges-and-dirty-rect-lessons-for-roc-arcade-and-id-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary & Architectural Verdict

Released December 3, 2026, **GB Studio `v4.3.3`** crystallizes a pragmatic two-tier solution to one of the hardest UX problems in multi-game web arcade platforms: **how to let creators customize web-player chrome (bezels, touch pads, custom CSS/JS, portal hooks) and inspect low-level rendering state without forking the core engine or breaking upstream portal security updates**.

GB Studio `v4.3.3` pairs three concrete mechanisms:

1. **Managed Default Web Export + Declarative Web Template Plugins** (composable, upgrade-safe customization).
2. **Explicit `"Eject Web Template"` Escape Hatch** in project settings (full ownership of the exported HTML5/Wasm shell when plugins are insufficient, with clear opt-out from automatic upstream template updates).
3. **Live Background & Overlay Tilemap Debugger** built directly into the preview/run loop (alongside `v4.3.3`'s preview-window security hardening and `v4.3.0`–`v4.3.2`'s compile-time dead-asset stripping for audio subpatterns).

**Verdict for ROC Arcade (`#28437`)**: Adopt this **exact three-tier packaging and debugging contract** across the 298-game ROC Arcade catalog and `Launchpad` portal: ship a single versioned default web-player shell, expose a declarative **web-template plugin hook manifest** for per-game bezels, touch layouts, and leaderboard chrome, provide an explicit `roc-arcade eject-web` escape hatch for bespoke showcases, and embed a **live layer/tilemap/hitbox inspector** in the ROC Arcade dev runner.

## 2. History & Evolution (`v4.2.0` → `v4.3.3`, 2026)

| Release               | Date        | Capabilities Landed                                                                                                                                                                                                                       | Relevance to ROC Arcade                                                                                    |
| :-------------------- | :---------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| **`v4.2.0`–`v4.2.2`** | Feb 2026    | Configurable frame-spread projectile collision checks; `plat_wall_col` read-only field; `scriptBuilder` deprecation; 10-minute plugin compile timeout (up from 1 min); monochrome sprite preview.                                         | Exposes hardware/frame budgets explicitly to creators without hiding deterministic tick costs.             |
| **`v4.3.0`–`v4.3.2`** | Jun 2026    | `.mod` → `.uge` conversion; hUGETracker `.ugi`/`.ugw` import/export; Web MIDI input; MP3/FLAC/WAV export; script editor for instrument subpatterns; **compile-time stripping of unused instrument subpatterns**; GBDK `4.3.0` upgrade.    | Automated dead-asset stripping enforces strict cartridge/Wasm size budgets without manual creator cleanup. |
| **`v4.3.3`**          | Dec 3, 2026 | **Live background & overlay tilemap debugger**; **"Eject Web Template"** in Settings; **first-class web template plugins**; improved security in the game preview window; live playback deletion freeze & palette color-correction fixes. | Blueprint for upgrade-safe web portal packaging, preview isolation, and live rendering inspection.         |

## 3. Web Packaging Model: Managed Shell vs. Plugins vs. Eject

| Packaging Tier                    | How It Works                                                                                                                              | Upstream Security / Mobile Fixes                                 | Creator Flexibility                                           | Recommended ROC Arcade Usage                                                 |
| :-------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- | :------------------------------------------------------------ | :--------------------------------------------------------------------------- |
| **Tier 1: Managed Default Shell** | Versioned HTML/JS/Wasm runner shipped by `Launchpad` / ROC Arcade CLI                                                                     | Automatic on every portal deploy                                 | Standard canvas, keyboard, gamepad, responsive touch D-pad    | Default for ~80%+ of the 298-game ROC Arcade catalog                         |
| **Tier 2: Web Template Plugins**  | Declarative plugin manifest injecting CSS tokens, SVG bezels, custom touch layouts, or leaderboard/telemetry hooks into fixed shell slots | **Automatic** (shell upgrades cleanly around plugin slots)       | High for UI/chrome/input mapping without touching Wasm loader | Preferred customization path for themed arcade cabinets & mobile-first games |
| **Tier 3: Ejected Web Template**  | Copies the full HTML/JS/CSS shell into the game repo (`web-template/`), owned by the game author                                          | **Manual** (creator must merge upstream security/mobile patches) | Total (custom WebGL shaders, custom DOM HUDs, bespoke embeds) | Rare escape hatch for flagship showcases or standalone itch.io exports       |

### Minimal ROC Arcade Web-Template Plugin Contract

To prevent arbitrary script injection while delivering 95% of creator customization needs, define a declarative `web-template.toml` (or JSON) plugin schema in each ROC Arcade game manifest:

1. **`[bezel]`**: Optional SVG/PNG frame asset, integer-scaling lock (`nearest` vs. `smooth`), aspect-ratio lock (`4:3`, `16:9`, `10:9`), and CRT/scanline shader preset ID.
2. **`[touch_controls]`**: Named virtual control preset (`dpad-2btn`, `dpad-4btn`, `twin-stick`, `tap-only`, `card-grid`) with per-button keycode bindings and safe-area inset margins for Android/iOS notches.
3. **`[chrome_slots]`**: Declarative theme tokens (palette CSS custom properties, font family from allowlisted bundle) and optional toggle flags for `Launchpad` leaderboard drawer, pause/save-state bar, and mute/fullscreen controls.
4. **`[isolation]`**: Opt-in capability flags (`require_coop_coep` for SharedArrayBuffer/AudioWorklet, `gamepad_api`, `pointer_lock`) so `Launchpad` serves the exact minimal Content-Security-Policy and cross-origin headers needed by that cartridge.

## 4. Live Tilemap & Layer Debugger Architecture

GB Studio `v4.3.3` embeds a live background + overlay tilemap inspector directly into its debugger, letting authors see VRAM tile indices, scrolling window seams, and overlay occlusion in real time rather than guessing from opaque screenshots.

For the **ROC Arcade dev runner** (both native desktop and browser Wasm dev mode), build an equivalent **zero-overhead-when-disabled** inspection overlay:

1. **Immutable Frame-Snapshot Handoff**: GB Studio `v4.3.2`–`v4.3.3` had to fix editor freezes caused by mutating music/asset state during live playback. In ROC Arcade, the Roc game loop already computes pure state transitions (`Model -> Input -> Model`); the dev host should capture a **read-only frame snapshot** (tile layers, sprite/entity rects, collision AABBs, audio channel levels, and tick duration) at frame end and render the inspector from that immutable snapshot—never mutating live game memory from the UI thread.
2. **Inspectable Layers**:
   - **Background & Overlay Tilemap Grid**: Toggleable tile-index overlay, scroll-camera viewport bounds, and dirty-rect redraw highlights (combining GB Studio's tilemap view with Decker's dirty-rect inspection discipline).
   - **Collision & Hitbox Wireframes**: Color-coded solid tiles, triggers, and projectile hitboxes with per-frame collision check counters (mirroring GB Studio `v4.2`'s frame-spread collision visibility).
   - **Frame-Time & Determinism Strip**: Live 16.67 ms budget bar, PRNG seed/tick counter, and one-click input-replay rewind for reproducing visual bugs.

## 5. Failure Modes, Security Boundaries & Trade-Offs

1. **Ejected Template Bit-Rot & Security Drift**:
   - Once a game ejects its web template, upstream fixes to mobile Safari/Android touch scrolling, `AudioContext` autoplay unlock, Gamepad API quirks, or preview-window XSS/sandboxing (`v4.3.3`'s preview security fix) stop propagating automatically.
   - **Mitigation**: Emit a build-time warning whenever an ejected template lags the current ROC Arcade shell version by > 1 minor release, and keep `web-template.toml` plugins expressive enough that < 5% of catalog games ever eject.
2. **Preview-Window & Portal Sandbox Escapes**:
   - GB Studio `v4.3.3` specifically shipped a security fix for its game preview window. On `Launchpad`, untrusted or community-submitted ROC Arcade web exports must run inside sandboxed `<iframe sandbox="allow-scripts">` origins (distinct from the authenticated `id`/`Launchpad` cookie origin) with strict CSP, communicating high scores or save slots only over validated `postMessage` channels.
3. **Debug Overlay Bloat in Production Wasm Builds**:
   - Shipping tilemap/hitbox debugger UI code inside production game Wasm bundles wastes bytes and leaks internal state. Strip all debugger instrumentation at compile time in release mode (`--release` / feature-gated dev host) so production cartridges stay lean.

## 6. Cross-Platform, Wasm & Android Implications

- **Browser & `Launchpad` Web Portal**: Managed shells + declarative `web-template.toml` plugins let `Launchpad` update COOP/COEP headers, WebGPU/Canvas2D fallbacks, and accessibility (`AccessKit`/ARIA labels) across all 298 games in a single portal deploy.
- **Android WebView & Native Host**: Declarative `[touch_controls]` presets in `web-template.toml` translate 1-to-1 between the browser PWA shell and an Android WebView/native wrapper—preventing every game from reinventing broken touch D-pads or colliding with Android gesture-navigation edges.
- **Standalone Offline Cartridges**: Supporting a single-file or self-contained static export mode (inspired by GB Studio's `"Export Web"` and Decker's HTML cartridges) lets players archive and play ROC Arcade games offline without a live `Launchpad` backend.

## 7. Epistemic Classification: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - GB Studio `v4.3.3` shipped December 3, 2026 (`chrismaltby/gb-studio` releases & `CHANGELOG.md`) with a live background/overlay tilemap debugger, `"Eject Web Template"` in Settings, web template plugins, and improved security in the game preview window.
  - GB Studio `v4.3.0`–`v4.3.2` (Jun 2026) upgraded to GBDK `4.3.0`, added `.mod`→`.uge` conversion, Web MIDI input, instrument subpattern scripting, and compile-time stripping of unused instrument subpatterns.
  - GB Studio `v4.2.0`–`v4.2.2` (Feb 2026) introduced configurable frame-spread projectile collision checks and a 10-minute plugin compile timeout.
- **Vendor / Community Claims**:
  - GB Studio positions its drag-and-drop authoring plus eject/plugin escape hatches as enabling both beginner-friendly zero-config exports and advanced engine customization without forking GB Studio itself.
- **Speculation / Open Questions**:
  - The exact subset of the 298 ROC Arcade games that will need bespoke ejected templates vs. declarative `web-template.toml` plugins can only be finalized once the first 20–30 diverse genres (action, puzzle, rhythm, card/board) are packaged under `Launchpad`.

## 8. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Roc` & ROC Arcade (`#28437`)**: Implement a **versioned default web shell + `web-template.toml` plugin slots + explicit `eject-web` escape hatch**, and add an **immutable-snapshot tilemap/hitbox/frame-budget debugger** to the ROC Arcade dev runner.
- **`Launchpad`**: Serve all ROC Arcade web builds from an isolated sandboxed origin with per-game declarative header/CSP profiles derived from `web-template.toml`, ensuring portal-wide security and mobile-touch upgrades land automatically across non-ejected games.
- **`id`**: Save-slot sync and leaderboard submissions from sandboxed arcade iframes should traverse a narrow, origin-verified `postMessage` capability bridge to `id` rather than exposing `id` session tokens inside game templates.
- **`Fleet` & `Super`**: CI pipelines in `fleet` can lint `web-template.toml` manifests, enforce dead-asset stripping/Wasm size budgets, and flag stale ejected templates automatically across all 298 games.

## 9. Primary Citations

1. [`chrismaltby/gb-studio` — GitHub Releases (`v4.3.3` Dec 2026, `v4.2.0`–`v4.3.2` 2026)](https://github.com/chrismaltby/gb-studio/releases)
2. [`chrismaltby/gb-studio` — `CHANGELOG.md` (`[4.3.3] - 2026-12-03`, Preview Window Security & GBDK `4.3.0`)](https://github.com/chrismaltby/gb-studio/blob/develop/CHANGELOG.md)
3. [GB Studio Devlog — Chris Maltby (itch.io)](https://chrismaltby.itch.io/gb-studio/devlog)
