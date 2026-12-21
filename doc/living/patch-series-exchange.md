---
created: 2026-12-01
last-modified: 2026-12-19
revision: 5
---

# Patch-series exchange

How patch series move between an authoring seat that cannot push to this
repo directly and the landing side that can. A patch series is a numbered
stack of `git format-patch` files published to a shared folder (Google
Drive, in the first run). This document is the two-way contract: what the
authoring side owes, what the landing side does, and how the two stay in
sync. Every rule below is grounded in the first exchange, run
2026-11-30 – 2026-12-01 and summarised under _Evidence_.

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
   Rebasing your own branch is fine — encouraged — _before_ publication.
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

## The published folder: layout and lifecycle

Series B's two arrival defects — a manifest that sat in a parent
folder while the patches sat in a nested subfolder (so the series
_looked_ manifest-free), and four renumbered generations accumulated
in one folder — are layout failures, and r3 fixes them by layout:

- **Flat colocation.** A published series folder holds exactly:
  `MANIFEST.json`, `README.md`, `MERGE_GUIDE.md`, `SHA256SUMS`, and
  the patches `0001..NNNN.patch` — all flat in the one folder, **zero
  subfolders**. Nothing a landing needs lives anywhere else.
- **`MANIFEST.json` is uploaded strictly last.** It is the atomic
  publish barrier: a folder without it is unpublished work-in-progress
  and is never landed, however complete the patches look. A ready
  manifest carries `"status": "ready"` and `"immutable": true`.
- **`staging/` vs `published/`.** Mutable work-in-progress lives only
  under a `staging/` folder carrying `DO_NOT_LAND.md`; landing lanes
  MUST ignore `staging/` entirely. Immutable published series live
  under `published/<slug>-v<N>/`. A folder is moved (or renamed) into
  `published/` only at the moment of publication.
- **Zero trashed items.** A published folder contains no trashed
  files at publish time — cleanliness is checked as part of the
  manifest review; a folder with trashed items is not ready.
- **Manifest status lifecycle — the one permitted post-publish
  change.** The manifest's `status` field may change after
  publication, and only it may: `ready` → `landed` (with the landing
  PR number recorded in the manifest) → `superseded`. Every other
  file in a published folder — above all the `.patch` files — stays
  immutable once published (the one hard rule). This ratifies the
  retirement of the legacy Series B folder: renamed, manifest marked
  `superseded`, a banner added to the merge guide, patches untouched.
- **`compatibility_notes`.** A manifest may carry an optional
  `compatibility_notes` array recording cross-PR policy nuances a
  landing lane must know — for example that `pkgs/mcpx/README.md`
  exists both as a regular front-door file (#17441) and as a symlink
  to `docs/story.md` (#18161), and that tooling accepts both.
- **SELF manifests must not collide.** When the optional SELF
  manifest commit (r2 addendum) is used across concurrent series,
  place the manifest at a collision-free path — e.g.
  `doc/living/exchanges/<series-slug>.json` — or keep the manifest
  Drive-side only. Consecutive series must never add/add-conflict on
  a repo-root `PR_SERIES_MANIFEST.json`.

**Worked example — the current Drive root.** The authoring side's
root for this repo is `antigravity-patches/developing-today-code/`,
holding: the still-open small-set folders (e.g.
`feat-fleet-lane-operating-rules/`), the landed Series A folder
(`feat-id-multiplatform-suite/`), `staging/` (mutable, ignored), and
`published/` (immutable series only, e.g.
`published/p0-p3-tier5-hardening-v1/`). A retired series folder is
renamed in place to `<slug>--LANDED-PR-<n>-SUPERSEDED/` — the legacy
Series B folder is
`p0-p3-remediation-series--LANDED-PR-18154-SUPERSEDED/`.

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
  were producing _in parallel_ under the same programme (two add/add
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

## Verification: compiler labels and the no-compile handoff

A series is code someone has to compile, and the authoring seat may
have no compiler. r4 makes the expected toolchain explicit and keeps
"the producer says it is done" apart from "it was checked".

- **Compiler labels.** Every issue in scope for the exchange carries a
  `compiler/<toolchain>` label, set when the issue is filed or when the
  producer picks it up: `compiler/rust-1.99.1`, `compiler/go`,
  `compiler/nix`, `compiler/bun`, or `compiler/none` for docs-only
  work. The labels exist on `developing-today/code` and
  `developing-today/fleet`.
- **The manifest repeats the toolchain.** `MANIFEST.json` carries a
  `verification` block, so the expectation travels with the patches:

  ```json
  "verification": {
    "toolchain": "rust-1.99.1",
    "compiled_by_producer": true,
    "commands": ["cargo test -p <crate>"]
  }
  ```

- **No-compile handoff.** A producer with no compiler access sets
  `"compiled_by_producer": false` and lists the exact commands that
  should pass. The landing side then:
  1. Lands the series by merge-up exactly as usual (branch from the
     base, `git am` untouched, merge `origin/main` in, conflicts only
     in the merge commit).
  2. Opens the PR as a **draft**.
  3. Runs the declared commands with the declared toolchain through
     fleet Actions exec, never on a laptop or in a sandbox.
  4. On green, marks the PR ready and merges it (merge commit only).
  5. On red, hands back to the producer with the failure log and asks
     for a new generation. Series commits are never edited on the
     landing side; a fix arrives as a new generation (the one hard
     rule).
- **Producer-complete is not done.** The states stay distinct:
  - **producer-complete:** the series is published `ready`; nothing is
    verified yet.
  - **replay ok:** the stack replays cleanly on its stated base
    (verify-only replay, above).
  - **verified: pass:** the declared commands pass with the declared
    toolchain. The PR may merge, and referenced issues may close under
    the usual one-by-one `Refs` to `Closes` rule.
  - **verified: fail:** the commands ran and failed. Hand back for a
    new generation (step 5).
  - **verification blocked:** the commands could not run at all
    (transport, runner or toolchain unavailable). The PR stays an
    open, unverified draft. It is never merged, and no referenced
    issue is closed, until verification passes.

## Operational guardrails and stop beacons (r5, 2026-12-19)

Enforced by `scripts/drive_patch_tools.py` (tests in `scripts/test_drive_patch_tools.py`,
Epic `#27621`):

1. **Finite scope manifest and `FOCUS-EXHAUSTED.md` stop rule (`#27624`).** Every
   focus issue and `claims/` note must declare an explicit finite target checklist
   or cell budget before batching begins. Once every listed item is published or
   already present on `origin/main`, the producer publishes `FOCUS-EXHAUSTED.md`
   in `claims/` and halts instead of inventing off-scope batches.
2. **Pre-batch `claims/` stop/rotation beacon check.** Before authoring a new
   batch, producers check `claims/` for `FOCUS-ROTATED-*.md` or
   `PROGRESS-*-STOP-CLOSED.md` beacons alongside the live `CURRENT FOCUS` line on
   `#20785`. (Grounded in `21513-b343..b371`, which continued past `#21513`'s
   closure on 2026-12-18 before the `claims/` stop beacons were posted.)
3. **Pre-publish deduplication (`#27625`).** Run
   `python3 scripts/drive_patch_tools.py dedupe --repo-root . [--published-json <listing>] <candidates...>`
   to catch exact `doc/` directory collisions, normalized slug overlaps, and
   canonicalized primary-URL collisions (`http`/`https`, trailing slash,
   fragment) prior to claiming or uploading.
4. **MIME fidelity, hunk integrity, and Edition 2024 static audit (`#27626`).**
   Upload `.patch` and `SHA256SUMS` as raw `application/octet-stream` (never
   Google Docs conversion) and `MANIFEST.json` strictly last. Run
   `python3 scripts/drive_patch_tools.py audit-patch <dir> --require-manifest`
   to reject UTF-8 BOMs, corrupt diff hunks or mismatched `@@` line counts (such
   as the unescaped CR/LF split in `21513-b88`), Rust Edition 2024 reserved
   keyword `gen` used as an identifier, and disallowed `.unwrap(`/`.expect(`
   /`panic!(`/`todo!(` calls in non-test `src/` files.
5. **Disjointness and zero-test landing guard (`#27628`).** Landing harnesses run
   `python3 scripts/drive_patch_tools.py verify-batch` (with `CARGO_INCREMENTAL=0`)
   to verify `SHA256SUMS`, strict file disjointness across batched series, and
   that every Cargo test target executes **more than zero tests** (`running N`
   with `N > 0`, `0 failed`).
6. **Formula-safe Sheet sync (`#27627` foundation).** Before running
   `gsheets mutate batch`, run `scripts/drive_patch_tools.py check-sheet-ops`
   against the live formula snapshot to guarantee zero `write`/`clear` ops
   touch cells starting with `=`.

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
  Merge-up conflicted on seven docs files (see _The ongoing sync_);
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
- r3 (2026-12-01): Published-folder layout and lifecycle, adopted from the producer's post-r2 compliance update: flat colocation (manifest, README, merge guide, checksums, patches — zero subfolders) with `MANIFEST.json` uploaded strictly last as the atomic publish barrier (`status: ready`, `immutable: true`); `staging/` (mutable, `DO_NOT_LAND.md`, ignored by landing lanes) vs `published/<slug>-v<N>/` (immutable); the manifest status lifecycle (`ready` → `landed` with PR number → `superseded`) as the one permitted post-publish change, all other files immutable; zero trashed items at publish time; optional `compatibility_notes`; collision-free SELF manifest paths; the producer's Drive root as the worked example, including the `<slug>--LANDED-PR-<n>-SUPERSEDED/` archive naming.
- r4 (2026-12-03): Verification (#19282): the five `compiler/*` issue labels, the manifest `verification` block (`toolchain`, `compiled_by_producer`, `commands`), the no-compile producer handoff (draft PR, declared commands run through fleet Actions exec, merge on green or hand back for a new generation on red), and the distinct producer-complete / replay ok / verified pass / verified fail / verification blocked states, with nothing merged or closed from the blocked state.
- r5 (2026-12-19): Operational guardrails (#27624, #27625, #27626, #27628, plus #27627 Sheet formula guard) implemented in `scripts/drive_patch_tools.py` (`audit-patch`, `dedupe`, `verify-batch`, `check-sheet-ops`): mandatory finite scope manifests + `FOCUS-EXHAUSTED.md`, `claims/` stop/rotation beacons, slug/URL deduplication, BOM/hunk/Edition-2024 `gen` static checks, file-disjointness and non-zero Cargo test guards, and formula-safe Sheet batch checks.
