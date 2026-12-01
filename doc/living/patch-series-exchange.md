---
created: 2026-12-01
last-modified: 2026-12-01
revision: 2
---

# Patch-series exchange

How patch series move between an authoring seat that cannot push to this
repo directly and the landing side that can. A patch series is a numbered
stack of `git format-patch` files published to a shared folder (Google
Drive, in the first run). This document is the two-way contract: what the
authoring side owes, what the landing side does, and how the two stay in
sync. Every rule below is grounded in the first exchange, run
2026-11-30 – 2026-12-01 and summarised under *Evidence*.

## The one hard rule

**A published patch is immutable.** Once a series is published, no patch
file in it is ever edited — by either side. A fix ships as a new series
version. The landing side never hand-edits a patch and never rewrites an
authored commit; drift is absorbed in a merge commit (below), never
inside their commits.

## Their side (authoring)

1. **Base every series on current `main`, and state the base.** Each
   series ships with a manifest (in the folder, and ideally as the last
   patch) stating: the base commit SHA, a set-level PR title and
   description, and the issue number each patch serves. Series A did
   this and its base was usable immediately; Series B shipped no
   manifest and its base had to be reverse-engineered from preimage
   blobs — hours of archaeology that a one-line manifest entry prevents.
2. **Rebase before publishing; regenerate instead of letting it rot.**
   Rebasing your own branch is fine — encouraged — *before* publication.
   Series B was rebased and renumbered repeatedly while it grew (four
   upload generations in ~28 hours) and its final base sat ~14 hours
   behind `main`. Series A sat on one base for ~24 hours while `main`
   moved 1,489 commits; it survived only because its changes were mostly
   new files. A series that will live longer than a day gets rebased
   onto current `main` at least daily, and once more immediately before
   publishing.
3. **One series per folder; mark superseded generations.** Series B's
   folder held four generations at once, forcing the landing side to
   pick the canonical one by upload timestamp. When a new generation
   replaces an old one, delete the old generation or mark it
   `superseded` in the manifest. Loose duplicate patches published
   alongside a series (the two stray 0001s in the first run were
   byte-identical diffs of Series A patches 0001/0002) create landing
   ambiguity and are never landed.
4. **Name the target repo when it is not this one.** The
   `feat-lane-operating-rules` set did this correctly: its README stated
   repository `developing-today/fleet`, branch, and base SHA — and was
   therefore routed to the fleet repo instead of being mislanded here.

## Our side (landing): merge-up

1. Branch from the series' base (manifest-stated, or the closest `main`
   commit the patches apply onto cleanly) and `git am` the **full**
   series in numeric order, untouched — every commit lands
   byte-identical, authorship preserved.
2. Merge current `origin/main` **into** that branch. Resolve all
   conflicts in that single merge commit only. A resolution may absorb
   context drift (moved context, formatting passes, parallel edits to
   generated snapshot documents); it may not change the series' intent.
3. Open one PR per series. The body states: the base and how it was
   identified, that the PR contains a merge-up commit, every conflicted
   file and how each was resolved, every commit subject, and the issue
   references the patches carry (`Closes #N` only where a patch
   verifiably completes the issue).
4. **Prefix + send-back is the fallback, not the default** — used only
   when the base cannot be identified at all, or a conflict is
   structural (the same files rewritten on both sides so a resolution
   would effectively rewrite their work). Then: land the clean prefix,
   and file one issue telling their side exactly what to change —
   normally: rebase onto current `main` and re-issue the series as a
   new version. Neither series in the first run needed this path.

## The ongoing sync

- **Freshness mechanism: rebase on their side, merge-up on ours.** The
  published artifact is a linear patch stack, so the authoring branch
  must stay linear — merging `main` into it would make the emitted
  patches' base ambiguous. They rebase; we merge. Series B's habit
  (frequent pre-publication rebases) kept its landing to one merge-up
  with no structural conflicts; Series A's no-rebase habit is the
  failure mode this split exists to absorb.
- **Cadence:** rebase at least daily while a series is being authored,
  and again immediately before publishing. If upstream moves
  mid-publication, the series is regenerated as a new version — never
  patched in place.
- **When both sides touch the same files:** git mechanics cannot fix
  two seats doing the same work. All seven of Series B's merge
  conflicts were book chapters and census documents that upstream lanes
  were producing *in parallel* under the same programme (two add/add
  chapter collisions, two rival census editions, one modify/delete).
  The mcpx code patches — where no parallel work was running — merged
  cleanly. The prevention is coordination: one writer per file and per
  programme. When a collision does happen in a generated snapshot
  document (a census, a refreshed list), the newer full refresh forms
  the body and the other side's unique sections are spliced in
  verbatim, disclosed in the PR body.

## Review addendum (2026-12-01): the producer-side workflow writeup

After the first run, the authoring side wrote up its own workflow
design (a `gdrive-patch-pr-series` skill: producer sync script,
stacked per-slice PRs, a Drive-side merge ledger). Reviewed against
the two landings above, item by item. The reconciled workflow now
also lives as the fleet pool skill `gdrive-patch-series`; this
addendum is the decision record.

**Adopted:**

- **The manifest SELF trick.** The final commit touches only the
  manifest files and records `"head_sha": "SELF"` — a file cannot
  contain its own commit's SHA, so the literal SELF plus a
  deterministic subject makes the last patch's filename predictable;
  the real head SHA is read from the patch's `From` header.
- **Verify-only replay.** Before any branch work, the landing side
  downloads read-only and replays the whole series with
  `git am --3way` in a throwaway worktree on the stated base.
- **rerere + lockfile rule.** Producers enable `rerere`; lockfiles
  are never hand-merged — take the rebasing side's version during a
  rebase, then regenerate cleanly.

**Rejected (with the evidence):**

- **Stacked per-slice PRs with base retargeting.** Neither landing
  used them; both series landed whole as one PR each by merge-up.
  A series is one body of work by one author and is reviewed whole;
  stacked PRs multiply review surface and retarget churn for no
  landing benefit. Slice groupings in a manifest remain welcome as
  documentation.
- **Squash-merge recovery machinery** (`rebase --onto` transplants
  keyed to squash landings). This repo lands with merge commits
  only — both series did (`2e1979e60`, `c16f81ce`) — so the case
  cannot arise; do not design around it, and never squash a series
  PR to make it arise.
- **In-place mutation of a published folder** (update files in
  place preserving Drive IDs; trash stale higher-numbered patches
  after rebases). Publication is an event: the published series is
  immutable (the one hard rule, above). A re-publication is a new
  version in a new folder; a superseded generation is retired whole
  or marked `superseded` — never edited piecemeal under the landing
  side.
- **A merge ledger written back to Drive.** The landing side never
  writes to the transport folder. GitHub is the record: the PR, its
  body, and the merge commit carry the landing; a second ledger on
  Drive can only drift from them.
- **Manifest `Fixes`/`Closes` links.** Manifest issue references
  are `Refs` only, converted to `Closes` by the landing side one by
  one after verification. Series A's slice PR-13 carried
  "Fixes #176" for an issue that is an unrelated Nix Playwright
  tracker — mechanical conversion would have closed the wrong
  issue.

## Evidence: the first run (2026-11-30 – 2026-12-01)

- **Series A** (Drive folder `feat-id-multiplatform-suite`, 21 patches):
  manifest stated base `708b8e6f` (main, 2026-11-29). `main` was 1,489
  commits ahead at landing. Merge-up produced exactly one conflict
  (`pkgs/id/crates/id-tui-shell/src/lib.rs`: upstream added modules
  where the series added one), resolved as the union of the module
  lists. Landed whole: PR #18145, merged 2026-12-01, merge commit
  `2e1979e60`.
- **Series B** (Drive folder `patches`, 25 patches): no manifest; four
  upload generations; base identified by preimage-blob matching as
  `84a4b31d` (2026-11-30 13:02Z) after two nearer candidates failed at
  patches 0008 and 0011. Full series applied cleanly on the true base.
  Merge-up conflicted on seven docs files (see *The ongoing sync*);
  every resolution is itemised in the PR. Landed whole: PR #18154,
  merged 2026-12-01, merge commit `c16f81ce`.
- **Small set** (`feat-lane-operating-rules`, 1 patch): targeted
  `developing-today/fleet` per its own README; not landed here.
- **Strays** (two folders, one 0001 patch each, dated 2026-11-29):
  byte-identical diffs of Series A patches 0001 and 0002 — superseded
  duplicates, not landed.

## Change log

- r1 (2026-12-01): Document created from the first patch-series exchange (Series A PR #18145; Series B PR #18154): the immutability rule, the authoring-side manifest and rebase duties, the landing-side merge-up procedure with the prefix + send-back fallback, and the rebase/merge-up sync split.
- r2 (2026-12-01): Review addendum — the producer-side workflow writeup reconciled against the landings: SELF manifest trick, verify-only replay, and rerere/lockfile rule adopted; stacked per-slice PRs, squash-merge machinery, in-place folder mutation, Drive merge ledger, and manifest Fixes/Closes rejected with evidence.
