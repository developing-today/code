# UX, Mobile Controls & Accessibility

- **Status:** `Active Baseline`
- **Category:** `crosscutting`
- **Tracking Issue(s):** `#27658`, `#28272`, `#28443`, `#27587`, `#27591`
- **Related Entries:** [`roc.md`](../software-tools/roc.md), [`offline-sync-revalidation.md`](offline-sync-revalidation.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Cross-platform usability baseline covering phone portrait/landscape viewports, `>= 44 px` touch targets, simultaneous movement + action + jump + chat controls, `200%` desktop zoom, reduced-motion/reduced-effects modes, streamer mode, and assistive input.

## 2. Architecture / Mechanics / Specification

- Release or focus loss cancels all held inputs to prevent stuck movement.
- Soft-keyboard viewport resizing keeps input fields and Send buttons visible.
- Non-flash / reduced-motion alternatives for weather lightning, alarms, and camera transitions.

## 3. State of the Art & Prior Art

Grounded in WCAG 2.2 AA touch target guidelines, AccessKit (cross-platform accessibility trees for custom canvases/games), and Apple/Android HIG safe-area insets.

## 4. Related Entities for Recursive Discovery

- AccessKit accessibility tree bridges
- ARIA canvas fallback strategies

## Supplemental: Relevance to `developing-today/code`

- Documented in `doc/super/2026-12-19_improvement-program.md` (44-screenshot mobile audit; Screenshot #44 preferred defaults) and `doc/super/phone.md`.
- Open draft PRs: `#27587` (`44px` touch targets), `#27591` (Cave Copter touch thrust), `#27574` (arrow-key browse filter focus).
