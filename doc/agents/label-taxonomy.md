# Label taxonomy — canonical home

This file is the canonical repo home of the 2026-10-25 label taxonomy,
landed 2026-11-29 under
[#16865](https://github.com/developing-today/code/issues/16865). Before
this landing the only copy lived outside every repo, in a workspace
goal file (`~/workspace/goals/keep-the-four-repos-healthy/files/label-taxonomy-2026-10-25.md`),
which no agent was pointed at. The text below the horizontal rule is
that document, carried verbatim (title, date, and restoration note
included) so the provenance stays attached to the rules. Corrections
land as edits to this file, recorded in the drift snapshot at the end.

Sibling: [the priority model](priority-model.md) interprets the
`priority/` and `effort/` families for the queue; this document is the
taxonomy it cites. Refs #9199 (the taxonomy mapping is a #9199 input).

---

# Label taxonomy — the four repos (2026-10-25)

Labels are the house language for work state on developing-today/code,
developing-today/opencode, developing-today/openchamber, and dezren39/darwin-nix.
There is no approval gate on labels: if a label would help, create it and use
it. This document records the shared core so the repos stay mutually legible.

*(Restored 2026-10-25 ~23:50 CDT after the workspace-restore loss — reconstructed
from `hidden_files/queue-pilot/label_defs.py`, the live GitHub label sets, and the
day's records. Live counts have since grown by the 9 lifecycle labels added the
same evening.)*

## What exists (as built at the Phase 2 label rollout, 2026-10-25)

- **421 labels total:** code 143, opencode 110, openchamber 80, dezren39/nix 88.
  (354 created in the rollout; the pre-existing 67 untouched — none deleted,
  renamed, or recolored.)
- Later the same day: 9 more per repo (`work/assigned`, `work/self-assigned`,
  `effort/xs|s|m|l`, `queue/blocked`, `meta/enriched`, `meta/protocol-gap`), and the
  `user/` family (`user/owned`, `user/review`, `user/escalated`) per the rename.
- 2026-11-03 (issue #2311, review-loop design #2025 §3): 6 more per repo, the
  `review/` family below — identical name, description and colour on all four repos.

## Shared families (identical name/color on all four repos)

- `kind/` — what the issue IS: bug, ci, docs, enhancement, test, security,
  performance, refactor, infrastructure, question (10).
- `task/` — the queue pilot's packet kinds: triage, small-fix, pr-shepherd,
  ci-investigation.
- `status/` — needs-triage, in-progress, blocked, parked, needs-review,
  waiting-ci, waiting-dependency, stale, duplicate, wontfix (10).
- Safety / hands — `held`, `do-not-merge`, `do-not-auto-edit`, and the `user/`
  family: `user/owned`, `user/review`, `user/escalated`. (Flow: taxonomy rule 4.)
- `work/` — who holds the item: `assigned` (queue worker), `self-assigned`
  (any agent that grabbed it directly). Lifecycle: see the protocol doc.
- `effort/` — expected duration class: xs (<30m), s (<2h), m (<1d), l (multi-day).
  The fleet monitor's stuck detection runs off these.
- `source/` — sweep, pr-diff-review, new-issue-creator, jules, human,
  queue-worker, fleet-monitor.
- `priority/` — critical, high, normal, low.
- `queue/` — queued, claimed, parked, blocked, needs-review (mirrors Supabase
  task state — set by the worker/monitor, never by hand).
- `review/` — the review loop's **transient** verdict family (design #2025 §3):
  accepted, accepted-with-followups, second-pass, rejected, plus the pass counter
  `pass-1`, `pass-2`. A member exists only between a verdict and the artifact's
  terminal state; every member is stripped at that terminal state (protocol §1.1),
  and a `review/*` label surviving issue closure is a monitor finding. Never a
  lifecycle state of its own — `queue/` and `status/` still carry the item's state.
- `meta/` — enriched, protocol-gap, duplicate, epic, good-first-look.
- `roadmap/` — the program each issue belongs to, named for Drew's ratified
  priorities brief (added 2026-11-17, Drew's order to standardize):
  fleet-health, id-program, infra-independence, lab-cluster, openclaw,
  pm-stack, notes (7; color 5319E7 on all four repos). This is the roadmap
  view: filter a repo by one `roadmap/` label to see that program's whole
  board. It complements, never replaces, `app/`/`area/` (what the work
  touches) and `priority/` (how much it matters). Choose the existing value
  when one fits; coin a new `roadmap/` label when a real program has none —
  standardization means the set exists and is used consistently, not that
  the set is closed (Drew, 2026-11-17).
- `area/` — shared technical areas (ci, nix, typescript, packages, apps, …).
- `app/` — per-repo packages/apps (code 63 from pkgs/+apps/, opencode 36,
  openchamber 8, nix 10).

## Rules (house rules, binding on all fleet agents)

1. **Minimum signal:** every issue/PR the fleet files or works gets at least
   one `kind/`, its `source/`, and a lifecycle `status/` (or `queue/`/`work/`
   state) label. PRs that close labelled issues inherit their kind/app labels.
2. **Coin labels freely.** A missing label is a bug in the taxonomy, not a
   reason to skip labelling. New labels use `family/name`, sentence-hyphenated.
   Standing encouragement (Drew, 2026-10-25): each unique app, status, or
   grouping can have a label; leave no doubt that we use labels in this house.
3. **Safety labels are hard stops.** `held`, `user/owned`, `do-not-merge`,
   `do-not-auto-edit` — automation does not touch these beyond reading.
4. **The `user/` flow.** `user/review` means intake, not a stop: anything that
   looks like it needs a human gets `user/review`, and Muse reviews it first
   and handles what it can — "needs a human" means Muse. Only a decision that
   is genuinely Drew's moves the item to `user/escalated`: the label is swapped
   and the item is surfaced to Drew with Muse's read attached (for queue
   items, the task is blocked with reason class `escalated-to-user`).
   `user/owned` remains a true stop: Drew has it.
5. **Labels are state.** The agent lifecycle protocol
   (`agent-lifecycle-protocol-2026-10-25.md`) is binding: its label transitions
   and the standard agent note are required, not decorative. `queue/*` mirrors
   Supabase; `work/*` names the holder; the fleet monitor reconciles them
   hourly and flags gaps.

## Classification philosophy — how much labelling, and where (Drew, 2026-11-17)

The general shape of the work: an org roadmap made of core goals at the
org level. A core goal usually involves one or more projects; each project
has its own granular goals and roadmaps (plural). Designs grow out of
those roadmaps, trigger more designs, and create epics; epics create the
implementation issues that get worked.

That shape is a guide, not a tree — the relationships are many-to-many
and the exceptions are normal, not defects (Drew, 2026-11-17):

- A granular goal or roadmap may have several projects attached; a core
  goal may touch projects that share nothing else.
- A design may cover multiple goals, and the goals it covers may be
  unrelated to each other and share no project at all.
- A granular goal, roadmap, or design may attach DIRECTLY to an org core
  goal — because of its importance, or because it is a unique topic that
  belongs nowhere else.
- An epic may have no design behind it. An epic may have no goal beyond
  keeping the thing running (operations, maintenance), or exist because
  something was worth exploring. Those are complete classifications, not
  missing ones.
- All of these concepts are living, evolving plans; the full shape of an
  advanced one cannot be predicted in advance, and today's links are
  allowed to be revised as the plan clarifies.

The point of classifying at triage is clarity that pays off later:
relationships findable quickly, so the fleet can prioritize better,
organize better, and review retroactively what belonged to what. When an
issue doesn't fit the shape, record the relationship it actually has —
a sensible exception, labelled and linked as it is, beats a forced fit.

Labels and links should mirror that shape without forcing every level
onto every issue:

- **Projects are near-universal.** Almost every issue belongs to some
  project — the `app/` family is the project classification (coin a new
  `app/` label when a project appears; projects can be small,
  semi-independent units and need no org roadmap item of their own).
  Triage leaves every issue with at least one `app/` or `area/` label.
- **Depth is selective, inheritance is real.** Do not push the roadmap
  label down from a design through every epic to every granular issue.
  Attach a label at the level where it is especially relevant — a design
  linked to the epics it drives, a `roadmap/` label on tickets essential
  to that roadmap item — and let a reliable parent-child link carry the
  rest by inheritance. When the link is reliable, restamping is noise;
  when it is not, the label is the link.
- **Designs are first-class.** An issue that IS a design carries
  `kind/design` itself rather than relying only on its parent epic's
  link.
- **Epics scale both ways.** An important, long-standing, or very large
  epic may get its own label or name for the effort; a smaller epic just
  falls under its project — or more than one, since epics can span
  projects and tie back to roadmap items or org core goals where that
  connection is real.
- **Siblings cross-link.** Designs born together, projects directly
  linked to each other: cross-link them in agent notes, or rely on the
  shared parent when the family structure is reliable.
- **One-off labels are welcome.** If a pattern groups issues — a shared
  failure cause, a sweep, a campaign — name the pattern, coin the label,
  and tag every instance, even if the label will never be used again
  after the group closes. Grouping is reason enough.
- **Triage is where this gets fixed.** Checking an issue's links, project,
  and labels — and repairing what's missing or wrong, coining what's
  needed — is part of every triage, not a separate cleanup pass.

## Parent / child linking — the sub-issue standard (Drew, 2026-11-17)

Every epic breakdown is registered as **formal GitHub sub-issues**, not just
listed in the parent's body:

1. The parent carries `meta/epic` and its program's `roadmap/` label.
2. Each child issue is attached to the parent through the GitHub sub-issues
   API (`POST /repos/<owner>/<repo>/issues/<parent>/sub_issues` with the
   child's numeric issue id) at the moment the child is filed — by the same
   agent that files it, in the same pass. A breakdown that exists only as a
   body checklist is a protocol gap (`meta/protocol-gap` on the parent until
   repaired).
3. Children inherit the parent's classification through the sub-issue link
   itself (see Classification philosophy: depth is selective). Stamp the
   parent's `roadmap/` label on a child directly when the child is itself
   essential to that roadmap item, or when the link alone would lose the
   connection. Children's sequencing lives in the queue's dep-blocks
   (`--blocked-by-issue`), which remain the machine-readable dependency
   graph the broker rechecks. Sub-issues are the human-visible tree;
   dep-blocks are the executable one. Both, not either.
4. Cross-repo children cannot be GitHub sub-issues; for those, the parent's
   agent note names each child with its repo link, and each child names its
   parent the same way.
5. Related-but-not-child links (duplicates, supersedes, see-also) stay in
   agent notes plus `status/duplicate` / `meta/duplicate` where they apply —
   they are not sub-issues.

## Backfill (rollout day)

59 labels applied across the 24 open shadow-packet artifacts (labels only, no
content edits). code#698 carries `do-not-auto-edit` + `user/review`; code#732
carries `user/review`. `queue/*` was deliberately skipped at backfill (reserved
for the live flow — the omission was caught and repaired by the fleet monitor's
first reconciliation). Source labels on #704/#257/#774 were left off (filer
unrecorded); #694/#710 got `source/pr-diff-review` by flagged inference.


---

## Live drift snapshot — developing-today/code, 2026-11-29

Per house census practice, drift between this document and the live
label sets is recorded as a snapshot, not silently absorbed. Read from
the GitHub labels API at landing time (2026-11-29, #16865):
**389 labels** on developing-today/code (the 2026-10-25 rollout counted
143 for this repo). The other three repos were not re-counted in this
pass.

Where the live set still matches the taxonomy above:

- `effort/` is exactly xs / s / m / l (4).
- `review/` is the six-member transient family as specified (accepted,
  accepted-with-followups, second-pass, rejected, pass-1, pass-2).
- `roadmap/` is exactly the seven ratified programmes (fleet-health,
  id-program, infra-independence, lab-cluster, notes, openclaw,
  pm-stack).
- `user/` is exactly owned / review / escalated (3).

Where it has drifted (growth under taxonomy rule 2 — coin labels
freely — unless noted):

- `priority/` has **six** live members, not the taxonomy's exact four:
  `priority/medium` and `priority/very-high` exist alongside critical /
  high / normal / low. (The priority model doc routes around this; the
  four-band statement above is the 2026-10-25 record, not today's set.)
- `kind/` grew 10 → 16 (adds chore, debt, design, feature, research,
  tracker).
- `queue/` grew 5 → 6 (adds `queue/in-progress`).
- `work/` grew 2 → 3 (adds `work/in-progress`).
- `status/` grew 10 → 21 slash-spelled members, **plus four colon-spelled
  duplicates** (`status:blocked`, `status:done`, `status:in-review`,
  `status:to-do`) — a spelling drift against the `family/name`
  convention in rule 2.
- `source/` grew 7 → 17; `task/` grew 4 → 8 (including an underscore
  duplicate, `task/small_fix`).
- Families coined after 2026-10-25 and absent from the taxonomy text:
  `app/` (118), `epic/` (33), `primary-parent/` (33), `design/` (15),
  `universe/` (7), `audit:` (7), `mode/` (3), `triage/` (3), and the
  bare labels `held`, `expedite`, `now`, `next-up` among 45 unprefixed
  labels total.
- `meta/` reads 11 live; the taxonomy's `meta/good-first-look` is
  `meta/good-first-task` on the live repo.

Snapshot date: 2026-11-29. Re-verify against the labels API before
quoting any count.
