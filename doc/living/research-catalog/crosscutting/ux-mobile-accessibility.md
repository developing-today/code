# UX, Mobile Controls & Accessibility

- **Status:** `Deep Research Complete`
- **Category:** `crosscutting`
- **Lane:** `lane-1` (`games-and-engines`)
- **Tracking Issue(s):** `#20785`, `#27658`, `#28272`, `#28443`, `#27587`, `#27591`, `#27574`
- **Related Entries:** [`../software-tools/roc.md`](../software-tools/roc.md), [`offline-sync-revalidation.md`](offline-sync-revalidation.md), [`../software-tools/accesskit-aria-canvas.md`](../software-tools/accesskit-aria-canvas.md), [`../games-and-engines/arcade-input-to-photon-latency-budget-for-roc-arcade.md`](../games-and-engines/arcade-input-to-photon-latency-budget-for-roc-arcade.md), [`../games-and-engines/defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md`](../games-and-engines/defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md), [`../games-and-engines/pixijs-v8-18-to-819-and-pixijs-3d-nov-2026-webgpu-compute-culling-transient-msaa-html-source-and-agent-skills-vs-phaser-4-and-littlejs-for-roc-arcade-2026.md`](../games-and-engines/pixijs-v8-18-to-819-and-pixijs-3d-nov-2026-webgpu-compute-culling-transient-msaa-html-source-and-agent-skills-vs-phaser-4-and-littlejs-for-roc-arcade-2026.md), [`../games-and-engines/kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md`](../games-and-engines/kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)
- **Last Updated:** `2026-12-29`
- **Last Researched:** `2026-12-20`
- **Next Refresh:** `2027-03-20`

## 1. Overview

Cross-platform usability and accessibility architecture for browser, PWA, Android, and desktop arcade/app surfaces. Covers WCAG 2.2 AA compliance (`2.5.8 Target Size (Minimum)` and `2.5.5` / HIG `>= 44 px` touch ergonomics), soft-keyboard viewport management (`VirtualKeyboard API` + `visualViewport` fallback), notch/safe-area geometry, simultaneous multi-touch game + chat controls, `200%` desktop zoom reflow, reduced-motion / reduced-flash sensory profiles, streamer privacy mode, and canvas assistive-technology bridges.

## 2. Standards, Mechanics & Specification

### Touch Target Sizing (WCAG 2.2 AA vs. Mobile HIG)

- **WCAG 2.2 Success Criterion `2.5.8 Target Size (Minimum)` (Level AA, legal baseline for EAA compliance):** Interactive targets must enclose at least a **24×24 CSS pixel** square (or maintain equivalent non-overlapping spacing clearance), measured independently of browser zoom ([W3C WAI Understanding 2.5.8](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html)).
- **Mobile Game & HIG Target Floor (`>= 44–48 px`):** For active thumb controls (virtual D-pad, jump, thrust, chat Send) and WCAG AAA (`2.5.5`), enforce a **`>= 44×44 CSS px`** minimum hit-box (48 dp on Android Material, 44 pt on Apple HIG) with `>= 8 px` inter-target gutters to prevent thumb mis-taps during high-tempo arcade play. Visually compact icons can preserve small artwork while extending invisible padding to hit `44×44 px`.

### Soft-Keyboard & Safe-Area Viewport Architecture

- **VirtualKeyboard API (`navigator.virtualKeyboard.overlaysContent = true`):** Opts out of jarring browser viewport resizing when mobile chat opens, exposing CSS environment variables `env(keyboard-inset-height)` / `env(keyboard-inset-bottom)` and the `geometrychange` event so chat composers and Send buttons dock cleanly above the keyboard without shrinking or resetting the game canvas ([MDN VirtualKeyboard API](https://developer.mozilla.org/en-US/docs/Web/API/VirtualKeyboard_API), [MDN overlaysContent](https://developer.mozilla.org/en-US/docs/Web/API/VirtualKeyboard/overlaysContent)).
- **Cross-Browser Fallback (`visualViewport` + `dvh`):** Because `navigator.virtualKeyboard` is not yet Baseline across iOS Safari and Firefox, pair feature detection (`"virtualKeyboard" in navigator`) with `window.visualViewport` `resize`/`scroll` listeners and CSS `100dvh` + `env(safe-area-inset-top|right|bottom|left)` (with `viewport-fit=cover`) so HUD elements never collide with iOS Dynamic Island, Android camera cutouts, or gesture bars.

### Input Safety, Reduced Motion & Sensory Controls

- **Zero Stuck-Input Invariant:** Focus loss (`window.blur`), tab switch (`visibilitychange`), `pointercancel`, and `lostpointercapture` must immediately clear all held directional, thrust, and action states (see [`../games-and-engines/arcade-input-to-photon-latency-budget-for-roc-arcade.md`](../games-and-engines/arcade-input-to-photon-latency-budget-for-roc-arcade.md)).
- **Media-Query Defaults + User Overrides:** Respect `prefers-reduced-motion: reduce`, `prefers-contrast: more`, and `forced-colors: active` on first load, while persisting explicit per-user toggles for:
  - **Reduced Effects / No-Flash Mode:** Disables full-screen weather lightning, alarm strobes (keeping luminance flashes well below WCAG `2.3.1` 3 flashes/sec threshold), and rapid camera shake/zoom transitions.
  - **Hold-to-Toggle & One-Handed Modes:** Allows continuous actions (e.g., Cave Copter thrust or auto-fire) to toggle on tap for players with motor fatigue or tremors.
  - **Streamer Mode:** Redacts session tokens, peer IDs, room invite codes, and direct-message previews from HUD overlays.
- **Canvas Screen-Reader & Keyboard Parity:** Custom WebGL/WebGPU/2D canvases are opaque to assistive tech; pair canvas menus and HUD counters with an AccessKit tree (native/Wasm) or synchronized ARIA shadow DOM (see [`../software-tools/accesskit-aria-canvas.md`](../software-tools/accesskit-aria-canvas.md)), and maintain visible `:focus-visible` rings at `200%` desktop zoom.

## 3. Failure Modes & Audit Checklist

| Failure Mode                                    | Symptoms                                                                                      | Fix / Gate                                                                                                                        |
| ----------------------------------------------- | --------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| **Chat keyboard squashes game canvas**          | Canvas resizes to 180 px height, triggering WebGL context resize/clear and hiding Send button | Use `overlaysContent = true` + `env(keyboard-inset-bottom)` with `visualViewport` fallback; keep canvas locked to layout viewport |
| **Touch targets shrink under landscape notch**  | Corner pause/mute buttons become unreachable or `< 44 px` in phone landscape                  | Apply `padding: env(safe-area-inset-*)` on HUD shell and assert `getBoundingClientRect() >= 44px` in mobile Playwright tests      |
| **Arrow keys scroll page or lose filter focus** | Pressing Up/Down in arcade catalog scrolls viewport instead of moving focus                   | Manage roving `tabindex` + `preventDefault()` on arrow keys inside composite widgets (`#27574`)                                   |
| **Stuck thrust on mobile notification**         | Incoming SMS banner triggers `pointercancel`, leaving thrust latched on                       | Wire `pointercancel` + `visibilitychange` to `clearAllHeldInputs()` (`#27591`)                                                    |

## 4. Cross-Platform, Wasm & Android Implications

- **Android WebView / TWA:** Supports `navigator.virtualKeyboard` (`overlaysContent`), `dvh`, and `safe-area-inset-*`; ensure `windowSoftInputMode="adjustResize"` is coordinated with `overlaysContent` so native resize does not double-offset the chat bar.
- **Desktop `200%` Zoom:** Use `rem`-scaled HUD panels and responsive flex/grid wrapping so launcher chrome never clips or horizontally scrolls at `1280×720` @ `200%` zoom (640 CSS px effective width).

## 5. Related Entities for Recursive Discovery

- [`../software-tools/accesskit-aria-canvas.md`](../software-tools/accesskit-aria-canvas.md) — AccessKit accessibility tree bridges & ARIA canvas shadow trees
- [`../games-and-engines/arcade-input-to-photon-latency-budget-for-roc-arcade.md`](../games-and-engines/arcade-input-to-photon-latency-budget-for-roc-arcade.md) — Pointer Events v3, Gamepad API & haptics
- Game Accessibility Guidelines (GAG) & Xbox Accessibility Guidelines (XAG) conformance checklists

## Supplemental: Relevance to `developing-today/code`

- Grounded in `doc/super/2026-12-19_improvement-program.md` (44-screenshot mobile audit; Screenshot #44 preferred defaults) and `doc/super/phone.md`.
- Directly supports open/tracked work: `#27587` (`44px` touch targets), `#27591` (Cave Copter touch thrust), `#27574` (arrow-key browse filter focus), `#27658`, `#28272`, and ROC Arcade Spec 2/3 (`#28443`).
- Actionable gate: add an automated Playwright mobile-viewport audit asserting `>= 44×44 px` on primary arcade/chat controls, zero horizontal overflow at `200%` zoom, and `clearAllHeldInputs()` on simulated `pointercancel`/`visibilitychange`.

## 6. Primary Citations & Links

- W3C WAI Understanding Success Criterion 2.5.8: Target Size (Minimum): https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html
- MDN VirtualKeyboard API: https://developer.mozilla.org/en-US/docs/Web/API/VirtualKeyboard_API
- MDN `VirtualKeyboard.overlaysContent`: https://developer.mozilla.org/en-US/docs/Web/API/VirtualKeyboard/overlaysContent
- Calling All Minds — WCAG 2.5.8 Target Size Minimum Guide (April 2026): https://callingallminds.com/resources/wcag/2.5.8-target-size-minimum
