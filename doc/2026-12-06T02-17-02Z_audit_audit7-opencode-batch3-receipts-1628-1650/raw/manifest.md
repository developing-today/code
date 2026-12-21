# Raw evidence manifest

Captured from the declared GitHub and Fleet APIs for this 20-PR receipt recovery. All API responses are kept as JSON; raw PR file responses include the full patch returned by GitHub.

- `pr-<number>.json` and `pr-<number>-files.json`: 20 PR bodies/metadata and 20 complete changed-file lists/diffs.
- `issue-<number>.json` and `issue-<number>-comments.json`: all 18 source issue bodies and comment lists, with declared comment counts.
- `pr-<number>-labels-readback.json`: final outcome-label readback for each of the 20 PRs.
- `tracking-issue-13879.json`, `tracking-comments-page*.json`, `umbrella-issue-13871.json`, `umbrella-issue-13871-comments-page*.json`: complete tracker and umbrella comment threads.
- `queue-task-*.json`: original task 21608, triage task 27201, current task 27711, test follow-up task 27714, and next receipt task 27716.
- `later-pr-1702*.json` and `agents-workflow-success-run-43756204034.json`: later completion and external-run checks relevant to this slice.
- `files-index-test-current-main.json` and `files-index-test-later-commits.json`: current test-suite state used to identify the #1649 regression-coverage gap.
- `gap-issue-3045*` and `next-slice-302-packet.json`: the validated and enqueued gap follow-up and next receipt slice.
- `tracker-ledger-comment.md`: exact body posted to code#13879.
