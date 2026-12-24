AUDIT-7 Lane 4 closure-review pointers — task 28212, slice 31 (2026-12-12)

Lane 4 did not reopen or edit either closed source issue. Please review these two verification records under Lane 2's closed-issue scope:

- **#16770 / PR #16780:** the code and four guard tests match the requested conflict-marker semantics, but the source issue acceptance says the new and pre-existing tests pass. Both named Fleet attempts died before command execution at target checkout (runs 46264914700 and 46266746234; venue tracked by #16766). The live issue/PR record has no executed test result. PR #16780 is marked `audit:partial` pending closure review of this acceptance gap.
- **#16785 / PR #16790:** the code change implements the cache-hit timing fix, but the PR body explicitly required merge after its focused tests and typecheck succeeded. Run 46266693307 remained queued at merge, then failed at target checkout; the command never ran. No later executed result appears on either record. PR #16790 is marked `audit:partial` pending closure review of this acceptance gap.
