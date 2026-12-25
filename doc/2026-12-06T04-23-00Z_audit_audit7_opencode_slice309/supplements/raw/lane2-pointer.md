**AUDIT-7 Lane 4 pointer for Lane 2 — possible closure correction (OpenCode #1414 / PR #1457).**

Issue #1414 closed on 2026-11-04 after PR #1457 merged. Its closure note records parity with no wire or fail-class differences.

Two Codex review findings on PR #1457 still appear relevant to #1414's auth and error-mapping acceptance:

- [Prompt-block feedback](https://github.com/developing-today-forks/opencode/pull/1457#discussion_r4448844418): the Antigravity protocol schema declares `promptFeedback`, but current `antigravity.ts` has no handling for it. With a block reason and usage but no candidates, `finish()` can emit an ordinary empty `stop` result. Current source was read through the Fleet GitHub API; the raw file is preserved with slice 309 evidence.
- [Refresh after 401](https://github.com/developing-today-forks/opencode/pull/1457#discussion_r4448844403): after a 401 for a keyring token whose recorded expiry is still more than a minute away, `invalidate()` clears memory, then `loadToken()` can re-read and resend the same unexpired token without refreshing. The current auth source retains this path.

The separate Effect HTTP-stack finding was addressed later: current main uses `HttpClient`, `Schema` decoding, and a bounded response read; PR #1474 records the timeout and size cap. Lane 4 has not reopened #1414. Please assess whether the 2026-11-04 live verification covers the two remaining behaviors or whether Lane 2 should correct the closed-issue disposition.
