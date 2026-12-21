# Pass 6 fork gap snapshot: mobile features and quota removal

**Issue:** #10395 (design mill pass 6)

**Snapshot:** 2026-12-03T05:51:42Z

**Scope:** one read-only slice of the mobile feature-gap and removed-feature review. This is not a full fork sync or the complete gap inventory.

## Current fork state

| Fork        | Supported upstream | Fork main    | Upstream     | Fork-only / upstream-only commits | Working copy                                                 |
| ----------- | ------------------ | ------------ | ------------ | --------------------------------: | ------------------------------------------------------------ |
| OpenCode    | `upstream/v2`      | `062e66928a` | `4617210822` |                          7780 / 0 | Dirty: untracked `packages/posts/` and `services/`           |
| OpenChamber | `upstream/main`    | `d17042ade7` | `dec09c332b` |                        3660 / 741 | Dirty: five modified files on `queue/6454-session-goal-race` |

The read-only `check-forks.sh` helper compares OpenCode to upstream `dev`; the sync procedure says the fork tracks `v2`, so this snapshot uses `v2`. No upstream-only `v2` commits remain. Do not merge OpenCode `dev` into the fork.

OpenChamber has a substantial upstream delta: 72 paths differ under `packages/mobile` (2,460 insertions and 132 deletions relative to upstream), and 55 paths were deleted by upstream since the merge base. The local OpenChamber changes are in:

- `packages/ui/src/lib/sessionGoalActions.test.ts`
- `packages/ui/src/lib/sessionGoalActions.ts`
- `packages/ui/src/sync/session-ui-store.test.js`
- `packages/web/server/lib/session-goal/DOCUMENTATION.md`
- `packages/web/server/lib/session-goal/routes.js`

The code-flake checkout found by the read-only helper is `/home/user/code`; it is also dirty (`.opencode/cli.json` and `.opencode/cli.json.backup`). Its OpenCode pin matches fork `main`; its OpenChamber pin is `f5b797e4aa`, behind fork `main` at `d17042ade7`. No merge, build, test, or pin update was performed because the fork and flake working copies are dirty.

## Selected OpenChamber mobile gaps

The fork already contains the iOS “New OpenChamber Session” shortcut and Android `NewSessionTileService`. Those are shared with upstream and are not gaps. The following upstream mobile changes are absent from fork `main`:

| Feature                                                                   | Upstream evidence                                                                                                                                                                            | Fork evidence                                                                                                        | Verdict                                                                              |
| ------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| iOS share extension for sharing text, links, and files into a new session | Commit `e44064ddf0efe2f386e9e3d943dd9da8402a6e6e` adds `OpenChamberShare/ShareViewController.swift`, `ShareInbox.swift`, and related strings and tests.                                      | The share-extension paths are absent from fork `main`.                                                               | **Take.** It directly improves the mobile workflow identified in the pass-6 request. |
| Android dictate shortcut                                                  | Commit `3973435c78b8e682bd422b917b0d86259c651fd8` adds `DictateShortcut.java` and its launcher-shortcut resources/tests.                                                                     | `DictateShortcut.java` and `packages/mobile/android/app/src/main/res/xml/shortcuts.xml` are absent from fork `main`. | **Take.** It adds a one-tap voice-input path to the mobile client.                   |
| Android “Waiting on me” shortcut                                          | Commit `338c0ace9ac60bc62ef4cccde7f9a2f1d1b477fd` adds the filtered-session launcher action.                                                                                                 | The fork has the New Session tile but not the upstream `shortcuts.xml` resource or this action.                      | **Take.** It gives mobile users direct access to sessions that need their response.  |
| Clear phone banners after opening a session                               | Android commit `3c359291fbfd0f02376bfb96fba158bac75ec32b`; iOS commit `0ed221a04f6448cc236479b40e24a94dbe9c6756`. Upstream adds `PushBannersPlugin`, `SeenBanners`, and `PushBanners.swift`. | These banner-tracking paths are absent from fork `main`.                                                             | **Take.** It prevents opened-session notifications from remaining stale.             |

This is a selected mobile slice, not the full OpenChamber feature-gap list. The OpenCode row is currently “no upstream `v2` delta”; feature differences on upstream `dev` are out of this fork’s supported sync line.

## Removed feature reviewed

**Consumer Google/Antigravity quota integrations — skip restoring.** Upstream commit `d09cb7c9b77cec202d2b98d989c3a3e2ef678809` removed the Google and Antigravity quota providers, their UI and tests, and the Android widget logo. Fork `main` still contains `packages/web/server/lib/quota/providers/google/api.ts` and `packages/web/server/lib/quota/providers/antigravity/api.ts`.

The removed path queried `cloudcode-pa.googleapis.com/v1internal` using the Antigravity OAuth client. Google’s current [Antigravity Terms of Service, section 6](https://www.antigravity.google/terms) prohibit using Antigravity-provided credentials in third-party software outside the official runtime. Google’s [Gemini Code Assist security documentation](https://docs.cloud.google.com/gemini/docs/codeassist/security-privacy-compliance) says the Gemini for Google Cloud API is developed for Google-provided clients. The fork’s consumer OAuth/internal-endpoint path should stay removed when the upstream changes are reconciled; supported enterprise/API-key flows require a separate review.

This decision covers that provider family only. The 55 upstream-deleted paths include other areas; their feature-level dispositions remain open. OpenCode has no upstream-`v2`-only commits at this snapshot, so this slice has no OpenCode removed-feature verdict to record.

## Verification and remaining work

Read-only checks used the fetched `devtoday/main`, `upstream/main`, and `upstream/v2` refs: `git rev-list --left-right --count`, `git diff --stat` for `packages/mobile`, `git diff --diff-filter=D` from the OpenChamber merge base, and `git cat-file -e` for the cited paths. The current official terms were checked directly.

The fork sync and fork builds remain unverified. After the working copies are clean, merge OpenChamber upstream `main` into fork `main`, resolve conflicts per file, run its package suites and typechecks, then verify the updated flake pin. Continue the remaining feature-gap and removed-feature review per feature before closing #10395.
