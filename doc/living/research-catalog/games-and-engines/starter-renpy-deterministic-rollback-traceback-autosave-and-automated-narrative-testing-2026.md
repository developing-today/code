# Starter: Ren'Py Deterministic Rollback, Traceback Auto-Save, and Automated Narrative Testing (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `games-and-engines` (Lane 1, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Deep Dive (`r2`)**: [Ren'Py (`8.4`–`8.6.2`) Deep Dive](./renpy-84-to-862-2025-2026-python-312-web-live2d-automated-testing-traceback-autosave-and-android-16-hardening-2026.md)

## When to Use This Pattern

Use **Ren'Py `8.6.2+`** for branching narrative/visual-novel titles, or borrow its **crash-snapshot serializer**, **scripted playthrough testing**, and **Android 16 lifecycle fixes** when building custom mobile/web game hosts for `roc-arcade-program`.

## Architecture & Mobile Hardening Checklist

1. **Pin Python 3.12 / Ren'Py `8.6.2+`**: Avoid legacy Python 2 / Ren'Py 7 patterns; take advantage of OpenType typography, Unicode 17, and Web Live2D (`8.5+` with Live2D 5.3).
2. **Enable crash-state capture**: Rely on `8.4+`'s automatic save-on-traceback (or replicate it in custom hosts) so bug reports include an exact reproducible state snapshot.
3. **Wire headless playthrough CI**: Add `8.5+` Automated Testing scripts covering critical story branches, screen transitions, and save/load round-trips.
4. **Verify Android 16 host behavior**: Test predictive back-gesture handling (rollback/menu instead of exit), immediate background save without blocking, non-blocking OpenGL context-loss recovery with state-cache reset, and device-store HTTPS TLS.
