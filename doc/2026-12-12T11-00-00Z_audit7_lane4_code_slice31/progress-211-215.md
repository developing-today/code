## AUDIT-7 Lane 4 slice 31 progress — task 28212 (packet indices 211–215)

| PR | Source issue | Verdict / label | Evidence and follow-up |
|---:|---|---|---|
| #16803 | #3016 | Completed later / `audit:completed-later` | Replaces Darwin-overlong `t.TempDir()` socket path with `testsupport.SocketDir`. Its exact-head run failed infra before command execution; later blocker work and the #3016 closure record completed the cluster. |
| #16804 | #13833 | Completed later / `audit:completed-later` | Adds release tree stamping and per-machine divergence duration on the edge. Later live verification wrote the cause, observed main-following, and closed #13833; the loud-skip remainder is tracked separately by #14080. |
| #16805 | #13481 | Completed later / `audit:completed-later` | Increases supervisor spawn wait and bounds handshake polls for slow starts. #13481 later closed after all measured blockers had per-package fixes/verdicts; full-suite attempts were cancelled or venue-blocked, and closure records explain the evidence. |
| #16807 | #14987 | Partial / `audit:partial` | Adds row-content drift to `/door-shadow`; the issue remains open for supervised live shadow, cutover, and broker end-state. |
| #16810 | #16808 | Complete / `audit:complete` | Production IndexedDB drafts wiring and tests satisfy all four #16808 criteria; main verification passed 6 tests. Conflict resolution UI and browser conformance are follow-on scope on #14774, not this wiring issue. |
