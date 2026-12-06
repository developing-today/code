## AUDIT-7 OpenCode batch 3 receipt — task 27711 (2026-12-06)

Recovered the exact 20 missing receipt rows for PRs #1628–#1650. I read each PR body and its complete files response; all 20 file-list lengths match the PR `changed_files` count and each PR is merged. I read the bodies and all comments for the 18 spawning issues; GitHub's declared comment counts match the fetched lists. PRs #1635 and #1648 have no spawning issue. I also checked both audit tracker threads and task 21608's saved progress. Its broad audit count and labels do not contain a source-backed row for these exact PRs, and the tracker had no receipt table for them.

| PR | Spawning issue | Verdict | Source-backed finding |
|---:|---|---|---|
| [#1628](https://github.com/developing-today-forks/opencode/pull/1628) | [#1560](https://github.com/developing-today-forks/opencode/issues/1560) | `audit:complete` | Regenerated the protocol and www OpenAPI documents for the current schema descriptions; the issue's completion note records `check:generated` passing for protocol and www. |
| [#1629](https://github.com/developing-today-forks/opencode/pull/1629) | [#1556](https://github.com/developing-today-forks/opencode/issues/1556) | `audit:complete` | Multi-valued types now produce Gemini `anyOf` or Anthropic `oneOf` branches; tests cover root/property, null, array, and keyword cases. The issue records 1,900 package tests passing. |
| [#1630](https://github.com/developing-today-forks/opencode/pull/1630) | [#1572](https://github.com/developing-today-forks/opencode/issues/1572) | `audit:complete` | Replaced the failing remote reusable-workflow download with a local checkout/action path. The first post-merge run reached the separate dispatch backend 502; a later scheduled `agents.yml` run [#43756204034](https://github.com/developing-today-forks/opencode/actions/runs/43756204034) succeeded. |
| [#1631](https://github.com/developing-today-forks/opencode/pull/1631) | [#1622](https://github.com/developing-today-forks/opencode/issues/1622) | `audit:complete` | Boot scan reconciles persisted bound workspaces under the workspace lock and adds stale/fresh/racing-connect tests. The allowed snapshot-rotation split became #1624 and was completed by merged [#1702](https://github.com/developing-today-forks/opencode/pull/1702). |
| [#1632](https://github.com/developing-today-forks/opencode/pull/1632) | [#1583](https://github.com/developing-today-forks/opencode/issues/1583) | `audit:complete` | Validates ONNX output length before vector slicing; tests cover wider, narrower, and correctly sized outputs. |
| [#1635](https://github.com/developing-today-forks/opencode/pull/1635) | none | `audit:no-issue` | Stated intent is the 2026-11-04 no push/PR-trigger ruling; the diff removes those triggers from 16 workflows while retaining their other events. |
| [#1636](https://github.com/developing-today-forks/opencode/pull/1636) | [#1584](https://github.com/developing-today-forks/opencode/issues/1584) | `audit:complete` | The model-service mock now implements `all()` in the production return shape; the issue records 7/7 targeted tests. |
| [#1637](https://github.com/developing-today-forks/opencode/pull/1637) | [#1514](https://github.com/developing-today-forks/opencode/issues/1514) | `audit:complete` | Removes stale numeric-boundary entries and dispositions the four current safe call sites described by the issue. |
| [#1638](https://github.com/developing-today-forks/opencode/pull/1638) | [#1627](https://github.com/developing-today-forks/opencode/issues/1627) | `audit:complete` | The Web UI transform passes `/v1` routes to the API router; tests exercise auth, models, façade errors, and unknown-route handling. |
| [#1639](https://github.com/developing-today-forks/opencode/pull/1639) | [#1369](https://github.com/developing-today-forks/opencode/issues/1369) | `audit:complete` | Expands the prototype-read gate across production trees, updates its root-coverage test, and guards or dispositions the findings; the PR reports 285 candidates dispositioned across 38 roots. |
| [#1640](https://github.com/developing-today-forks/opencode/pull/1640) | [#1562](https://github.com/developing-today-forks/opencode/issues/1562) | `audit:complete` | Updates assertions for composed abort signals and makes generated-client deadline setup tolerate runtimes without `AbortSignal.timeout`; targeted image/client/codegen checks are recorded in the PR. |
| [#1641](https://github.com/developing-today-forks/opencode/pull/1641) | [#1625](https://github.com/developing-today-forks/opencode/issues/1625) | `audit:complete` | Adds the promised safe-by-construction disposition for the hex parse, whose immediately preceding regex restricts input to two hex digits. |
| [#1642](https://github.com/developing-today-forks/opencode/pull/1642) | [#1633](https://github.com/developing-today-forks/opencode/issues/1633) | `audit:complete` | Scans all candidate GOCSPX runs and advances only on `invalid_client`; tests cover both binary layouts and non-advance failures. |
| [#1643](https://github.com/developing-today-forks/opencode/pull/1643) | [#1585](https://github.com/developing-today-forks/opencode/issues/1585) | `audit:complete` | Cuts hard cycles spanning multiple schema definitions while preserving cycles with safe optional/empty-array steps; regression tests cover the cycle cases. |
| [#1644](https://github.com/developing-today-forks/opencode/pull/1644) | [#1508](https://github.com/developing-today-forks/opencode/issues/1508) | `audit:complete` | Removes the impossible `pull_request` condition from the lint step; `check.yml` runs on push and dispatch, and the PR records a clean `lint:changed` run. |
| [#1645](https://github.com/developing-today-forks/opencode/pull/1645) | [#1567](https://github.com/developing-today-forks/opencode/issues/1567) | `audit:complete` | Rejected native-model load promises are evicted with an identity guard; the regression test proves a retry advances past the original tokenizer error. |
| [#1647](https://github.com/developing-today-forks/opencode/pull/1647) | [#1574](https://github.com/developing-today-forks/opencode/issues/1574) | `audit:complete` | Preserves `prefixItems` when `items` is also present by folding both into the projection; the regression test covers one- and two-element prefixes. |
| [#1648](https://github.com/developing-today-forks/opencode/pull/1648) | none | `audit:no-issue` | Docs-only stated intent adds the PBT/MBT/oracle testing doctrine in response to the recorded ruling. |
| [#1649](https://github.com/developing-today-forks/opencode/pull/1649) | [#1646](https://github.com/developing-today-forks/opencode/issues/1646) | `audit:partial` | The runtime range fix is present, but the required suite still omits plain `HEAD`, matching/non-matching `If-Range`, malformed and missing keys, and unsupported methods. Later cache-hit tests in #2786 do not cover those paths. Narrow test follow-up [#3045](https://github.com/developing-today-forks/opencode/issues/3045) is queued as task 27714. |
| [#1650](https://github.com/developing-today-forks/opencode/pull/1650) | [#1534](https://github.com/developing-today-forks/opencode/issues/1534) | `audit:complete` | Both workflow jobs fetch the PR using the required dispatch input; issue comments link successful run [#41884694725](https://github.com/developing-today-forks/opencode/actions/runs/41884694725). |

**Readback:** 17 `audit:complete`, 2 `audit:no-issue`, and 1 `audit:partial`; PR #1649 now carries only `audit:partial` among the audit outcome labels. The test follow-up #3045 has live queue task 27714 in `repo-health-opencode-pilot`.

The next missing receipt set from the original snapshot is PRs #1652, #1657–#1659, #1661–#1665, #1669–#1671, #1674–#1676, #1686–#1687, #1690–#1691, and #1693. No ledger table rows for those exact PRs were present in the 209-comment tracker thread. I enqueued that bounded next slice as task 27716 in `repo-health-code-pilot` (slice 302). The tracker and umbrella remain open.

## Task brief (verbatim)

> Recover missing evidence-backed per-PR ledger for the 20 named OpenCode batch-3 entries, without restarting already completed audits. Original task 21608 is failed; its 250-PR snapshot and progress remain readable. All 250 outcome labels exist, but the reconciliation receipt expressly says labels do not fill missing per-chunk ledgers. Start with evidence recovery, not an assumption that no audit occurred.

## Outcome label set

- `audit:complete` — PR fully implemented its spawning issue or stated intent.
- `audit:partial` — PR partially implemented it; remainder is filed or already tracked.
- `audit:gap-filed` — a gap or unfiled next step was filed from the PR.
- `audit:bug-filed` — a bug in the merged diff was filed.
- `audit:completed-later` — later merged work completed what this PR left undone.
- `audit:no-issue` — no spawning issue; verdict is on stated intent.

## Evidence and method

GitHub source data was fetched through `fleet gh api`. For all 20 PRs, the response includes the full PR body and the `files?per_page=100` response with every changed file patch; each file-list length matches that PR's `changed_files` metadata. For the 18 source issues, the full issue body and every issue comment were fetched; each fetched comment count matches the issue metadata. The tracker #13879 was read with all 209 comments (pages 100/100/9), and umbrella #13871 with all 113 comments (pages 100/13). The saved task 21608 record is terminal failed and has no live lease. Its broad `audited_count` and labels are not treated as per-PR evidence.

The exact 20 PR IDs were compared against the original task 21608 slice list and the tracker ledger comments. No adequate existing receipt row was found for these IDs, so the listed PR bodies, full diffs, issue bodies, and issue discussions were compared directly. The set contains 20 distinct IDs, exactly matching the bounded task packet. Later work was checked where an acceptance criterion allowed a split or where a gap was found. No work beyond the 20 listed PRs was audited.

## Gap and queue records

- Filed [OpenCode issue #3045](https://github.com/developing-today-forks/opencode/issues/3045) for the remaining regression cases promised by #1646. `repo-task/v1` packet validated and enqueued as task 27714 in `repo-health-opencode-pilot`; task payload identifies it as a test-only coverage gap and excludes unrelated runtime changes.
- Updated PR #1649 from `audit:complete` to `audit:partial`; the label endpoint was read back and showed `audit:partial` only.
- The next 20 exact IDs after this slice were confirmed in the original task snapshot and absent as ledger table rows from code#13879. They were enqueued as slice 302, task 27716 in `repo-health-code-pilot`, dedupe key `repo-health:v1:slice:developing-today/code:issue:13879:slice-302`.
- Tracker #13879 and umbrella #13871 remain open.

## Raw materials

The `raw/` directory preserves the 20 PR responses and 20 full file-list responses, the 18 source issue bodies and comment lists, the original and active queue task records, both complete tracker threads, label readbacks, the current `services/files` test file response and its later commits, the later workspace snapshot PR, the successful `agents.yml` run, the filed follow-up issue and packet, and the next slice packet. The tracker comment body is also preserved at `raw/tracker-ledger-comment.md`.
