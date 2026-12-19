# Super, Launchpad, ID Core, Replay & Fleet Improvement Program (2026-12-19)

Epic reference: [#27657](https://github.com/developing-today/code/issues/27657) · Area routing policy: [#28174](https://github.com/developing-today/code/issues/28174) · Baseline: `e74adeb1`

This document tracks the full improvement program requested on 2026-12-19, grounded in the 44 mobile screenshots captured in Google Drive folder `agy/2026-12-19/` and the live codebase audit across `pkgs/id-explorer/`, `pkgs/id/`, `pkgs/atlas-search/`, `pkgs/id/android/`, and `pkgs/fleet/`.

---

## Preferred Default Settings (Screenshot #44)

Source: `Screenshot_2026-12-19-07-23-44-13_40deb401b9ffe8e1df2f1cc5ba480b12.jpg` (`07:23:44.13`, Super Settings modal in `Hall`):

| Setting Key | UI Label | Preferred Default |
|---|---|---|
| `tapWalk` | Click or tap to walk | `true` (`On`) |
| `cameraZoom` | Camera | `0.8` (`Wide`) |
| `showPad` | Movement pad | `'auto'` (`Auto`) |
| `leftHanded` | Move with | `false` (`Left hand`) |
| `controlSize` | Button size | `'large'` (`Large`) |
| `runMode` | Run | `'edge'` (`Stick edge`) |
| `fullScreen` | Hide browser in games | `true` (`When available`) |

*(Note: when `runMode === 'edge'`, the redundant `>> Run` button must be hidden.)*

---

## Drive Screenshot Audit (`agy/2026-12-19/`, 44 screenshots)

| # | Timestamp | Screen / App | Key Findings | Issue / Wave |
|---|---|---|---|---|
| 1 | 06:36:14 | Super Arcade | Identity mismatch (`OHai` vs `Dusky Pine 5525`); truncated scrolling marquees (`RANK CASTL`); modal framing | #28267, #28271 · W1/W2 |
| 2 | 06:41:27 | Forums `Conversation` | Inverted reply order (`No` 6:41:18 above `Yeah huh` 6:41:09); stuck reply target; redundant `Open thread`; flat nesting; duplicate header | #28273 · W1D |
| 3 | 06:42:21 | Vault | Missing `[[` autocomplete (`[[Tes`); grammar bug (`shared notes workspace, the shared graph workspace`); contradictory sync status; game chrome leaked | #28273 · W1D |
| 4–6 | 06:46:12–06:47:15 | Checklist | Horizontal overflow (`Clos`); misaligned List/Writer form; background scroll bleed; leaked game/CLI chrome; `Local Cache` stuck on `Checking local storage...` | #28272 · W1D |
| 7 | 06:48:35 | Flight Simulator | Clean 60 fps WebGL; bottom `#flight` header clipped; duplicate modal/inner header | #28272 · backlog |
| 8–9 | 06:51:04–06:51:48 | Super Arcade Pitch | Detached `X · Gate` prompt at top-center; truncated marquees (`STEROIDS`); identity mismatch; controls overlap cabinets | #28266, #28267 · W1/W2 |
| 10 | 06:52:23 | Super Backroom Pool | Cue ball pinned behind rack; stubby cue clips cushion; aim guide passes through rack; ball 11 offset; horizontal modal vs vertical world table; Backroom leaks | #28268, #28266 · W1A/W1C |
| 11 | 06:55:23 | Super Backroom Chess seat | No `X · Chess` prompt when seated; north chair wedged against pool rail; Backroom camera leaks; floating wall outlet on floor | #28266, #28268 · W1A/W1C/W2A |
| 12 | 06:55:32 | Super Backroom seat | Bottom Atrium leak; NW wall void; floating outlet on floor; nameplate overlaps chess table; no chess prompt | #28266, #28268 · W1A/W2A |
| 13 | 06:55:50 | Super Computer modal | Caption says "Cream tower" for horizontal desktop; prompt `X · Computer` vs button `X Look`; Backroom leak | #28268, #28266 · W1C |
| 14 | 06:58:26 | Coffee Brew Ratio | Completely blank viewport | #28272 · W1D |
| 15 | 06:58:41 | Race Pace & Split Calc | Completely blank viewport despite active scrollbar; truncated header | #28272 · W1D |
| 16–17 | 07:02:32–07:03:17 | Sokoban ASCII | Right-edge instruction clip; mobile autocapitalizes `D`; unexplained `*` legend; no touch D-pad | #28272 · W1D |
| 18–20 | 07:05:26–07:05:45 | Sokoban Tiles | Board vastly oversized & offset ~40% right; soft keyboard hides input/Send; no touch D-pad | #28272 · W1D |
| 21 | 07:07:23 | Rain Diver | Missing `Reset` touch button on game over; keyboard hints on mobile; cryptic `Next .` | #28272 · W1D |
| 22 | 07:07:49 | Gravity Slalom | Clipped header; heading `0` text vs east dotted trajectory mismatch; dashed ASCII `|` lines | #28272 · W1D |
| 23–29 | 07:09:02–07:09:14 | Super Warehouse | Dark horizontal glitch bar over `0.0`/`0.1` hatches; stuck `Riding` state; invisible avatar; sudden full-width horizontal tube clipping cabinets; stray pole above `MAP` kiosk; crate overlaps `Backgammon`/`Bridge`; unrendered south hallway pop-in; south camera leak; truncated marquees | #28269, #28266 · W2B/W2A |
| 30 | 07:10:39 | Super Hall | North camera leak into Warehouse (`1.0` hatch + cabinets); west void leak; nameplate on north wall | #28266 · W1A/W2A |
| 31–33 | 07:11:07–07:11:23 | Super Den | Detached `Locked`/`X · Sit` pills over leaked Warehouse; north & west leaks; door juts above wall; `Sit` triggers behind couch backrest; D-pad overlaps switch pedestal | #28266, #28267 · W1A/W1B/W2A |
| 34–36 | 07:11:35–07:13:24 | Super Hall | Left void & light leak; NW molding juts past west wall; floating right fireplace; loose soccer ball at north wall; detached `X · Kick`/`X · Sit`; player clips plant/couch | #28266, #28267 · W1A/W1B |
| 37–39 | 07:17:47–07:19:33 | Super Arcade | North leak into Warehouse; left/right void leaks; scrolling marquee chops (`STEROIDS`, `VE COPTER`); nameplate overhangs wall | #28266, #28271 · W1A/W2C |
| 40 | 07:20:22 | Cave Copter | Raw ASCII jammed top-left; keyboard-only copy; bottom buttons crushed under fullscreen toast | #28272 · W1D |
| 41 | 07:20:57 | Comet Rally | Missing `Reset` button on `"Hull cracked. Reset to retry."`; keyboard/label mismatch; wasted vertical space | #28272 · W1D |
| 42 | 07:22:40 | Driftline | Clean reference layout; duplicate outer/inner header & exit buttons (`×` + `Leave`); `13,720 / 2,600` goal ratio | #28272 · W1D |
| 43 | 07:23:28 | Super Hall | East wing peek; missing soccer ball; pitch controls overlap | #28266 · W1A |
| 44 | 07:23:44 | Super Settings | Preferred defaults recorded above; `>> Run` still shown under `Stick edge`; left void/SW room leak; second floating bottom-center fireplace | #28267, #28266 · W1A/W1B |

---

## Program Tracker (Tracks A–E)

| Track | Scope | Issues | Wave / Status | PR |
|---|---|---|---|---|
| **A1** | Super camera hard-clamping, Hotel/Warehouse isolation, floating fireplaces/outlet, NW seam, Reception wall, Backroom trash/chair spacing, chair facing | #28266 (ref #28237) | Wave 1A · `landed` | [#28281](https://github.com/developing-today/code/pull/28281) |
| **A2** | Super defaults (#44), hide `Run` on `Stick edge`, soccer gate jump (`p.jump > 32`), tier-3 sprint/veer/stun, drag-to-follow, customizable gamepad, backrest sit guard | #28267 | Wave 1B · `landed` | [#28279](https://github.com/developing-today/code/pull/28279) |
| **A3** | Backroom Pool rAF animation fix, aim raycast, overworld playback export, Computer caption/trash parity, Chess chair orientation + Flip-to-Checkers + history | #28268 | Wave 1C · `landed` | [#28278](https://github.com/developing-today/code/pull/28278) |
| **A4** | Super `main.mjs`/`world.mjs` wiring: identity fix, Warehouse 2.5D Y-sort occlusion, seated Chess/CRT prompt, gate alarm/flash/lockout/pitch-black reload, auto-close doors/gates, stacked alcohol FX, directional chat channels | #28270, #28267, #28268 | Wave 2A · `landed` | [#28287](https://github.com/developing-today/code/pull/28287) |
| **A5** | Warehouse 2.5D ceiling tubes, closest walk-in return routing, glitch/stuck-ride fix, distinct walk-in/iris intersections, `6.2` labels, 2x grid scale, spread cabinets, crate/stencil overlap, bigger labels + cross-file constant sync | #28269 | Wave 2B · `landed` | [#28284](https://github.com/developing-today/code/pull/28284) |
| **A6** | Playable Bar cards, immutable DAG theme undo/history, Animal-Crossing Plant music editor -> inventory -> Jukebox + Iroh-signed managers group, cabinet GUI/Form/CLI previews & leaderboard/replay drawer | #28271 | Wave 2C · `landed` | [#28283](https://github.com/developing-today/code/pull/28283) |
| **B1** | Blank `Coffee Brew Ratio`/`Race Pace` apps, Sokoban tile scaling/keyboard/touch D-pad, `Rain Diver`/`Comet Rally` Reset button, `Cave Copter`/`Gravity Slalom`/`Driftline`, 23 missing playhouse default sprites, hold-to-move/live-tick/gamepad, Checklist chrome/overflow | #28272 (ref #28037, #28019) | Wave 1D · `landed` | [#28280](https://github.com/developing-today/code/pull/28280) |
| **B2** | `Vault` `[[` autocomplete & grammar bug, `Forums` chronological reply order, inline thread previews, nesting, cycle-safe cross-board anchors | #28273 | Wave 1D · `landed` | [#28280](https://github.com/developing-today/code/pull/28280) |
| **C1** | Streamer mode, multiple nicknames/up-names, editable default avatar/name, per-app true-name visibility, obscured instance creation names (with self-contained `super/places.mjs` offline helpers) | #28274 | Wave 2D · `landed` | [#28285](https://github.com/developing-today/code/pull/28285) |
| **C2** | BM25 `scope=graph` filter (exclude external code/docs), `Pages` `[[` autocomplete & Atlas embeds | #28273 | Wave 2D · `landed` | [#28285](https://github.com/developing-today/code/pull/28285) |
| **D1** | Pure-mocked impure replay transcript verification in `score-verifier.mjs`, versioned validator picker & `refreshCacheMeter` fix in `replay-viewer.mjs` | #28275 | Wave 3A · `landed` | [#28288](https://github.com/developing-today/code/pull/28288) |
| **D2** | Unison-style 3-tier namespace stack (`quote-of-the-day`), `PROSEMIRROR_STEP_CONTRACT.md` sync, relay/DHT/Cloudflare upstream config (quarantine unsigned/invalid by default) | #28275 (ref #28005) | Wave 3B · `landed` (Rust unit tests post-merge CI) | [#28290](https://github.com/developing-today/code/pull/28290) |
| **D3** | Modern Android Launchpad: native `KeyEvent`/`MotionEvent` gamepad bridge, guarded API 33+ predictive back, edge-to-edge/cutout/IME insets (`minSdk = 26`) | #28275, #28041 | Wave 3C · `landed` | [#28289](https://github.com/developing-today/code/pull/28289) |
| **E1** | Fleet delivery workflow-lint cleanup (`fleet-hosted-kv-nonprod.yml` SC2034/SC2155, `id-explorer-deploy.yml` `queue: max`) & 10/10 offline delivery suites verified | #28191, #28192-#28199, #28228 | Wave 3D · `landed` | [#28286](https://github.com/developing-today/code/pull/28286) |

---

## Known External / Pre-Existing Holds & Follow-Ups
- **Hands-blocked**: `#28191` (repo missing `BWS_ACCESS_TOKEN` and `OP_SERVICE_ACCOUNT_TOKEN`).
- **CI-gated Drive PRs**: `#28154` (4 Android `org.json` series, jar absent offline) and `#28159` (23 Roc series, `roc` binary absent offline).
- **Merged prior to Wave 3D**: `#28228` (`fleet-delivery.yml` orchestrator workflow).
- **Follow-ups for full end-to-end depth**:
  - Live device/browser QA across Chrome/Android WebView for Super phone/gamepad/audio/alarm feel and signed Android Launchpad APK verification (`#28041`).
  - Full `id-store` & `id-cli` Rust unit test execution in nightly CI (`#28290` verified `cargo check -p id-store --lib` and `check-rust-module-reach.sh`).
  - Standalone Pool app in `pkgs/id/apps/` and live `/try/graph/api` persistence wire-up for Chess/Checkers/Pool/Songs/Jukebox managers beyond room fixtures.
  - Full production embedded `iroh-relay` server crate wiring inside `id serve` (policy/config landed in `discovery_wiring.rs`).
  - `pkgs/id-explorer/test/player-browser.mjs:702` string update (`and the shared graph workspace`).
  - Live deployment & public smoke check (`#27686`).
