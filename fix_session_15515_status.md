# Fix Session: Issue #15515 - github-backup hosted freshness CI failures

## Session Context
- **Session ID**: ses_e5de81d45feffefgTinaodf0zS (detached)
- **Route**: opencode-route/workhorse
- **Task**: Triage and gather context for new main-branch CI failures
- **Related CI Runs**: 45815434665 (freshness), 45819325919 (hosted publisher)
- **Workflow**: github-backup hosted freshness
- **Status**: Triage complete - findings documented below

## Open Questions / Defaults
- Is run 45819325919's rehost-pack 403 being tracked under the hosted publisher issue (#15000) or another fix track? Default: treat as a distinct publisher/R2 authorization failure, outside the hosted freshness issue's direct defect; report it for routing rather than changing credentials/config without confirmation.
- Is the freshness probe's stale R2 bundle state being handled by the existing R2 freshness alert (#15511)? Default: yes; issue #15511 is the per-repo stale-bundle track, while #15515 is about getting probe/heartbeat mechanics working.

## Progress Log
- [x] Investigate CI run 45815434665 - hosted freshness probe
- [x] Investigate CI run 45819325919 - hosted publisher rehost packs
- [x] Separate workflow mechanics failures from actual freshness/publishing health failures
- [x] Record findings and recommendations

## Evidence / Findings (2026-11-26)

### Run 45815434665 — hosted freshness (main)
- Workflow dispatch at 2026-11-26T11:59:08Z, SHA `74435cda8714bc14fa2a05ede173b382dbc59063`
- Probe, report artifact upload, R2 heartbeat publish, and alert filing all succeeded. Only the final `Verdict gate` failed because the probe returned exit 1.
- Report/alerts show real stale copies, not an R2 credentials/config failure: `r2_bundles` lagged source heads for all four configured repositories, with bundle timestamps from Nov 22. Alert records included #15509-#15512; #15511 for `developing-today/code` remained open and updated later by subsequent probe runs.
- The four stale-bundle alerts are operational freshness gaps, distinct from #15515's original bug (probe token / R2 heartbeat setup). The heartbeat mechanism is now verified working.
- Follow-up observed in issue comments: run 45821844245 and 45822921262 also failed freshness verdict while heartbeat publish succeeded. Latest #15511 report (run 45822921262) shows a bundle at 12:44Z still naming an older head than source.

### Run 45819325919 — hosted publisher (main)
- Workflow dispatch failed only at `Publish verified rehost packs`. Reconstruction, plain mirrors, R2 bundles and earlier workflow steps passed.
- All four repos' rehost pack uploads to `fleet-git-rehost` failed with HTTP 403 Forbidden, despite credentials being present/masked and `REGION=auto`, `NO_CHECK_BUCKET=true` configured.
- This is a separate publisher authorization/bucket-permission issue, not evidence that the #15515 freshness heartbeat fix regressed. The workflow step reports `rclone copyto ... rehost-staging/...pack` denied for each repo.

### Resolution / recommendation
- PR #15540 merged as commit `64259c0dd2a`; `origin/main` workflow includes `GH_TOKEN`, full r2bak config, and provisioned repo secrets. Run 45815434665 demonstrates heartbeat publishing and alert/reporting work.
- Do not mark #15515 complete solely on run 45815434665: its acceptance criteria require the freshness verdict to pass. However, the remaining failure is genuine stale backup data rather than the issue's original mechanical fault; existing per-leg tracking (#15511 and siblings) is the appropriate workstream. Recommend owner/queue reconciliation close or re-scope #15515 against its stated acceptance criteria and link the stale-bundle issues.
- Route run 45819325919 separately to the hosted publisher/rehost R2 permission track; no credential or config modifications made here.

## Next Steps
- Parent session: record this triage on #15515 and associate 45819325919's 403 with the publisher track; preserve #15511 as the code repo's stale R2 bundle follow-up.