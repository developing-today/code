# Pass 6 OpenChamber inline diff highlighting gap (#10395)

**Snapshot:** 2026-12-06 05:48 UTC  
**Lane:** `code-g`  
**Scope:** one upstream feature: word-level change highlights across unified/split Changes views and chat tool diff surfaces. This is a design acceptance slice, not a fork implementation or another frontier census.

## Compared refs and source oracle

Both `main` heads were resolved through `fleet gh api repos/OWNER/REPO/commits/main`:

- Upstream `openchamber/openchamber`: `39cf77d17420b616cf9fee059589be1653231b8f`.
- Fork `developing-today-forks/openchamber`: `109e00478023cbed1d756bca39c5bf063c2817f8`.

The public GitHub contents API was read at those exact SHAs for all four files below, and the introducing commit's patch was read through `fleet gh api repos/openchamber/openchamber/commits/9ff725e65e50b94d64d76661c9163619ee0f43c7`. The oracle is the committed configuration of the renderers and worker pools, not a runtime screenshot or an inferred ancestry count.

Upstream commit [`9ff725e65e50`](https://github.com/openchamber/openchamber/commit/9ff725e65e50b94d64d76661c9163619ee0f43c7), “feat(diff): highlight in-line changes in every diff view,” changes all three renderer options from `none` to `word-line` and makes both worker styles use the same value. Current source confirms the gap persists at the pinned fork SHA:

| Surface | Upstream source | Fork source | Observed configuration |
| --- | --- | --- | --- |
| Changes diff viewer | [PierreDiffViewer.tsx:247-250](https://github.com/openchamber/openchamber/blob/39cf77d17420b616cf9fee059589be1653231b8f/packages/ui/src/components/views/PierreDiffViewer.tsx#L247-L250) | [PierreDiffViewer.tsx:244-247](https://github.com/developing-today-forks/openchamber/blob/109e00478023cbed1d756bca39c5bf063c2817f8/packages/ui/src/components/views/PierreDiffViewer.tsx#L244-L247) | Upstream renderer requests `word-line`; fork requests `none`. Both retain `maxLineDiffLength: isLargeContent ? 0 : 1000` and large-content highlighting limits. |
| Inline chat tool diff preview | [ToolPartDiffPreview.tsx:117-119](https://github.com/openchamber/openchamber/blob/39cf77d17420b616cf9fee059589be1653231b8f/packages/ui/src/components/chat/message/parts/ToolPartDiffPreview.tsx#L117-L119) | [ToolPartDiffPreview.tsx:117-119](https://github.com/developing-today-forks/openchamber/blob/109e00478023cbed1d756bca39c5bf063c2817f8/packages/ui/src/components/chat/message/parts/ToolPartDiffPreview.tsx#L117-L119) | Upstream requests `word-line`; fork requests `none`; both cap line diff length at 1000. |
| Tool output dialog | [ToolOutputDialog.tsx:465-467](https://github.com/openchamber/openchamber/blob/39cf77d17420b616cf9fee059589be1653231b8f/packages/ui/src/components/chat/message/ToolOutputDialog.tsx#L465-L467) | [ToolOutputDialog.tsx:467-469](https://github.com/developing-today-forks/openchamber/blob/109e00478023cbed1d756bca39c5bf063c2817f8/packages/ui/src/components/chat/message/ToolOutputDialog.tsx#L467-L469) | Upstream requests `word-line`; fork requests `none`; both cap line diff length at 1000. |
| Initial worker setup and theme updates | [DiffWorkerProvider.tsx](https://github.com/openchamber/openchamber/blob/39cf77d17420b616cf9fee059589be1653231b8f/packages/ui/src/contexts/DiffWorkerProvider.tsx#L24-L38) | [DiffWorkerProvider.tsx](https://github.com/developing-today-forks/openchamber/blob/109e00478023cbed1d756bca39c5bf063c2817f8/packages/ui/src/contexts/DiffWorkerProvider.tsx#L24-L45) | Upstream's shared `LINE_DIFF_TYPE = 'word-line'` feeds pool creation (line 94) and theme updates (112). Fork config is unified `none`, split `word-line`, used at creation (107) and theme updates (125). Do not describe split-worker highlighting as wholly absent in the fork. |

## Drew-facing decision: take

**Take consistent inline change highlighting, retaining the fork's safeguards.** A small change inside a long command or code line should be distinguishable without comparing two whole lines mentally, whether Drew reads it in Changes, the conversation preview, or the expanded tool dialog. The fork already requests word-line processing for its split worker; extend the contract consistently rather than introducing a new diff UI or replacing fork-specific worker configuration/types.

The bounded implementation should update the three renderer options plus both worker styles at initialization and theme refresh. Preserve pool sizes/cache budgets, existing layout choices, large-content fallback, and line-length limits. Do not bundle unrelated diff scroll anchoring, sidebar changes, theme packages, or a full upstream merge with this decision.

This is an upstream-only source behavior gap, not a removed-feature restoration. Existing #10395 reports were read for mobile/quota (#18832), window lifecycle (#19890), lead cards/navigation (#19982), sidebar sections (#19994), newer mobile scrolling (#20336), transcript activity removals/correction (#20396/#20399), and theme packages (#20401). None decides inline diff highlighting; transcript activity folding and mobile scroll anchoring are different behaviors. The live `10395 in:body` PR search returned these merged reports/frontier records and no competing open report for this feature. This is bounded overlap checking, not proof that no unrelated issue discusses diffs.

## Objective future implementation acceptance

These checks specify a future implementation; they were **not executed** by this documentation slice.

1. **Configuration oracle:** component tests intercept the diff renderer options in Changes, tool preview, and tool dialog. For both supported layouts, ordinary-sized input requests `lineDiffType: 'word-line'`. Worker tests inspect creation and a subsequent theme change: both unified and split pools receive `word-line` on each path. This catches a renderer-only patch whose worker still disables the feature.
2. **Visible acceptance oracle:** render an ordinary one-line patch changing `const answer = "before";` to `const answer = "after";`. In each of the three surfaces, test unified and split layouts. Added/deleted inline change markers must cover `after`/`before`, not the unchanged `const answer = ` prefix. Assert renderer change-marker ranges or DOM markup, not merely an option string or screenshot color. Capture an isolated browser result for the user-facing surfaces when implementing.
3. **Resource/regression oracle:** retain the existing Changes large-content branch's `maxLineDiffLength` of 0 and highlighting/tokenization limits of 1; retain the ordinary 1000 caps and both chat surfaces' 1000 line-diff caps. Exercise layout/theme switching and confirm the inline highlighting contract survives without changing worker counts/cache budgets. This decision does not require unbounded highlighting for huge files or long lines.

## Verification, limitations, and remaining acceptance

- Completed: public API head resolution, exact-SHA source reads of eight files (four paths in each repository), upstream commit patch review, prior-report overlap review, and documentation/index checks with `git diff --check`.
- No Atlas-derived facts are used for this feature decision. The earlier public-surface history query (`01a249e0-71fb-7311-9a05-8833a636fe18`, shareable disclosure ceiling, personal caller ceiling) returned no results; that absence is not evidence of feature absence.
- Not performed: either fork's source edits, runtime reproduction, tests, builds, ancestry/divergence measurement, pin updates, or an upstream merge. Source options establish configuration drift, not independently observed browser behavior or performance.
- #10395 remains open for other per-feature gaps/removal decisions and current-ref sync/build/pin verification. This report neither invalidates the historical sync/build evidence in OpenCode #3004 and OpenChamber #3182 nor treats those old snapshots as current completion.
