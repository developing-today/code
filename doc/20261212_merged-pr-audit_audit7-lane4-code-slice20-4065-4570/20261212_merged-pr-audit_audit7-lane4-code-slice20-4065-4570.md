# AUDIT-7 merged-PR audit — code slice 20 (PRs #4065–#4570)

## Brief

AUDIT-7 Lane 4 (MERGED-PR-AUDIT) follow-on. Audit each PR number in this packet one by one: read the full PR body and file patch, identify the spawning issue (especially Closes/Fixes), read the issue and comments, check later merged PRs before filing, apply exactly one Lane 4 outcome label, and post a per-PR ledger on code#13879. Use fleet gh for reads and the documented GitHub App write path; do not reopen issues (Lane 2 owns closure corrections). Do not redo earlier batch audits.

Repository: developing-today/code
Tracking issue: https://github.com/developing-today/code/issues/13879
Checked through: 2026-12-11T23:58:12Z
Exact PR numbers are in payload.slice.pr_numbers (250 IDs).

## Method and evidence

- Audited all 250 exact PR IDs from task 28201. The selected PRs merged between 2026-11-01T23:48:55Z and 2026-11-07T05:52:50Z.
- Read each PR body, all changed-file responses, PR conversation, review records, and inline review comments. No PR exceeded the 100-file response page; issue-comment and inline-review-comment counts matched the PR metadata for every PR.
- Read every linked source issue body and all comments; the issue comment counts matched their fetched pages. Five additional source issues were resolved from PR task-branch references (#2161, #2175, #2459, #2539, #2508).
- Checked later merged work for partial implementations and duplicate fixes, including #4088/#4263, #4143/#10674, #4172/#4221, #4232/#4258, #4338/#8240, and #4447 with the later #806 phase PRs.
- Applied and read back exactly one current `audit:*` label on each of the 250 PRs; zero label writes, readback errors, or mismatches.

## Outcome labels

| Label                   | Count | Meaning                                                   |
| ----------------------- | ----: | --------------------------------------------------------- |
| `audit:complete`        |   233 | PR fully implemented its spawning issue or stated intent. |
| `audit:completed-later` |     5 | A later merged PR completed the remaining acceptance.     |
| `audit:no-issue`        |     8 | No spawning issue; judged on stated intent.               |
| `audit:partial`         |     4 | The PR left a tracked remainder.                          |

## Partial and completed-later findings

- **#4083 — partial:** the tuple-depth cap and decoder tests landed, but the source issue also required an alpha/omega wrapper-error regression. Follow-up #22751 is queued as task 28230; #2121 remains closed.
- **#4366 — partial:** this PR added the `register.json` ingestion slice. Remaining time-gated verification is tracked by open #902 and parked task 13224, ready 2026-12-27.
- **#4438 — partial:** this is Slice A of #787. Later protocol integration landed in #13267; its body states that real supported/unsupported terminal smoke remains. Follow-up #22755 is covered by manual-only task 28232; #787 remains closed.
- **#4451 — partial:** this landed local memory-lancedb Phase 1. The Phase 2 Atlas decision/design moved to #8567 and is now tracked by implementation slices #8622–#8627.
- **Completed later:** #4088 by #4263; #4143 by #10674; #4172 by #4221; #4338 by #8240; and #4447 by #4708/#9806/#9837/#9858.

## Per-PR ledger

|    PR | Spawning issue(s)           | Outcome label           | Finding / follow-up                                                                                                                      |
| ----: | --------------------------- | ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| #4065 | #2084                       | `audit:complete`        | Adds per-stream timeouts, resets stalled streams, and tests that a later stream still succeeds.                                          |
| #4075 | #4064                       | `audit:complete`        | Rejects apps with missing program.source and tests the error and exclusion behavior.                                                     |
| #4077 | #2076                       | `audit:complete`        | Rejects guests without exported memory and tests normal and start-function log cases.                                                    |
| #4078 | #2005                       | `audit:complete`        | Parses ordered-list starts as safe nonnegative decimal integers and tests invalid inputs.                                                |
| #4080 | #2102                       | `audit:complete`        | Bounds language-server RPCs and cascade polling, with timeout regressions.                                                               |
| #4083 | #2121                       | `audit:partial`         | Adds the nesting cap and decoder tests; wrapper-error regressions are tracked in #22751 (task #28230).                                   |
| #4084 | #2112                       | `audit:complete`        | Removes Unicode format controls from display names and chat, with sanitizer coverage.                                                    |
| #4086 | #1279                       | `audit:complete`        | Adds source-backed per-item briefs across requested views and JSON twin; comments confirm review fixes and verification.                 |
| #4087 | #2389                       | `audit:complete`        | Updates the conformance register and records the security row as partial with its tracked dependencies.                                  |
| #4088 | #1069                       | `audit:completed-later` | Lands the trust-gate core; compiler-version and journal-decision remainder later merged in #4263.                                        |
| #4089 | #1275                       | `audit:complete`        | Adds the keyboard-first command palette and attention triage actions described by the issue.                                             |
| #4092 | #1697                       | `audit:complete`        | Rejects negative and overflowing byte sizes with regression coverage.                                                                    |
| #4093 | #2125                       | `audit:complete`        | Rejects negative peer crawl depth at parsing and crawl entry.                                                                            |
| #4095 | #4094                       | `audit:complete`        | Rejects same-host proxy port collisions and tests configuration behavior.                                                                |
| #4096 | #2100                       | `audit:complete`        | Bounds clef-proxy data-path requests and adds timeout tests.                                                                             |
| #4097 | #2142                       | `audit:complete`        | Rejects invalid serve lock PIDs in the liveness check.                                                                                   |
| #4101 | #4100                       | `audit:complete`        | Validates task-list start parsing and covers malformed cases.                                                                            |
| #4104 | #3378                       | `audit:complete`        | Implements the authenticated read-only host view and separate program-install controls.                                                  |
| #4105 | #2161                       | `audit:complete`        | Validates port range and nonempty bind hosts while preserving defaults.                                                                  |
| #4108 | #2157                       | `audit:complete`        | Bounds Codex proxy turns and cleans up child processes on completion or failure.                                                         |
| #4110 | #2178                       | `audit:complete`        | Preflights bulk-download path collisions before writing results.                                                                         |
| #4112 | #4111                       | `audit:complete`        | Updates worker POC fixture paths to the app's new home.                                                                                  |
| #4118 | #2145, #design 2146         | `audit:complete`        | Adds multiple web listeners with shared startup failure handling and configuration coverage.                                             |
| #4126 | #2287                       | `audit:complete`        | Adds the Workers AI neurons/day alert; separate config-prevention work is #2288.                                                         |
| #4129 | #2189                       | `audit:complete`        | Makes bare world verbs ignore trailing arguments as specified.                                                                           |
| #4135 | #2196                       | `audit:complete`        | Normalizes month names and rejects invalid reset dates.                                                                                  |
| #4136 | #2194                       | `audit:complete`        | Rejects impossible charge-candidate dates with regression coverage.                                                                      |
| #4137 | #2234                       | `audit:complete`        | Bounds idle and partial-line client waits while keeping forwarded streams exempt.                                                        |
| #4138 | #2175                       | `audit:complete`        | Bounds HTTP, WebSocket, and CDP waits and preserves failure documents.                                                                   |
| #4142 | #2332                       | `audit:complete`        | Guards invalid provider timestamps before constructing quota entries.                                                                    |
| #4143 | #1766                       | `audit:completed-later` | Adds the registration cap; the remaining API rate-limit leg later merged in #10674.                                                      |
| #4144 | #3243                       | `audit:complete`        | Aligns the test's accessible label with the rendered “Replace all occurrences” label.                                                    |
| #4145 | #4132                       | `audit:complete`        | Rejects duplicate conversion transfer IDs before execution.                                                                              |
| #4146 | #3415                       | `audit:complete`        | Rejects a flag token used as an option value and tests argument parsing.                                                                 |
| #4148 | #2371                       | `audit:complete`        | Caps upstream catalogue TTL and covers overflow behavior.                                                                                |
| #4149 | #2336                       | `audit:complete`        | Treats EPERM as evidence that a pool key PID is alive.                                                                                   |
| #4151 | #2347                       | `audit:complete`        | Quarantines malformed comments/actions records while preserving valid rows and bytes.                                                    |
| #4153 | #4152                       | `audit:complete`        | Prevents stdin auto-detection from capturing put path:name specifications.                                                               |
| #4154 | #3298                       | `audit:complete`        | Adds expand and zoom/pan controls to all /aa charts; comments record deployment and live interaction verification.                       |
| #4156 | #2385                       | `audit:complete`        | Clamps Markdown heading levels before narrowing their type.                                                                              |
| #4157 | #4150                       | `audit:complete`        | Validates saved-view rows on load and quarantines malformed data.                                                                        |
| #4162 | #2187                       | `audit:complete`        | Accepts ASCII whitespace after <img and tests tag boundary cases.                                                                        |
| #4164 | #4161                       | `audit:complete`        | Adds the >file redirect to peek while preserving stated out-of-scope parsing rules.                                                      |
| #4165 | #2288                       | `audit:complete`        | Adds the CI guard against unmarked metered provider selections.                                                                          |
| #4170 | #3724                       | `audit:complete`        | Vendors the password-sync script into the flake alongside service units.                                                                 |
| #4171 | #4120, #2225, #related 2220 | `audit:complete`        | Adds the shared codedb daemon and stdio MCP bridge for the scoped parked work.                                                           |
| #4172 | #1200                       | `audit:completed-later` | Delivers capability matrix/check; the observed-runtime remainder later completed by #4221.                                               |
| #4173 | #2407                       | `audit:complete`        | Cleans settled chain entries in all three named proxies and tests cleanup and same-key ordering.                                         |
| #4174 | #2412                       | `audit:complete`        | Validates DNS section totals and status with regression coverage.                                                                        |
| #4175 | #3448                       | `audit:complete`        | Adds the bounded Cargo target janitor with claim/process checks and auditable removals.                                                  |
| #4177 | #2378                       | `audit:complete`        | Enforces the JSON body cap during reads and tests the limit behavior.                                                                    |
| #4178 | #2396                       | `audit:complete`        | Bounds world timeout CLI values before use.                                                                                              |
| #4179 | #3428                       | `audit:complete`        | Validates burn segment values while preserving separately scoped feed checks.                                                            |
| #4181 | #2418                       | `audit:complete`        | Validates project-pool feed entries structurally.                                                                                        |
| #4182 | #2416                       | `audit:complete`        | Validates quota-current windows before use.                                                                                              |
| #4183 | #2459                       | `audit:complete`        | Fails visibly on project-pool pagination truncation instead of publishing incomplete results.                                            |
| #4184 | #2427                       | `audit:complete`        | Filters malformed attention entries before live deduplication.                                                                           |
| #4186 | #2456                       | `audit:complete`        | Adds retry handling for failed webhook deliveries.                                                                                       |
| #4187 | #2511                       | `audit:complete`        | Rejects degenerate sampling exchanges and tests validation.                                                                              |
| #4189 | #2455                       | `audit:complete`        | Preserves comment ordering and tombstones through projector reconciliation.                                                              |
| #4190 | #2513                       | `audit:complete`        | Restarts ready-for-agent only when installed content changes.                                                                            |
| #4193 | #2466                       | `audit:complete`        | Reserves same-file saves while in flight; comments confirm review fixes before merge.                                                    |
| #4195 | #2450                       | `audit:complete`        | Sanitizes malformed PAYG rows and tests feed handling.                                                                                   |
| #4196 | #2539                       | `audit:complete`        | Sanitizes registry containers and rows for registry and coverage consumers.                                                              |
| #4199 | #4198                       | `audit:complete`        | Rejects query, fragment, and userinfo in CODEDB_DAEMON_URL.                                                                              |
| #4204 | #2097                       | `audit:complete`        | Adds inactivity timeouts while preserving streaming responses and fallback behavior.                                                     |
| #4205 | #3419                       | `audit:complete`        | Strictly validates collect-github-billing CLI arguments within the issue scope.                                                          |
| #4206 | #2322                       | `audit:complete`        | Changes the default log level to the documented warn value.                                                                              |
| #4208 | #2531                       | `audit:complete`        | Validates Jules review items before mapping them into the feed.                                                                          |
| #4209 | #2557                       | `audit:complete`        | Retries transient mcpx daemon failures without retaining the miss cooldown.                                                              |
| #4211 | #3453                       | `audit:complete`        | Documents accepted References scanner limits and per-call authorization boundary.                                                        |
| #4212 | #2543                       | `audit:complete`        | Validates OpenCode v2 session wire containers before mapping.                                                                            |
| #4213 | #3449                       | `audit:complete`        | Adds strict argv parsing for provider-catalog-sync within the packet scope.                                                              |
| #4214 | #2582                       | `audit:complete`        | Drops out-of-range quota percentages at both current-data readers.                                                                       |
| #4215 | #2558                       | `audit:complete`        | Validates the remembered daemon target shape before use.                                                                                 |
| #4217 | #3460                       | `audit:complete`        | Rejects Codex usage percentages outside the finite 0–100 range.                                                                          |
| #4218 | #2571                       | `audit:complete`        | Validates quota percentage ranges in result and file-export readers.                                                                     |
| #4219 | #2600                       | `audit:complete`        | Skips shorthand attribution where explicit refs already determine the source.                                                            |
| #4220 | #3467                       | `audit:complete`        | Rejects non-positive ticker intervals while preserving other duration semantics.                                                         |
| #4221 | #1200                       | `audit:complete`        | Records observed runtime and corrects Pad deployment docs, completing the remaining matrix work.                                         |
| #4223 | #2627                       | `audit:complete`        | Retries boundedly when the initial key read sees a partially written creation-race file.                                                 |
| #4230 | #2508                       | `audit:complete`        | Rejects invalid export timestamps, drops negative metrics, and nulls negative billing values.                                            |
| #4231 | #2660, #design 2668         | `audit:complete`        | Guards post-claim comment and label annotations independently and records each failure.                                                  |
| #4232 | #2645                       | `audit:complete`        | Renames unreachable cap keys and adds coverage; same fix had already merged in #4258.                                                    |
| #4233 | #2822                       | `audit:complete`        | Pins the requested function and rejects malformed or undeclared choices, with regression tests.                                          |
| #4234 | #2633                       | `audit:complete`        | Returns a safe 400 for malformed keys while preserving valid downloads and 404 behavior.                                                 |
| #4236 | #2802                       | `audit:complete`        | Validates snapshot and event frame shapes before state changes and tests malformed-frame recovery.                                       |
| #4242 | #2159                       | `audit:complete`        | Adds the exec deadline and child-kill escalation requested for hung requests.                                                            |
| #4243 | #2828                       | `audit:complete`        | Preserves loose **proto** fields as own properties and tests that prototypes remain unchanged.                                           |
| #4246 | #2826                       | `audit:complete`        | Deduplicates concurrent same-spec resolves with the requested singleflight behavior.                                                     |
| #4252 | #2834                       | `audit:complete`        | Matches the physical KeyT shortcut and covers modifier variants.                                                                         |
| #4254 | #2890                       | `audit:complete`        | Validates restored scope bits and tests invalid and supported values.                                                                    |
| #4255 | #2916                       | `audit:complete`        | Writes group actions only when Wait/Park holds the event, preventing refused actions from persisting.                                    |
| #4260 | #2910                       | `audit:complete`        | Adds the four requested malformed-patch regressions; validated reconstruction was already present.                                       |
| #4261 | #2882                       | `audit:complete`        | Derives replacement status from the schedule map and tests replacement and empty-map cases.                                              |
| #4265 | #2919                       | `audit:complete`        | Rejects prototype member names and uses own-property lookup for special key encodings.                                                   |
| #4267 | #1899                       | `audit:complete`        | Adds a total reply deadline and line bound, addressing trickle and unbounded-line cases.                                                 |
| #4270 | #2197                       | `audit:complete`        | Uses DST-aware Central time conversion and tests seasonal reset behavior.                                                                |
| #4273 | #2982                       | `audit:complete`        | Rejects missing delivery IDs before deduplication or persistence and tests valid-ID behavior.                                            |
| #4278 | #2993                       | `audit:complete`        | Validates typed literals and JSON-number syntax, with invalid-value regressions.                                                         |
| #4279 | #2960                       | `audit:complete`        | Sanitizes restored display names consistently with minting and tests invalid cases.                                                      |
| #4280 | #2944                       | `audit:complete`        | Authenticates announcements, caps discovery, and bounds stale-peer probing as required.                                                  |
| #4283 | #4281                       | `audit:complete`        | Validates quiet-hours time zones while retaining the default for invalid values.                                                         |
| #4285 | #2996                       | `audit:complete`        | Decodes and validates declared defaults through the typed literal path.                                                                  |
| #4289 | #2997                       | `audit:complete`        | Parses comma-grouped counts and amounts and tests grouped and ungrouped inputs.                                                          |
| #4293 | #3034                       | `audit:complete`        | Derives displayed ports from configured probe URLs and preserves defaults.                                                               |
| #4295 | #4286                       | `audit:complete`        | Validates optionId independently when answers are also supplied.                                                                         |
| #4296 | #3056                       | `audit:complete`        | Adds own-key guards to data-controlled lookups and tests prototype-named inputs.                                                         |
| #4297 | #3031                       | `audit:complete`        | Preserves years 0000–0099 using full-year UTC construction and tests those dates.                                                        |
| #4299 | #3681                       | `audit:complete`        | Validates surfaced charge entries before confirmation and tests malformed inputs.                                                        |
| #4306 | #3048                       | `audit:complete`        | Requires normalized token boundaries, preventing the reported merchant-name false positives.                                             |
| #4307 | #3049                       | `audit:complete`        | Uses complete normalized alias tokens for dedupe and tests false and intended matches.                                                   |
| #4313 | #3170                       | `audit:complete`        | Preserves settings permissions and refuses symlink replacement, with both cases tested.                                                  |
| #4314 | #3178                       | `audit:complete`        | Avoids splitting surrogate pairs at the title length boundary.                                                                           |
| #4315 | #3159                       | `audit:complete`        | Rejects invalid explicit namespace identifiers while preserving derived-name behavior.                                                   |
| #4317 | #3182                       | `audit:complete`        | Deduplicates pinned tools on the reactive tools/list surface.                                                                            |
| #4319 | #3180                       | `audit:complete`        | Preserves config mode and refuses symlink writes, matching issue write-safety requirements.                                              |
| #4320 | #3151                       | `audit:complete`        | Preserves and untracks the reported residue and adds a tested future-snapshot guard.                                                     |
| #4321 | #4310                       | `audit:complete`        | Propagates restore cancellation through chains and tests undo-of-undo.                                                                   |
| #4322 | #3186                       | `audit:complete`        | Collects request bytes before UTF-8 decoding across affected proxy handlers.                                                             |
| #4328 | #3209                       | `audit:complete`        | Treats expected server shutdown as clean while preserving genuine serve failures.                                                        |
| #4330 | #3230                       | `audit:complete`        | Reads back Drive metadata and rejects mismatched backup uploads before ledgering them.                                                   |
| #4331 | #3192                       | `audit:complete`        | Rejects non-NFC artifact text as required by the source issue.                                                                           |
| #4332 | #3233                       | `audit:complete`        | Clears failed partial clone destinations and retries them on rerun.                                                                      |
| #4333 | #3224                       | `audit:complete`        | Rejects future and negated charge evidence while retaining later valid evidence.                                                         |
| #4334 | #3257                       | `audit:complete`        | Counts only consecutive failure days and tests same-day and recovery behavior.                                                           |
| #4337 | #3267                       | `audit:complete`        | Rejects whitespace, controls, and slashes in SSH user/host fields.                                                                       |
| #4338 | #2247                       | `audit:completed-later` | Adds budget policy core; later PR #8240 wires the loaded policy into production serving and closes the acceptance gap.                   |
| #4341 | #4336                       | `audit:complete`        | Uses StringDecoder for response streams and tests split multibyte characters.                                                            |
| #4345 | #2814                       | `audit:complete`        | Captures player-signed moves at the actor seam and tests verification/replay against journal order.                                      |
| #4350 | #3009                       | `audit:complete`        | Cleans up failed launch sessions while recording best-effort deletion outcomes.                                                          |
| #4352 | #3261                       | `audit:complete`        | Accepts only positive whole retention seconds and defaults malformed values safely.                                                      |
| #4353 | #3207                       | `audit:complete`        | Requires canonical decimal ports and rejects zero as specified.                                                                          |
| #4355 | #3265                       | `audit:complete`        | Widens only emoji-presentable bases before U+FE0F, matching reported width divergence.                                                   |
| #4356 | #4347                       | `audit:complete`        | Applies state-machine validation during replay and live operations.                                                                      |
| #4357 | —                           | `audit:no-issue`        | Direct configuration order to re-enable the provider; no spawning issue is linked.                                                       |
| #4360 | #3023                       | `audit:complete`        | Applies a named deadline to response reads, preventing hangs and trickle stalls.                                                         |
| #4361 | #3279                       | `audit:complete`        | Uses atomic private JSON writes and wraps corrupt-load errors as requested.                                                              |
| #4362 | #3278                       | `audit:complete`        | Strictly validates installer arguments before file or prompt I/O.                                                                        |
| #4364 | #3285                       | `audit:complete`        | Rejects zero retention before reading or compacting snapshots.                                                                           |
| #4365 | #1214                       | `audit:complete`        | Renders each DNS domain once and derives ON/OFF/unknown summaries from the data.                                                         |
| #4366 | #902                        | `audit:partial`         | Implements register.json ingestion only; time-gated DNS registry remainder stays on #902 (parked task #13224).                           |
| #4367 | #3769                       | `audit:complete`        | Makes the CLI model stub return promptly, addressing the test hang.                                                                      |
| #4368 | #3146                       | `audit:complete`        | Validates friend_remove request shape and IDs before storage or application.                                                             |
| #4378 | #2984                       | `audit:complete`        | Implements the approved temporary Meta co-primary configuration order.                                                                   |
| #4379 | #3297                       | `audit:complete`        | Rejects unknown and malformed sync-models arguments before writes.                                                                       |
| #4382 | #3296                       | `audit:complete`        | Validates every supervisor argument before reading config or starting proxies.                                                           |
| #4383 | —                           | `audit:no-issue`        | Direct configuration adjustment following co-primary change; no spawning issue is linked.                                                |
| #4384 | #3201                       | `audit:complete`        | Synchronizes the registry and prunes dead session programs, with lifecycle tests.                                                        |
| #4385 | #3300                       | `audit:complete`        | Propagates clone-pass failure and records it before writing the dated report.                                                            |
| #4386 | —                           | `audit:no-issue`        | Direct configuration order for Luna routing; no spawning issue is linked.                                                                |
| #4391 | —                           | `audit:no-issue`        | Direct configuration refinement to #4386; no spawning issue is linked.                                                                   |
| #4392 | #3312                       | `audit:complete`        | Adds bounds checks and usage errors for missing option values, matching the source issue.                                                |
| #4393 | #3330                       | `audit:complete`        | Rejects missing or flag-like --dir values before I/O.                                                                                    |
| #4395 | #2856                       | `audit:complete`        | Removes rename/replace-linked archives during hard delete and validates references.                                                      |
| #4396 | #3306                       | `audit:complete`        | Validates raw canonical invite keys/nodes while preserving name decoding.                                                                |
| #4397 | #3331                       | `audit:complete`        | Guards non-dictionary owner/account leaves so malformed events do not poison draining.                                                   |
| #4398 | #3320                       | `audit:complete`        | Includes untracked file contents in affected-test detection and adds parity fixtures.                                                    |
| #4399 | #3340                       | `audit:complete`        | Creates exclusive per-run snapshot directories and tests same-second collisions.                                                         |
| #4402 | #3358                       | `audit:complete`        | Rejects mismatched outer member kind and inner identity tag.                                                                             |
| #4410 | #4259                       | `audit:complete`        | Range-checks window times and tests invalid hour/minute values.                                                                          |
| #4413 | #3693                       | `audit:complete`        | Projects subscription API responses without secret keys while retaining full internal rows.                                              |
| #4415 | —                           | `audit:no-issue`        | Implements a direct CI policy change; no spawning issue is linked.                                                                       |
| #4416 | #3313                       | `audit:complete`        | Counts package-level Go test failures and suppresses skip record on failed runs.                                                         |
| #4418 | #3379                       | `audit:complete`        | Validates the DeepSeek date and falls back to valid section date when needed.                                                            |
| #4419 | #2267                       | `audit:complete`        | Escapes the decoded unknown subject in the not-found HTML response.                                                                      |
| #4422 | #3430                       | `audit:complete`        | Removes trailing commas with a string-aware parser and tests commas inside literals.                                                     |
| #4423 | #3427                       | `audit:complete`        | Enforces quota date/value bounds, with individual-drop and valid-control tests.                                                          |
| #4424 | #3458                       | `audit:complete`        | Rejects nonpositive charge amounts and invalid dates in both gates; tests sanitization and valid rows.                                   |
| #4425 | #4061                       | `audit:complete`        | Missing apps roots now produce a path-bearing discovery error, covered by regression test.                                               |
| #4426 | #3441                       | `audit:complete`        | Uses strict ISO-date validation across AA and DNS gates, including absent AA sections.                                                   |
| #4431 | #2985                       | `audit:complete`        | Restricts string measurements to plain decimals and tests radix, exponent, whitespace, and controls.                                     |
| #4432 | #3187                       | `audit:complete`        | Adds named world-ID bound, content checks, duplicate-endpoint refusal, and parsed-level tests.                                           |
| #4433 | #3111                       | `audit:complete`        | Escapes format characters in the shared renderer while preserving ordinary and JSON output.                                              |
| #4437 | #2847                       | `audit:complete`        | Pauses the client during tunnel selection so buffered request bytes are preserved in order.                                              |
| #4438 | #787                        | `audit:partial`         | Slice A only; real-terminal smoke remains and is tracked by #22755 (manual task #28232); later code landed in #13267.                    |
| #4439 | #4400                       | `audit:complete`        | Aggregates unknown capability/subscription usage in a bounded bucket and preserves known-cap accounting.                                 |
| #4440 | #3365                       | `audit:complete`        | Hardens snapshot-rollup validation and adds regression coverage for accepted shape rules.                                                |
| #4441 | #4139                       | `audit:complete`        | Validates GITHUB_APP_ID as a safe positive decimal and tests rejected/valid values.                                                      |
| #4446 | #3374                       | `audit:complete`        | Refuses duplicate resolved users and groups in [create], with duplicate and control tests.                                               |
| #4447 | #806                        | `audit:completed-later` | Phase 1/5 was followed by merged service/operator/sidecar/resilience phases (#4708, #9806, #9837, #9858); #806 closed after final phase. |
| #4448 | #1201                       | `audit:complete`        | Uses the project map as source of truth and leaves unknown slugs unmapped, as required.                                                  |
| #4449 | #2938                       | `audit:complete`        | Rejects array bodies before upstream calls and tests refusal and object-body behavior.                                                   |
| #4450 | —                           | `audit:no-issue`        | Corrects imports that broke the build after PR #2976; #2976 is unrelated and no source issue is linked.                                  |
| #4451 | #1300                       | `audit:partial`         | Completes local-memory Phase 1; Atlas integration remainder was rehomed to #8567 and slices #8622–#8627.                                 |
| #4452 | #3396                       | `audit:complete`        | Rejects impossible calendar dates in the tier-items gate with regression coverage.                                                       |
| #4453 | #3443                       | `audit:complete`        | Requires a valid positive-integer rollup count and tests invalid and valid controls.                                                     |
| #4456 | #4434                       | `audit:complete`        | Bounds shared Grist API calls and tests stalled-server failure behavior.                                                                 |
| #4458 | #3456                       | `audit:complete`        | Adds documented output contract and Cf stripping; inventory and closing evidence are recorded on tracker.                                |
| #4461 | #3026                       | `audit:complete`        | Delivers launch-time lane binding; tracker comments record the gate and stand-down completion.                                           |
| #4468 | #4226                       | `audit:complete`        | Rejects negative DNS totals and prices while preserving zero and null cases.                                                             |
| #4470 | #2780                       | `audit:complete`        | Surfaces failed and non-token incomplete Responses bodies as errors, with status-specific tests.                                         |
| #4472 | #2307                       | `audit:complete`        | Shares a confined destination helper across REPL and CLI paths and preflights bulk destinations.                                         |
| #4473 | #4133                       | `audit:complete`        | Rejects empty or duplicated transfer legs before recovery can mark intent posted.                                                        |
| #4474 | #3513                       | `audit:complete`        | Requires subscription renewal dates to pass strict ISO validation and tests invalid spellings.                                           |
| #4475 | #3287                       | `audit:complete`        | Strictly parses deployment arguments before subprocess/deploy side effects, with stubbed tests.                                          |
| #4476 | #3509                       | `audit:complete`        | Rejects unknown and malformed collector arguments before collection or file writes.                                                      |
| #4477 | #4454                       | `audit:complete`        | Fixes both reported compile errors in references.rs within the issue's stated scope.                                                     |
| #4478 | #3514                       | `audit:complete`        | Requires positive-integer project references and tests named invalid values.                                                             |
| #4482 | #4291                       | `audit:complete`        | Rejects duplicate answer question IDs at both validation points, with same-value and conflict tests.                                     |
| #4484 | #3714                       | `audit:complete`        | Treats flag-like values as missing arguments while retaining single-hyphen patterns.                                                     |
| #4485 | #3717                       | `audit:complete`        | Applies strict decimal parsing to registry limit and offset, matching issue examples.                                                    |
| #4488 | #4479                       | `audit:complete`        | Removes invalid concurrency combination; issue closed with workflow correction.                                                          |
| #4489 | #1739                       | `audit:complete`        | Implements bounded event store, all three writer sources, filtered page/API surfaces, and tests.                                         |
| #4490 | #3026                       | `audit:complete`        | Adds the handoff-only launch gate and tests/prompt updates; the focused hardening intent is complete.                                    |
| #4493 | #3026                       | `audit:complete`        | Pins the session-create request shape after live-fire evidence; the focused hardening intent is complete.                                |
| #4494 | #3872                       | `audit:complete`        | Replaces both placeholder package URLs without changing unrelated metadata.                                                              |
| #4496 | #3732                       | `audit:complete`        | Allows null/rejected resolution attempts to retry while preserving successful memoization.                                               |
| #4498 | #3736                       | `audit:complete`        | Uses checked sequence arithmetic and tests overflow refusal and the valid boundary.                                                      |
| #4499 | #3897                       | `audit:complete`        | Adds the requested remaining measurement and array-element validation with regression tests.                                             |
| #4500 | #4372                       | `audit:complete`        | Corrects two refusal messages and pins wording without changing behavior.                                                                |
| #4501 | #3890                       | `audit:complete`        | Refuses conflicting REPL peek-mode flags, with cases covered in tests.                                                                   |
| #4504 | #3947                       | `audit:complete`        | Adds future-skew bound for done timestamps while preserving undated and non-done behavior.                                               |
| #4505 | #3961                       | `audit:complete`        | Uses checked epoch advancement and tests overflow and ordinary cases.                                                                    |
| #4506 | #3952                       | `audit:complete`        | Puts quarter and month lanes on one chronological scale without changing quarter-view ordering.                                          |
| #4507 | #3954                       | `audit:complete`        | Shares epic-child done rule across rollups and roadmap drill-down, with regression coverage.                                             |
| #4508 | #3921                       | `audit:complete`        | Sanitizes malformed quota credential/session rows while retaining valid siblings and drop counts.                                        |
| #4511 | #4076                       | `audit:complete`        | Reads journaled step on a fresh worker instance and adds restart-path assertion.                                                         |
| #4512 | #4003                       | `audit:complete`        | Applies supersedes edges only from active attestations, with requested nullified-revocation test.                                        |
| #4513 | #3963                       | `audit:complete`        | Validates embedded post references for existence and same-board scope, with regression tests.                                            |
| #4517 | #4121                       | `audit:complete`        | Rejects unterminated linked chains atomically and covers no-write behavior.                                                              |
| #4520 | #4124                       | `audit:complete`        | Rejects all three same-account leg cases before persisting an intent.                                                                    |
| #4524 | #4428                       | `audit:complete`        | Restores newline-separated mid-line placeholder substitution and tests regression.                                                       |
| #4525 | #4464                       | `audit:complete`        | Prevents stale-base snapshot commits; tracker records reconciliation and soak evidence.                                                  |
| #4526 | #4127                       | `audit:complete`        | Parses and compares exact TigerBeetle version token, with stub-executable cases.                                                         |
| #4527 | #4125                       | `audit:complete`        | Skips unreadable intent entries without deleting them and surfaces bad entries.                                                          |
| #4529 | #4256                       | `audit:complete`        | Drops in-memory guest after failed post-update work and tests retry/restore behavior.                                                    |
| #4534 | —                           | `audit:no-issue`        | One-line duplicate-import compile fix; body says no issue tracks E0252 and #2116 is unrelated.                                           |
| #4537 | #4455                       | `audit:complete`        | Excludes cleared objects from resolution and claimant counts while preserving cleared-reference rendering.                               |
| #4538 | #3766                       | `audit:complete`        | Reuses ref parsing and validates real calendar dates, with config tests.                                                                 |
| #4539 | #4481                       | `audit:complete`        | Fixes invalid workflow concurrency configuration; tracker records resulting successful run.                                              |
| #4540 | #4471                       | `audit:complete`        | Rejects out-of-range journal versions at construction and acceptance for all envelope kinds.                                             |
| #4541 | #4363                       | `audit:complete`        | Source issue completion note confirms receipt-side membership scoping through update_scoped.                                             |
| #4542 | #4041                       | `audit:complete`        | Adds revision size and media type to note-revision listing rows as specified.                                                            |
| #4543 | #3966                       | `audit:complete`        | Redacts quoted and URL credential values while preserving surrounding diagnostic text.                                                   |
| #4547 | #4069                       | `audit:complete`        | Adds canonical tie-break so equal highest versions fold identically across input order.                                                  |
| #4548 | #4060                       | `audit:complete`        | Validates route/socket values and reports duplicate routes or sockets during discovery.                                                  |
| #4550 | #4486                       | `audit:complete`        | Validates replication payload journal header before advancing tracker.                                                                   |
| #4551 | —                           | `audit:no-issue`        | Companion to dezren39/fleet#2; no spawning issue in developing-today/code is linked.                                                     |
| #4552 | #1180                       | `audit:complete`        | Mobile audit follow-up reports measurements across all routes and fixes recorded overflow, hit-target, and anchor issues.                |
| #4554 | #4544                       | `audit:complete`        | Splits tracked defaults from runtime provider maps and updates dependent readers/writers.                                                |
| #4556 | #1930                       | `audit:complete`        | Adds broker-gated handlers and configured-root fallback; prior PRs/comments cover other original mismatches.                             |
| #4558 | #4553                       | `audit:complete`        | Gates unstable inputs on Hydra's completed cached revision and tests lookup/error paths.                                                 |
| #4559 | #4197                       | `audit:complete`        | Rejects unsupported arguments consistently across advertised tools and adds per-tool tests.                                              |
| #4560 | #4163                       | `audit:complete`        | Waits for in-flight clone anchors and tests success, failure fallback, and cycles.                                                       |
| #4564 | #4200                       | `audit:complete`        | Quarantines non-ENOENT read failures and tests recovery after the store is restored.                                                     |
| #4566 | #4522                       | `audit:complete`        | Restores integration-test compilation by adding new field and fixes a stale fixture path.                                                |
| #4567 | #4180                       | `audit:complete`        | Applies future-skew limit to session freshness and tests recent sessions retain capacity.                                                |
| #4568 | #4262                       | `audit:complete`        | Validates PAYG amounts, estimate bounds, and timestamps; comments confirm criteria.                                                      |
| #4570 | #4569                       | `audit:complete`        | Removes unused input and prunes its lock subgraph as required.                                                                           |

## Tracking receipt

Progress comment: https://github.com/developing-today/code/issues/13879#issuecomment-7640016394. The final 250-row ledger and readback are posted at [#13879 comment 7640570260](https://github.com/developing-today/code/issues/13879#issuecomment-7640570260).

The raw supplement archive preserves the PR and issue API responses, review trail, later-PR evidence, label readbacks, task packets, and error manifests. `capture-manifest.json` records the exact PR set, counts, and follow-up task IDs.
