# Pass 6 OpenChamber lead cards, identity, and child-status wake

**Issue:** #10395 (design mill pass 6)

**Snapshot:** 2026-12-05T02:23:13Z

**Scope:** compare the current OpenChamber lead feature group. This is one slice of the full feature-gap and removed-feature inventory, not a fork sync or build report.

## Compared refs

| Ref | Commit | Snapshot evidence |
| --- | --- | --- |
| OpenChamber upstream `main` | [`6689c0388b2e`](https://github.com/openchamber/openchamber/commit/6689c0388b2e8763a2092e1c74027c0c95b94eac) | `git ls-remote` returned this SHA for `refs/heads/main`; release v2.9.0, 2026-12-05. |
| Developing-today fork `main` | [`6d9361e79865`](https://github.com/developing-today-forks/openchamber/commit/6d9361e798653eb192a351704fcd96d364e26048) | `git ls-remote` returned this SHA for `refs/heads/main`; 2026-12-05 merge of PR #3177. |

The refs contain 3,690 fork-only commits and 42 upstream-only commits (`git rev-list --left-right --count devtoday/main...upstream/main`). The local fork checkout is on `queue/6454-session-goal-race` with five modified files; I left that working copy and its refs untouched. This review uses the two recorded `main` refs, not the dirty checkout's working tree.

The lead feature group is represented upstream by [25b6a57a81](https://github.com/openchamber/openchamber/commit/25b6a57a815a9498032fd71ec07b0ddeb6dad35e), [8131b8d004](https://github.com/openchamber/openchamber/commit/8131b8d004011a87b6bd7489f3e2ebdde747abda), [495a4ed2b4](https://github.com/openchamber/openchamber/commit/495a4ed2b4ec61a3576771e580e4fc20c80fdb36), [18df52736e](https://github.com/openchamber/openchamber/commit/18df52736e28900e522fdd090c27fb0db24ae362), and the follow-up naming rows “tracks” in [e8b704414e](https://github.com/openchamber/openchamber/commit/e8b704414eb384020f923edc1256ab4913a47306). All five commits are absent from fork `main`.

## Drew-facing verdict

| Feature | Upstream state and path evidence | Fork state at `6d9361e79865` | Verdict |
| --- | --- | --- | --- |
| Per-child work tracks in the lead digest | `packages/ui/src/components/chat/column/LeadDigestRow.tsx` renders question cards and tracks; `LeadTrackRow.tsx` and `leadTracks.ts` derive each row's state from that child session's live status. `packages/web/server/lib/session-lead/actions.ts` accepts tracks and questions. The current lead rules and rationale are in `packages/web/server/lib/session-lead/guidance.ts` and `DOCUMENTATION.md`. | Fork `LeadDigestRow.tsx` has the earlier `needsYou`/`now`/`news`/`suggestions` digest. It has no `LeadTrackRow.tsx`, `leadTracks.ts`, or `LeadQuestionCard.tsx`, and its `session-lead/actions.ts` still accepts `needsYou`/`now`. | **Take.** The child-backed tracks make a lead's summary reflect actual child status while preserving the useful existing digest and reply flow. Port this as a focused follow-up after the fork sync. |
| Status-aware child report wake and check-in rules | Upstream `packages/web/server/lib/session-lead/guidance.ts` distinguishes child `done`, `waiting`, `needs-decision`, and `failed` reports and says which wake the lead. `packages/web/server/lib/session-lead/DOCUMENTATION.md` explains that the server checks on long waits and work that ended without waking the lead. The contract is covered by commit `25b6a57a81`. | Fork `guidance.ts` treats a child's answer as one general wake source; it does not define the status-specific wake set or server check-in behavior. Its `session-lead/DOCUMENTATION.md` likewise describes answers and explicit waits, not child-status check-ins. | **Take.** Status-specific wake rules prevent completed work from sitting idle and distinguish waiting work from work that needs lead action. Preserve `wait.start` for external conditions, as upstream does. |
| Lead face and color | Commit `8131b8d004` adds customizable lead bot symbols and color. Current upstream paths include `packages/ui/src/components/session/LeadAppearance.tsx`, `LeadAvatarIcon.tsx`, `packages/ui/src/lib/leadAvatar.ts`, and `packages/ui/src/sync/lead-avatar-picks.ts`; server validation and persistence are in `packages/web/server/lib/session-lead/actions.ts` and `metadata.ts`. | Those appearance and avatar modules are absent from fork `main`; no equivalent lead avatar selection/persistence path was found there. | **Take.** A stable visual identity helps distinguish a lead among ordinary sessions and worktree rows. |
| Open a worktree's lead from its row and show its face | Commit `495a4ed2b4` updates `packages/ui/src/components/session/sidebar/works/useWorktreeWork.ts` and `WorktreeWorkRow.tsx` to resolve a lead session, use it as the row's open target, and show its avatar. | Fork `main` has no corresponding `useWorktreeWork.ts` lead selection or lead avatar rendering; `LeadAvatarIcon.tsx` is absent. | **Take.** It makes the lead directly reachable from the work that it owns. |
| Resolve nested worktree leads and preserve the tracked-work target | Commit `18df52736e` changes `packages/ui/src/components/session/sidebar/works/workActions.ts`, `useWorktreeWork.ts`, and their tests to find a lead in nested worktree sessions, keep Track's selected target, and expose Lead Appearance from the work row. | The fork's main tree has no `findWorkLead` equivalent or lead appearance action on its worktree rows. | **Take.** Adopt the nested lookup and target-preservation behavior together with worktree lead navigation so tracking work does not unexpectedly open a different target. |

The upstream changes extend a lead digest already present in the fork; this is not a recommendation to replace the fork's lead subsystem wholesale. The concrete gap is the newer track/card model, status-specific wake contract, and the visual/navigation support for lead identity.

## Remaining work and verification

This report records the current feature decisions only. It does not merge upstream, change either fork, or claim a green build. The OpenChamber sync/conflict review, full removed-feature review, remaining gap inventory, and fork build checks remain open on #10395. The local OpenChamber checkout is dirty, so preserve it until its owner cleans or isolates those changes.

Verification was read-only against the recorded `upstream/main` and `devtoday/main` refs: live `git ls-remote` head checks, commit/path checks, `git rev-list --left-right --count`, `git cat-file -e` for the feature files, and comparison of the fork and upstream lead guidance and digest paths. No fork source edits or builds were made.
