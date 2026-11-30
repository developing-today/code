# Issue census extension — group A records (2026-11-29)

Worker batch: developing-today/hardware-doc#3, developing-today/opencode-auto-continue#7, developing-today/opencode-auto-continue#3, developing-today/cli#1. All GitHub access via `fleet gh` only. No issue closed; no closing keywords used. All four issues were re-verified live at the start of the run and again after edits.

### developing-today/hardware-doc#3 — replicate: format auto-fix workflow (auto-format) from developing-today/code PoC (#2015)

- Verdict: edited
- Live state: OPEN, created 2026-11-15T01:25:23Z, updated 2026-11-15T01:25:23Z (before census). Labels before: []
- Strengths: Well-evidenced replication ask: cites the proven PoC in developing-today/code (parent developing-today/code#2015), links the successful workflow run (2026-11-14) and bot commit, names the census tier decision (developing-today/code#2230, Umbrella-only), lists the invariants to preserve (formatting never gates a merge; a pass is never cancelled mid-commit; success marker prevents loops; bot commits directly to the default branch), and gives an explicit out if the repo has no meaningful formattable sources. Parent: developing-today/code#2015.
- Gaps: No labels at all. Acceptance substance already present under the body's "**Acceptance**" heading (a deliberately misformatted file on the default branch is corrected by the workflow with no human touch and no loop, run/bot commit linked on the issue), so no `## Acceptance criteria` section was appended — it would duplicate existing substance.
- Blockers: none — no concrete wait named in body or comments (there were no comments); the PoC dependency is recorded in the body as already landed and verified.
- Actions: labels created in repo [kind/ci, priority/normal, status/needs-triage, effort/s]; labels added [kind/ci, priority/normal, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended no — already present under "**Acceptance**"; census comment posted yes (https://github.com/developing-today/hardware-doc/issues/3#issuecomment-7263355746). Verified after edit: OPEN, labels exactly [kind/ci, priority/normal, status/needs-triage, effort/s], census comment is the latest comment.

### developing-today/opencode-auto-continue#7 — replicate: format auto-fix workflow (auto-format) from developing-today/code PoC (#2015)

- Verdict: edited
- Live state: OPEN, created 2026-11-15T01:25:21Z, updated 2026-11-15T01:25:21Z (before census). Labels before: []
- Strengths: Same well-evidenced replication ask as developing-today/hardware-doc#3 (identical body, filed per-repo from the same PoC): parent developing-today/code#2015, decision developing-today/code#2230, PoC run and bot commit linked, invariants listed, explicit out if no formattable sources exist. Not a duplicate within this repo — it is the per-repo instance of the same replication set.
- Gaps: No labels at all. Acceptance substance already present under the body's "**Acceptance**" heading, so no `## Acceptance criteria` section was appended — it would duplicate existing substance.
- Blockers: none — no concrete wait named in body or comments (there were no comments); the PoC dependency is recorded in the body as already landed and verified.
- Actions: labels created in repo [kind/ci, kind/bug, priority/normal, priority/high, status/needs-triage, effort/s] (kind/bug and priority/high created for #3 in the same batch); labels added [kind/ci, priority/normal, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended no — already present under "**Acceptance**"; census comment posted yes (https://github.com/developing-today/opencode-auto-continue/issues/7#issuecomment-7263374797). Verified after edit: OPEN, labels exactly [kind/ci, priority/normal, status/needs-triage, effort/s], census comment is the latest comment.

### developing-today/opencode-auto-continue#3 — not work

- Verdict: edited
- Live state: OPEN, created 2026-07-25T14:34:22Z, updated 2026-07-27T16:43:38Z (before census). Labels before: []
- Strengths: The single comment (kiper292, 2026-07-27) names a concrete likely cause and fix direction: a new "Streaming response failed" pattern needs to be handled.
- Gaps: Body is two lines ("Hello / this plugin currently not work with latest opencode + oh-my-openagent. please update") with no version numbers, no reproduction steps, and no error output or logs anywhere — the exact failing versions are unrecorded. No acceptance criteria existed; no labels at all.
- Blockers: none — no concrete wait on a person, decision, external service, or another issue/PR is named in the body or comments.
- Actions: labels created in repo [kind/ci, kind/bug, priority/normal, priority/high, status/needs-triage, effort/s] (kind/ci and priority/normal created for #7 in the same batch); labels added [kind/bug, priority/high, status/needs-triage, effort/s] (priority/high: the plugin's core function is reported broken against the latest opencode + oh-my-openagent); labels removed []; acceptance criteria appended yes — original body preserved verbatim plus a `## Acceptance criteria` section (confirm the failure incl. the "Streaming response failed" case; correct auto-continue after that interruption on latest versions; no regression on previously handled patterns); census comment posted yes (https://github.com/developing-today/opencode-auto-continue/issues/3#issuecomment-7263391908). Verified after edit: OPEN, labels exactly [kind/bug, priority/high, status/needs-triage, effort/s], body tail shows the appended section with the original body intact, census comment is the latest comment.

### developing-today/cli#1 — scoop-nerd-fonts

- Verdict: edited
- Live state: OPEN, created 2024-01-02T20:59:38Z, updated 2024-01-02T20:59:38Z (before census). Labels before: []
- Strengths: The one thing provided is unambiguous: a direct link to the exact upstream bucket the issue is about (matthewjberger/scoop-nerd-fonts).
- Gaps: Body is only that link — no sentence stating what is wanted (add the bucket, mirror it, or take a package from it), no scope, no acceptance criteria, no labels, and no activity since filing on 2024-01-02. Read as a package/bucket add request (the standard reading for a link-only filing in a scoop-related repo); the appended acceptance criteria also cover the out-of-scope case so the ambiguity can be settled on the record.
- Blockers: none — no concrete wait named anywhere (no comments).
- Actions: labels created in repo [kind/enhancement, priority/low, status/needs-triage, effort/s]; labels added [kind/enhancement, priority/low, status/needs-triage, effort/s] (priority/low: stale since 2024-01-02, nice-to-have, no urgency signalled); labels removed []; acceptance criteria appended yes — original body preserved verbatim plus a `## Acceptance criteria` section (bucket added/referenced in this repo's scoop setup; at least one font from it installs successfully via scoop with the result recorded on the issue; or an out-of-scope decision and reason recorded on the issue); census comment posted yes (https://github.com/developing-today/cli/issues/1#issuecomment-7263410058). Verified after edit: OPEN, labels exactly [kind/enhancement, priority/low, status/needs-triage, effort/s], body tail shows the appended section with the original body intact, census comment is the latest comment.

## Group A tally

- developing-today/hardware-doc: audited 1 / edited 1 / verified complete-as-is 0 / closed-since-enumeration 0. Labels created: kind/ci, priority/normal, status/needs-triage, effort/s.
- developing-today/opencode-auto-continue: audited 2 / edited 2 / verified complete-as-is 0 / closed-since-enumeration 0. Labels created: kind/ci, kind/bug, priority/normal, priority/high, status/needs-triage, effort/s.
- developing-today/cli: audited 1 / edited 1 / verified complete-as-is 0 / closed-since-enumeration 0. Labels created: kind/enhancement, priority/low, status/needs-triage, effort/s.
- Total: audited 4 / edited 4 / verified complete-as-is 0 / closed-since-enumeration 0.
- Blockers recorded: none — no issue in this batch names a real blocker.
- Channel notes: `fleet gh` was slow throughout (roughly 20–60s per call, several calls backgrounded past the 120s yield) but never failed; no repo hit the repeated-failure stop rule.
