# Pass 6 fork gap slice: OpenChamber desktop window lifecycle

**Issue:** #10395 (design mill pass 6)

**Snapshot:** 2026-12-04T22:30:42Z

**Scope:** a source comparison of one OpenChamber desktop feature group: closing and recreating Electron windows while preserving runtime, drafts, and notification behavior. This is not the full feature-gap or removed-feature inventory, and it does not sync either fork.

## Compared refs

| Repository | Ref | Commit | Commit date |
| --- | --- | --- | --- |
| OpenChamber fork | `developing-today-forks/openchamber:main` | [`15007481829c`](https://github.com/developing-today-forks/openchamber/commit/15007481829c980c1424c35590d90dd92834c094) | 2026-12-04 |
| OpenChamber upstream | `openchamber/openchamber:main` | [`35e8a8f8bd`](https://github.com/openchamber/openchamber/commit/35e8a8f8bdf299463e2af2ad0420e39253d3b707) | 2026-12-04 |

At these fetched refs, the fork has 1,338 fork-only commits and is missing 31 upstream-only commits from the merge base. The focused source checks below compare the two committed trees; the unrelated dirty files in the earlier pass-6 checkout are not used as evidence here.

## Feature decisions

| Feature | Upstream state and evidence | Fork state and evidence | Drew-facing verdict |
| --- | --- | --- | --- |
| Await asynchronous persistence before destroying a backgrounded window | Commits [`d23e968`](https://github.com/openchamber/openchamber/commit/d23e968cd) and [`25ee6f4`](https://github.com/openchamber/openchamber/commit/25ee6f4f90110e6df60bad4b6b80e8dccc11f7c5) add a flush event with `waitUntil` callbacks, await all registered writes (bounded by a timeout), flush storage, then destroy the window. | `packages/electron/main.mjs` dispatches the plain `openchamber:flush-persisted-state` event; it does not provide or await the `waitUntil` completion handshake. | **Take.** Closing to the tray or recreating a window should wait for pending session and composer writes. |
| Reopen on the selected host with current runtime credentials | [`25ee6f4`](https://github.com/openchamber/openchamber/commit/25ee6f4f90110e6df60bad4b6b80e8dccc11f7c5) adds `targetForWindowReopen`, refreshes the selected host's URL and credentials, and discards a removed-host target. | The fork has no `packages/electron/background-window-close.mjs`; this runtime resolution and reopen helper is absent from its Electron tree. | **Take.** A recreated window should follow the current host selection and credentials. |
| Preserve attachment edits across windows | [`25ee6f4`](https://github.com/openchamber/openchamber/commit/25ee6f4f90110e6df60bad4b6b80e8dccc11f7c5) adds `windowAttachmentDrafts.ts` and merges attachment edits in `input-store.ts`. | `packages/ui/src/sync/windowAttachmentDrafts.ts` is absent from fork `main`; the corresponding helper is not present in its input-store source. | **Take.** Window recreation should not drop attachment edits made in a draft. |
| Keep desktop notification subscriptions correctly owned across close, host changes, and reopen | [`894ff8b`](https://github.com/openchamber/openchamber/commit/894ff8b0ddc3ede2d127e545633e4784f255f3f7) and [`25ee6f4`](https://github.com/openchamber/openchamber/commit/25ee6f4f90110e6df60bad4b6b80e8dccc11f7c5) add a reusable background notification stream, host retention, and window-owner cleanup. The commits also cover close/reopen ordering and a moved host's old port ([`301223e`](https://github.com/openchamber/openchamber/commit/301223ea58e928b3e189d3c0214f5b0298e2044f), [`514bd14`](https://github.com/openchamber/openchamber/commit/514bd142216a31fa6bb6a213d333817580a97821)). | The fork has no `packages/electron/background-window-notifications.mjs` or `background-window-close.mjs`; its tree does not contain the upstream close-state and notification helpers or their focused tests. | **Take.** Keep pending native notifications and host-specific routing correct while windows close and reopen. |

The “take” decisions apply to this coherent lifecycle feature group. They do not imply that the upstream implementation can be copied as a patch: the compared trees have a large independent Electron history, so the eventual sync must adapt each behavior against the fork's current `main.mjs` and preserve its fork-only contracts.

## Verification and remaining work

Read-only checks used the fetched fork and upstream `main` refs: commit IDs and ancestry counts, a scoped Electron/UI source diff, and symbol/path checks for the flush, reopen, attachment-draft, and notification helpers. The fork's plain flush dispatch and the upstream `waitUntil` implementation were compared directly. No OpenChamber build or test was run, and no fork or flake file was changed.

Remaining for #10395: continue per-feature review of upstream-only and upstream-removed behavior, record each take/restore/skip verdict, then resolve the fork merge conflicts, run both fork builds, and verify the code-flake pins.
