# Pass 6 OpenChamber feature-gap slice: custom sidebar sections and named pins

**Issue:** #10395 (design mill pass 6)

**Observed:** 2026-12-05 03:21 UTC

**Scope:** one read-only comparison of the upstream sidebar-section system and the fork's current project/worktree sidebar. This is distinct from the mobile report (#18832), desktop window-lifecycle report (#19890), and lead-card/identity report (#19982).

## Compared refs

| Repository | Ref | Current commit |
| --- | --- | --- |
| Upstream | `openchamber/openchamber:main` | `6689c0388b2e8763a2092e1c74027c0c95b94eac` |
| Fork | `developing-today-forks/openchamber:main` | `6d9361e798653eb192a351704fcd96d364e26048` |

GitHub compare reports a shared merge base `3f377b1745be8382c86872fcd51a54d100fafefa`, 3,690 upstream-only commits and 42 fork-only commits. A shallow committed-tree path comparison found 201 upstream-only paths and 761 fork-only paths; shared paths can also differ. The following verdicts use only the named sidebar feature group.

## Feature decisions

| Feature | Upstream state and evidence | Fork state and evidence | Verdict |
| --- | --- | --- | --- |
| User-defined filter sections | Current upstream `main` `6689c0388b2e` carries the section system introduced by [`b00733a95c20`](https://github.com/openchamber/openchamber/commit/b00733a95c20ca85104ab4661098a17aa8ab42e1). `packages/ui/src/lib/sidebarSections.ts:21-45` defines filters over work state, pins, kinds, links, projects, folders, activity and text; lines 132-173 validate and normalize stored sections. `packages/ui/src/components/session/sidebar/sections/sectionMembership.ts:90-155` resolves filter membership and whether a section claims work from the default lists. | At fork `main` `6d9361e79865`, `packages/ui/src/lib/sidebarSections.ts` and `packages/ui/src/components/session/sidebar/sections/` are absent. The fork's `packages/ui/src/components/session/sidebar/projects/useSessionGrouping.ts:21-38,214-250` groups by projects/worktrees and pinned session IDs; it has no user-defined filter schema or custom-section membership path. | **Take.** Custom filters create useful work views across session state and metadata. Port as an additive view layer that preserves existing project/worktree grouping and default rows. |
| Section manager, ordering and visibility | Upstream `main` `6689c0388b2e` carries the manager from commit `b00733a95c20`. `packages/ui/src/components/session/sidebar/sections/SidebarSectionsManager.tsx:190-246` offers preset/custom sections and drag ordering; `sectionActions.ts:110-170` saves/edits/deletes sections and creates a pin-list section. | Fork `main` `6d9361e79865` has fixed Chats/Work/Pinned visibility toggles, `sidebarLayout`, and project/worktree sort settings in `packages/ui/src/stores/useSessionDisplayStore.ts:160-187,285-307`. The corresponding sections manager path is absent. | **Take.** A manager supplies the missing user-facing controls while the fork's existing grouping and sorting stay in place. |
| Named pin lists and “Pin to” | Upstream `main` `6689c0388b2e` carries `SidebarPinList` from commit `b00733a95c20`; caps are in `packages/ui/src/lib/sidebarSections.ts:19-49,163-173`, and `packages/ui/src/components/session/sidebar/sections/PinToMenu.tsx:16-59` selects a named list or creates one. `sectionActions.ts:154-171` creates the list and its section. | Fork `main` `6d9361e79865` passes a `pinnedSessionIds: Set<string>` to grouping (`packages/ui/src/components/session/sidebar/projects/useSessionGrouping.ts:21-28`) and exposes a built-in pinned-section toggle (`packages/ui/src/stores/useSessionDisplayStore.ts:160-184`). It has no `pinLists` schema, `PinToMenu`, or `NewPinListDialog`. | **Take.** Named lists give users more than one persistent pin category without changing the fork's existing default pinned state. |
| Project/worktree grouping | Upstream `main` `6689c0388b2e` keeps Projects built in and supports project-grouped custom sections (`packages/ui/src/lib/sidebarSections.ts:5-6,33-43`; `sectionMembership.ts:134-140`). | Fork `main` `6d9361e79865` already sorts and groups projects/worktrees (`packages/ui/src/stores/useSessionDisplayStore.ts:176-187`; `packages/ui/src/components/session/sidebar/projects/useSessionGrouping.ts:214-250`). | **Skip a replacement.** This behavior is already present in the fork; port custom sections around it instead of replacing the fork's grouping model. |

The focused comparison found no conflict with the earlier reports: mobile attention shortcuts remain in #18832; window close/reopen lifecycle remains in #19890; lead appearance, child status, and lead navigation remain in #19982. No other feature group or removed-feature family was adjudicated here.

## Verification and remaining work

The report cites the current upstream and fork `main` commits, the merge base, commit divergence, current tree paths, and the relevant source locations. `git diff --check` is the done-check for this documentation slice. No fork was synced, no source was changed, and no build or test is claimed.

#10395 remains open for the other feature groups, per-feature removed-feature decisions, the eventual fork sync/conflict review, and fork build verification.
