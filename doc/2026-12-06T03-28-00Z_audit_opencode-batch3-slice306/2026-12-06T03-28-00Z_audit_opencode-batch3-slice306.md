# AUDIT-7 Lane 4: OpenCode batch 3, slice 306

**Date:** 2026-12-06 UTC
**Lane:** `agent-next-19-local`
**Queue task:** [27720](https://github.com/developing-today/code/issues/13879)
**Tracker:** [code#13879](https://github.com/developing-today/code/issues/13879)
**Umbrella:** [code#13871](https://github.com/developing-today/code/issues/13871)
**Repository audited:** `developing-today-forks/opencode`

## Brief and acceptance (verbatim)

> Recover the exact next 20 source-backed OpenCode batch-3 PR receipts after slice 305 in task21608's original 250-PR snapshot. Compare each PR with its spawning issue, preserve completed receipts, and record the next exact range.

- Ledger contains exactly the 20 slice PRs once each, with spawning issue or no-issue, verdict, and source evidence; any real gap has a deduplicated owning-repo issue and live queue coverage.
- Record the next missing receipt range from task21608's original snapshot, or prove the snapshot is fully reconciled; retain completed batch receipts.

Exact PR set: **1835, 1836, 1837, 1838, 1839, 1840, 1842, 1843, 1844, 1846, 1847, 1850, 1851, 1853, 1854, 1856, 1859, 1860, 1861, 1863**.

## Method and source checks

- At claim check, read code#13879 and umbrella #13871; fetched and count-confirmed their complete comment sets: 214/214 and 113/113. No competing claim covered this exact OpenCode PR set. The live claim by task 27719 covered the preceding, disjoint set #1789–#1833. After the closure pointer was posted, the umbrella count became 114 and the posted comment was read back.
- Read all 20 PR bodies and complete `/files?per_page=100` arrays. For every PR, the API `changed_files` count matched the returned file count and every changed file included a patch.
- Read each spawning issue and all declared comments. Comment counts matched: #1834 (14), #1785 (7), #1768 (7), #1765 (5), #1784 (5), #1824 (6), #1841 (3), #1822 (5), #1825 (19), #1803 (3), #1805 (4), #1848 (2), #1845 (4), #1806 (29), #1809 (4), #1855 (6), #1857 (2), #1849 (6), #1852 (4), and #1800 (8).
- Checked later merged work before recording any completed-later or gap verdict. Relevant later PR bodies and complete patches were checked for #1873, #2098, #2163, #2164, #1896, and #2432. PR #1861's missing live interoperability had no existing open follow-up; search found no open OpenCode issue covering the checks. The sibling renewal task for #1818 is separate and task 12945 is done.
- The pre-existing labels were already present on all 20 rows, but this fresh evidence disagreed on #1835 and #1861. Corrected those two labels and read them back. The other 18 labels match this ledger.

## Per-PR ledger

| PR | Spawning issue | Verdict | Evidence |
|---:|---|---|---|
| [#1835](https://github.com/developing-today-forks/opencode/pull/1835) | [#1834](https://github.com/developing-today-forks/opencode/issues/1834) | `audit:completed-later` | The identity stamp landed, but the Vibe user-agent value was corrected by later #1873 and its transport-level on-wire assertion was added by #2098. Those later changes complete the issue's remaining criteria. |
| [#1836](https://github.com/developing-today-forks/opencode/pull/1836) | [#1785](https://github.com/developing-today-forks/opencode/issues/1785) | `audit:complete` | Derives amount from the clamped percentage; tests cover over-100 and negative inputs. |
| [#1837](https://github.com/developing-today-forks/opencode/pull/1837) | [#1768](https://github.com/developing-today-forks/opencode/issues/1768) | `audit:complete` | Skips unknown buckets, preserves first value on collisions, propagates unknown fractions, and tests all three transforms. |
| [#1838](https://github.com/developing-today-forks/opencode/pull/1838) | [#1765](https://github.com/developing-today-forks/opencode/issues/1765) | `audit:complete` | Trims or rejects whitespace credentials at parse, cached-token, and refresh-response sites with the requested regression tests. |
| [#1839](https://github.com/developing-today-forks/opencode/pull/1839) | [#1784](https://github.com/developing-today-forks/opencode/issues/1784) | `audit:complete` | Passes the abort signal through `legacyContext`; tests verify its type/state and observe interruption. |
| [#1840](https://github.com/developing-today-forks/opencode/pull/1840) | [#1824](https://github.com/developing-today-forks/opencode/issues/1824) | `audit:complete` | Removes family detection from the shared protocol and places gateway defaults in model compatibility/schema while preserving official-provider defaults. |
| [#1842](https://github.com/developing-today-forks/opencode/pull/1842) | [#1841](https://github.com/developing-today-forks/opencode/issues/1841) | `audit:complete` | Documents why the clamped numeric index makes the allowlist-only disposition safe; issue evidence records the gate and tests. |
| [#1843](https://github.com/developing-today-forks/opencode/pull/1843) | [#1822](https://github.com/developing-today-forks/opencode/issues/1822) | `audit:complete` | Implements the requested fix and boundary tests. The test-only remainder #2147 was closed as superseded after #2164 removed the GOCSPX scan. |
| [#1844](https://github.com/developing-today-forks/opencode/pull/1844) | [#1825](https://github.com/developing-today-forks/opencode/issues/1825) | `audit:completed-later` | Completes the missing-binary error-quality slice; the architectural remainder was tracked in #1964 and implemented by #2164. |
| [#1846](https://github.com/developing-today-forks/opencode/pull/1846) | [#1803](https://github.com/developing-today-forks/opencode/issues/1803) | `audit:complete` | Request timeout, socket close/error settlement, cleanup, and regression tests match the issue. The separate connect-handshake follow-up #1895 was handled by #1896. |
| [#1847](https://github.com/developing-today-forks/opencode/pull/1847) | [#1805](https://github.com/developing-today-forks/opencode/issues/1805) | `audit:complete` | Preserves non-USD payload currency in quota labels and tests EUR, USD, and default behavior. |
| [#1850](https://github.com/developing-today-forks/opencode/pull/1850) | [#1848](https://github.com/developing-today-forks/opencode/issues/1848) | `audit:complete` | Non-positive durations publish as unknown; tests cover negative, zero, collision, and positive control. The conditional inventory update was not required by the landed path. |
| [#1851](https://github.com/developing-today-forks/opencode/pull/1851) | [#1845](https://github.com/developing-today-forks/opencode/issues/1845) | `audit:complete` | Shared timestamp conversion, parser-inventory note, parser-level tests, and the #1725 interaction are covered. |
| [#1853](https://github.com/developing-today-forks/opencode/pull/1853) | [#1806](https://github.com/developing-today-forks/opencode/issues/1806) | `audit:completed-later` | The gate change covers its target classes; test omissions were tracked in #2146 and completed by #2163. Later #2432 covers the last-resort retry-timing follow-on. |
| [#1854](https://github.com/developing-today-forks/opencode/pull/1854) | [#1809](https://github.com/developing-today-forks/opencode/issues/1809) | `audit:complete` | Environment and dotenv credentials win the keyring-existence probe; returned metadata contains tier/service only. Tests cover shadowing, keyring states, and secret absence. |
| [#1856](https://github.com/developing-today-forks/opencode/pull/1856) | [#1855](https://github.com/developing-today-forks/opencode/issues/1855) | `audit:complete` | Both portal resets use `toTimestamp`; non-positive values become null, with positive controls and tests. |
| [#1859](https://github.com/developing-today-forks/opencode/pull/1859) | [#1857](https://github.com/developing-today-forks/opencode/issues/1857) | `audit:complete` | Shared normalization nulls non-positive seconds/milliseconds, including zero; tests include positive controls. |
| [#1860](https://github.com/developing-today-forks/opencode/pull/1860) | [#1849](https://github.com/developing-today-forks/opencode/issues/1849) | `audit:complete` | Drops each non-positive window limit while retaining valid siblings and returns null when none survive; matrix and control tests cover the criteria. |
| [#1861](https://github.com/developing-today-forks/opencode/pull/1861) | [#1852](https://github.com/developing-today-forks/opencode/issues/1852) | `audit:partial` | PKCE initiation and atomic persistence landed, but the PR says live interoperability is unverified. The closed issue also required provider→real-CLI, CLI→provider, and no-file/no-binary request checks. New follow-up [#3048](https://github.com/developing-today-forks/opencode/issues/3048) has queue task 27722. The possible closure correction was sent to Lane 2 on [code#13871](https://github.com/developing-today/code/issues/13871#issuecomment-7450710637); #1852 was not reopened. |
| [#1863](https://github.com/developing-today-forks/opencode/pull/1863) | None | `audit:no-issue` | One-line duplicate-import cleanup following #1816; #1816 already implemented issue #1800. The PR has no direct spawning issue. |

### Outcome-label counts

- `audit:complete`: 15
- `audit:completed-later`: 3 (#1835, #1844, #1853)
- `audit:partial`: 1 (#1861)
- `audit:no-issue`: 1 (#1863)
- `audit:gap-filed`: 0; `audit:bug-filed`: 0

The `audit:complete` label on #1835 was replaced with `audit:completed-later`; the `audit:complete` label on #1861 was replaced with `audit:partial`. All 20 final outcome labels were read back. No other label changed.

## Follow-up, pointer, and next range

- Filed [OpenCode issue #3048](https://github.com/developing-today-forks/opencode/issues/3048) for the missing live sign-in checks, then enqueued task **27722** in `repo-health-opencode-pilot` in the same pass. The issue has `status/triaged` and a live queue marker. After an initial claim, `agent-next-22-local` parked 27722 on the exact interactive sign-in action and opened #3049/task 27724 to track that action.
- Posted the closed-issue pointer for Lane 2 on [code#13871](https://github.com/developing-today/code/issues/13871#issuecomment-7450710637). No issue was reopened.
- Posted the full 20-row receipt to [code#13879](https://github.com/developing-today/code/issues/13879#issuecomment-7450815339).
- The next exact 20 numbers after #1863 in task21608's original OpenCode batch-3 snapshot are **1864, 1865, 1869, 1870, 1872, 1873, 1874, 1875, 1878, 1880, 1894, 1896, 1905, 1906, 1908, 1910, 1911, 1914, 1916, 1918**. They are the next packet-order range for the next receipt slice.

## Verification

This was a source audit and tracker update; no software tests were run. The tracker receipt was read back and its row IDs were checked against the exact 20-item packet set; code#13879 remains open at 215 comments. The final outcome labels were read back. The follow-up issue, queue task, and Lane 2 pointer were read back after posting.

## Supplements

`supplements/agent-a/`, `agent-b/`, and `agent-c/` contain the per-PR API objects, complete patches, issue objects/comments, and later-PR evidence. `supplements/tracking/` preserves the tracker, umbrella, task, issue, and label readbacks. `supplements/packets/` contains the exact slice packet and related task source. The original API responses are retained as JSON; the report is not the only record.

---

## 2026-12-06T03:40:40Z Update: report PR opened

The dated record and all supplements are in [code PR #20385](https://github.com/developing-today/code/pull/20385), branch `audit/agent-next-19-local-opencode-batch3-s306-20261206`. PR head: `3bd62212e94630dc78821efc290d5796b99016a0`. It contains the report, README index line, and 140 source JSON files. `git diff --check` passes; no software tests were run for this audit record.

---

## 2026-12-06T03:49:30Z Update: terminal evidence and next slice

- PR #20385 merged at 2026-12-06T03:47:38Z as merge commit `0947b31d93c3ecf60a82d9d891860e43cda1f3d0`.
- The next exact 20-number range is routed as task [27725](https://github.com/developing-today/code/issues/13879), `repo-health-code-pilot`; readback showed it claimed by `repo-worker-code`.
- Disposition readback for code#13879, task 27720, at 03:48:07Z is `merged_verified`, with live successor task 27725 recorded as follow-up. The tracker issue remains open for later slices.
- The separate interop verifier task 27722 is parked on the interactive sign-in action and has follow-up issue #3049/task 27724; its current queue readbacks are in `supplements/tracking/`.
