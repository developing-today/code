# Mobile work accessibility review

This checklist covers the PM Stack mobile work views and the shared MOB-04
render helpers. The target is WCAG 2.2 AA for the covered interactions; this
page does not claim that the whole aggregator is conformant.

## Automated contract

`bun test test/mobile-accessibility.test.ts` checks the shared render helpers,
token contrast, visible keyboard focus, reduced motion, target sizes and this
exception register. The browser contract lives in
`test/browser/mobile-work-view.spec.ts` and is run with the pinned Playwright
harness from MOB-00 (#9467). Run the existing MOB-03/04 contract and the
MOB-04-specific geometry/keyboard contract:

```sh
bunx playwright test --config playwright.config.ts --grep "pmo_mob_03/04"
bunx playwright test --config playwright.config.ts --grep "pmo_mob_04_interaction_geometry_and_keyboard"
```

The dark and light palette pairs checked by the Bun test are:

| Role            | Foreground                   | Background          | Minimum |
| --------------- | ---------------------------- | ------------------- | ------: |
| Body text       | `--text`                     | `--bg`, `--surface` |   4.5:1 |
| Muted text      | `--text-muted`               | `--bg`, `--surface` |   4.5:1 |
| Links           | `--link`                     | `--bg`, `--surface` |   4.5:1 |
| Focus indicator | `--focus`                    | `--bg`, `--surface` |     3:1 |
| Control border  | `--border`                   | `--bg`              |     3:1 |
| Status text     | `--ok`, `--warn`, `--danger` | `--bg`              |   4.5:1 |

The shared control border token is intentionally stronger than the older
decorative card/divider border so a control edge remains perceivable in both
themes. Existing page text, link and status colors retain their established
palette values.

The primary action target is at least 44 by 44 CSS px. Other shared controls
are at least 24 by 24 CSS px; the existing 40 px chip and navigation floors
remain in place. CSS geometry is measured at 360, 640, 768 and 1280 CSS px.
The 640 px case represents a 720 px browser window at 200% zoom.

## Exception register

The shared controls have no target-size exceptions. One class is reserved for
inline sentence links, which qualify for WCAG 2.5.8 only while their meaning
and operation remain clear in the surrounding sentence; they are never the
sole control for an action.

| Selector          | Criterion                   | Reason                                                                                                        | Accepted by              |
| ----------------- | --------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------ |
| `.ui-inline-link` | WCAG 2.5.8 inline exception | The link is part of a sentence and adjacent words provide its context; it is not a standalone action control. | MOB-04 design record, D2 |

If a future view needs another target-size exception, record its selector,
criterion, reason and accepting reviewer here, then add a test proving the
selector still exists.

## Manual review checklist

The checks below are release checks and are not represented as run by this PR.
Record the date, device/browser version, reviewer and outcome when completing
them.

- [ ] VoiceOver on iOS: navigate the work list, open an item, operate the
      filter, open and cancel a confirmation dialog, and hear the result stages.
- [ ] TalkBack on Android: repeat the same flow and verify names, roles, states
      and focus order.
- [ ] Browser zoom at 200%: use a 720 CSS px window (360 CSS px layout width),
      navigate list and detail, and verify no horizontal page scroll.
- [ ] Keyboard only: the skip link is first, focus remains visible, dialog
      focus is contained while open, Escape cancels, and focus returns to the
      trigger.
- [ ] Reduced motion: enable the operating-system preference and verify no
      interaction depends on animation or smooth scrolling.

Any exception must name the view and selector, criterion, reason and accepting
reviewer. Do not describe an unchecked manual item as a completed accessibility
review or a production rollout.
