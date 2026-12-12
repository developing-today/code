# OpenChamber mobile feature gaps

Issue: #10395, pass 6 of design mill #10389. This slice records one mobile
feature group and the mobile-only fork behavior encountered while comparing
the current fork and upstream. It does not claim that the entire pass-6 gap
inventory or upstream sync/build acceptance is complete.

## Compared refs

| Ref                         | Commit                                     | Evidence                                    |
| --------------------------- | ------------------------------------------ | ------------------------------------------- |
| OpenChamber fork `main`     | `8c3b75bc41baf4cf1ce7e0eae451710b77d8debb` | `origin/main` in the fork checkout          |
| OpenChamber upstream `main` | `39cf77d17420b616cf9fee059589be1653231b8f` | `upstream/main` fetched for this comparison |
| Merge base                  | `3f377b1745be8382c86872fcd51a54d100fafefa` | `git merge-base origin/main upstream/main`  |

At this snapshot, upstream has 45 commits not present on the fork. The
comparison is a point-in-time source review; no fork merge or build is claimed.

## Upstream mobile behavior

| Feature                                                         | Upstream evidence                                                                                                                                                                                                                | Fork state                                                                                               | Verdict                                                                                                    |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Keep the transcript stable while a mobile reader scrolls upward | Upstream commit `42e9e8ce8d` adds bottom-edge anchor selection, defers row-build shifts while the reader is moving, and settles the anchor after scrolling. It updates `transcriptAnchor.test.ts` and `rowSizeEstimate.test.ts`. | The fork has the same helper modules, but its versions lack these upstream changes in the compared diff. | **Take.** Merge this delta; it addresses visible transcript jumps and empty starts during touch scrolling. |
| Keep a sent prompt at the top when the iOS keyboard opens       | Upstream commit `10cc4aa8e7` adjusts `keyboardFollowGlide.ts`, `turnAnchor.ts`, `useChatTimelineScroll.ts`, and `mobileKeyboardInsets.ts`; its scroll documentation records the keyboard-follow behavior.                        | The fork has older versions of these files in the compared diff.                                         | **Take.** Merge this delta; it preserves the user's sent prompt as the viewport changes with the keyboard. |

The upstream change descriptions and touched files are the evidence for these
verdicts. This report did not run either upstream test suite or reproduce the
mobile behavior on a device.

## Mobile-only behavior present on the fork

The current file diff also showed mobile UI paths absent from upstream. History
review found these as fork-side behavior, rather than evidence of an upstream
deletion. Keep them in the maintained fork; do not count them as restored
upstream features:

| Feature                              | Fork evidence                                                                                                                                                   | Verdict                                                                                                       |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Integrations catalog on mobile       | Fork commit `ae6cf06417` mounts the integrations page, adds its mobile menu entry, and supports Android back navigation.                                        | **Take (keep existing fork behavior).** It makes the integration catalog reachable on phones.                 |
| Worktree management on mobile        | Fork commit `ae6cf06417` mounts the worktree page in the mobile shell.                                                                                          | **Take (keep existing fork behavior).** It gives mobile users access to the existing project/worktree action. |
| Spaces on mobile                     | Fork commit `ae6cf06417` mounts the spaces page when isolated spaces are enabled.                                                                               | **Take (keep existing fork behavior).** It keeps the feature available across the mobile shell.               |
| Messaging settings on mobile         | Fork `MobileApp.tsx` includes `messaging` in `MOBILE_SETTINGS_PAGES`; no upstream deletion commit for this mobile entry was identified in the compared history. | **Take (keep existing fork behavior).** Retain the settings route on mobile.                                  |
| MCPX secret request prompt on mobile | Fork `MobileApp.tsx` mounts `McpxSecretRequestPrompt`; no upstream deletion commit for this mobile mount was identified in the compared history.                | **Take (keep existing fork behavior).** Retain the prompt needed to answer MCPX secret requests from mobile.  |

## Next slice

This mobile group is recorded. The remaining pass-6 work still needs the other
feature groups and removed-feature decisions, then a clean, conflict-aware
upstream merge and build verification for both forks.
