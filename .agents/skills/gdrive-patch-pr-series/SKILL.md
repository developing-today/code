---
name: gdrive-patch-pr-series
description: End-to-end two-sided workflow for maintaining a linear Git branch as a numbered patch series and authoritative PR manifest in Google Drive, keeping producers and integrators synchronized, minimizing merge conflicts, handling upstream rebases/squash-merges, and turning Drive patch archives into clean stacked GitHub Pull Requests. Use when pushing directly to GitHub is unavailable or deferred, when mirroring branches to Google Drive (`antigravity-patches`), or when pulling Drive patch series to apply, rebase, and open/update GitHub PRs.
---

# Google Drive Patch & Stacked PR Series Workflow

This skill defines the full **two-sided protocol** for delivering Git changes through Google Drive as a clean, replayable, numbered patch series backed by a single authoritative `PR_SERIES_MANIFEST.{json,md}`:

- **Producer Side (Author / Cloud Agent / No-Push Environment):** Commits linearly on a central integration branch, slices commits into a DAG-ordered PR series, generates `PR_SERIES_MANIFEST.{json,md}`, and idempotently syncs `0001..NNNN` binary patches + manifests to Google Drive.
- **Integrator Side (Maintainer / Push-Enabled Environment):** Pulls the Drive folder read-only, verifies patch numbering, SHAs, and manifest integrity, replays patches cleanly via `git am --3way`, opens/updates stacked GitHub PRs with `gh`, and publishes merge progress back so the Producer can rebase cleanly.

> **Prerequisite:** Requires the connected `gdrive` CLI (`/opt/antigravity/bin/gdrive`). For the Integrator's PR creation step, also uses the connected `gh` CLI. Never run interactive login commands if auth expires; stop and ask the user to reconnect the plugin.

---

## 1. Source of Truth & Drive Folder Topology

Keep authority unambiguous so Producer and Integrator never overwrite each other:

| Layer                                          | Role                                                | Rule                                                                                                                                                 |
| ---------------------------------------------- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Upstream `origin/main` & merged GitHub PRs** | Source of truth for **landed** history              | Always wins during rebases.                                                                                                                          |
| **Producer's central Git branch**              | Source of truth for **unmerged** work               | Linear history above `base_sha`; never edit `.patch` files by hand on Drive.                                                                         |
| **Google Drive (`antigravity-patches`)**       | **Transport mirror** (one folder per `repo/branch`) | Updated in-place (`gdrive mutate update`) by Producer; read-only (`gdrive readonly`) by Integrator (except optional `MERGE_LEDGER.json` / comments). |

Canonical Drive hierarchy:

```text
antigravity-patches/                         # Root folder (tracked in drive-ids.json)
└── <owner>-<repo>/                          # e.g. developing-today-code
    └── <branch-slug>/                       # '/' replaced by '-', e.g. feat-id-multiplatform-suite
        ├── 0001-<slug>.patch                # Binary-safe git format-patch mbox files
        ├── ...
        ├── NNNN-<slug>.patch
        ├── PR_SERIES_MANIFEST.json          # Machine-readable v1 PR DAG & commit map
        ├── PR_SERIES_MANIFEST.md            # Human-readable mirror in 1:1 sync with JSON
        ├── README.md                        # Auto-generated sync summary + apply snippet
        └── MERGE_LEDGER.json                # (Optional) Integrator-written landed PR status
```

**Hard Rule:** Exactly **one** Producer branch maps to one `<branch-slug>` folder. When multiple agents or lanes collaborate, give each lane disjoint file ownership, merge/rebase into **one** central integration branch, verify, and sync only that central branch.

---

## 2. Producer Side Workflow (Authoring & Syncing to Drive)

### Step 2.1 — Maintain Clean, Rebaseable Commits

1. Keep history **strictly linear** above `base_ref` (`main`) — zero merge commits.
2. Obey repository commit policy (e.g., `.conform.yaml` Conventional Commits, header `<= 89` Unicode chars, allowed scopes) and **always sign off** (`git commit -s` for DCO `Signed-off-by`).
3. **Commit hygiene for minimal conflicts:**
   - Put foundational APIs/schemas in early commits (`PR-01`..`PR-03`).
   - Keep independent features in separate commits with **disjoint file ownership** so their PRs form a parallel **DAG** (not a straight line) and can merge in any order.
   - `.gitignore` compiled binaries (`.wasm`, static binaries) unless explicitly required; if binaries must be committed, `format-patch --binary` preserves them verbatim.
   - Isolate lockfile updates (`Cargo.lock`, `bun.lock`, `package-lock.json`) to the smallest commit that needs them.

### Step 2.2 — Maintain `PR_SERIES_MANIFEST.{json,md}`

Keep a single authoritative manifest at repo root partitioning `1..N` into strictly contiguous, non-overlapping PR entries (`PR-01`..`PR-MM`). See `references/manifest-schema.md` for the exact v1 JSON schema and Markdown sync rules.

**Avoiding the Final-Commit SHA Cycle (`SELF` convention):**

- Make the final commit on the branch **manifest-only** (modifying _solely_ `PR_SERIES_MANIFEST.json` and `PR_SERIES_MANIFEST.md`, with a short deterministic subject like `docs(repo): add PR_SERIES_MANIFEST`).
- Set top-level `"head_sha": "SELF"` and the final commit entry's `"sha": "SELF"`, with its exact predictable patch filename (e.g., `0021-docs-repo-add-PR_SERIES_MANIFEST.patch`).
- Every earlier commit `1..(N-1)` records its exact full 40-char Git SHA and exact `git format-patch --binary --numbered` filename.

### Step 2.3 — Sync Numbered Patches to Google Drive

Use the bundled `scripts/sync-drive-patches.sh` (supports `--dry-run`, in-place updates preserving Drive IDs/links, stale patch trashing, and `drive-ids.json` tracking):

```bash
# 1. Dry-run preview (zero Drive mutations, zero local writes)
bash scripts/sync-drive-patches.sh --dry-run \
  --manifest-dir /path/to/repo \
  /path/to/repo <drive-repo-folder> <branch-name> main

# 2. Live sync (updates existing files in-place, trashes stale N+1..old patches)
bash scripts/sync-drive-patches.sh \
  --manifest-dir /path/to/repo \
  /path/to/repo <drive-repo-folder> <branch-name> main
```

**Sync cadence:** Sync after every completed milestone or logical PR slice (not just at the very end) so the Integrator can begin reviewing and landing early PRs (`PR-01`..`PR-03`) in parallel while later slices are built.

---

## 3. Integrator Side Workflow (Pulling from Drive & Creating GitHub PRs)

Use the bundled `scripts/apply-drive-pr-series.sh` to inspect, verify, apply, and publish PRs from any Drive branch folder.

### Step 3.1 — Pull & Verify Before Touching Local Branches

```bash
# Read-only download + integrity check + isolated git am replay verification
bash scripts/apply-drive-pr-series.sh \
  --verify-only \
  --folder-id <DRIVE_BRANCH_FOLDER_ID> \
  --repo /path/to/local/clone
```

Verification checks:

1. All `0001..NNNN` `.patch` files exist with zero gaps or duplicates.
2. `PR_SERIES_MANIFEST.json` v1 parses cleanly, PR ranges partition `1..N` contiguously, and `dependencies` form an acyclic DAG referencing only strictly earlier PRs.
3. Every patch's mbox `From <sha>` header and subject match the manifest entry (allowing `SELF` on the manifest-only final commit).
4. Isolated `git worktree` / ephemeral clone `git am --3way` replays cleanly onto `base_sha` (and optionally tests clean application onto current `origin/main`).

### Step 3.2 — Turn the Series into Stacked GitHub Pull Requests (Recommended)

Apply one PR (or the ready unblocked DAG frontier) and open/update GitHub PRs directly from manifest metadata:

```bash
# Preview branches, base targets, and gh pr commands without mutating git/GitHub
bash scripts/apply-drive-pr-series.sh \
  --dry-run --open-prs \
  --folder-id <DRIVE_BRANCH_FOLDER_ID> \
  --repo /path/to/local/clone \
  --pr PR-01

# Apply PR-01 (or --all-prs for the entire stack), run verification, push, and open/update PRs
bash scripts/apply-drive-pr-series.sh \
  --open-prs --push \
  --folder-id <DRIVE_BRANCH_FOLDER_ID> \
  --repo /path/to/local/clone \
  --pr PR-01
```

**How stacked PR base targeting works:**

- If a PR has `dependencies: []` (or all its dependencies are already merged into `origin/main`), branch from `origin/main` and open the GitHub PR with `--base main`.
- If a PR depends on a single open PR `PR-0K`, branch from `PR-0K`'s branch (`branch_slug`) and open the GitHub PR with `--base <PR-0K-branch-slug>` so reviewers see **only** that PR's incremental diff!
- If a PR depends on multiple open PRs (`["PR-07", "PR-09"]`), prefer waiting until all-but-one merge into `main` before opening, OR open against the integration branch and retarget to `main` once dependencies land.
- When `PR-01` merges into `main`:
  1. Retarget dependent open PRs (`gh pr edit <num> --base main`).
  2. Rebase dependent branches onto `origin/main` (using `--onto` if `PR-01` was squash-merged — see Section 5!) and `git push --force-with-lease`.

### Step 3.3 — Single Integration Branch Mode (Fast-Track / Preview)

When you only need one combined branch for CI testing or single-PR merge:

```bash
bash scripts/apply-drive-pr-series.sh \
  --mode single-branch --branch feat/drive-import \
  --folder-id <DRIVE_BRANCH_FOLDER_ID> \
  --repo /path/to/local/clone
```

---

## 4. Keeping Everyone Synchronized & Minimizing Conflicts

1. **Publish Landed State Back (`MERGE_LEDGER.json`):** Whenever the Integrator merges PRs on GitHub, write/update `MERGE_LEDGER.json` in the Drive branch folder (or keep `origin/main` fetched by the Producer):
   ```json
   {
     "updated_at": "2026-12-01T00:00:00Z",
     "upstream_main_sha": "<new-main-sha>",
     "merged_prs": [{ "id": "PR-01", "github_pr": 17101, "merge_method": "squash", "merged_sha": "<sha>", "last_patch_sha": "<producer-commit-sha>" }]
   }
   ```
   Recording `merge_method` and `last_patch_sha` eliminates guesswork when the Producer rebases over squash-merged PRs!
2. **Enable `git rerere` on both sides:**
   ```bash
   git config rerere.enabled true
   git config rerere.autoupdate true
   ```
   Once a conflict hunk is resolved on either side, subsequent rebases and downstream PR branches auto-resolve the same hunk deterministically.
3. **Never re-number without pruning:** Always sync via `sync-drive-patches.sh` (never raw `gdrive mutate upload`), which updates matching patch filenames in-place and trashes leftover higher-numbered patches (`0019..0021`) when earlier PRs merge and the series shrinks (`0001..0018`).
4. **Keep `base_sha` reachable on Integrator clones:** Always run `git fetch origin` before `git am --3way`. Because Git looks up the original pre-image blob hashes stored in `index <old>..<new>` lines of each patch, having `base_sha` locally allows true 3-way merging even if `origin/main` has moved ahead!
5. **DAG Parallelism Over Linear Chains:** Never block `PR-B` on `PR-A` unless `PR-B` actually compiles/runs against code introduced by `PR-A`. Parallel branches off `PR-04` merge cleanly in any order with zero mutual conflicts.

---

## 5. Handling Upstream Changes & Conflicts (Quick Summary)

Full step-by-step commands live in `references/upstream-rebase-playbook.md`. Summary decision table:

| Upstream Event                                     | Exact Producer Action                                                                                                                                       | Why                                                                                                        |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **A. Unrelated commits on `origin/main`**          | `git fetch origin && git rebase origin/main`, regenerate manifest, re-sync Drive                                                                            | Clean replay; keeps `base_sha` current so patches apply cleanly.                                           |
| **B. `PR-01..K` merged via Merge or Rebase-Merge** | `git fetch origin && git rebase origin/main`                                                                                                                | Git automatically drops commits whose `git patch-id` matches `origin/main`.                                |
| **C. `PR-01..K` Squash-Merged (Critical!)**        | `git rebase --onto origin/main <last-merged-commit-sha> <branch>`                                                                                           | Plain `git rebase` conflicts on squash commits! `--onto` transplants **only** the unmerged suffix cleanly. |
| **D. True 3-way conflict on shared files**         | Resolve with `rerere` enabled; for lockfiles (`Cargo.lock`/`bun.lock`) run `git checkout --ours <lockfile>` (upstream during rebase) and regenerate cleanly | Avoids corrupt hand-merged lockfiles and repeats zero conflict work across stacks.                         |
| **E. Reviewer pushed edits to GitHub PR branch**   | `git fetch origin pull/<N>/head:pr-<N>`, inspect delta, `git rebase --onto pr-<N> <old-pr-tip> <branch>`, regenerate manifest, re-sync Drive                | Preserves every reviewer edit instead of clobbering it on the next sync.                                   |
| **F. Drive 401 / interrupted sync**                | Ask user to reconnect Drive plugin, then re-run `sync-drive-patches.sh`                                                                                     | Script is idempotent and reconciles partial uploads without duplicating files.                             |

After **every** rebase (Cases A–E):

1. Re-run tests for modified PRs.
2. Drop landed PRs from `prs[]` in `PR_SERIES_MANIFEST.{json,md}` (optionally recording them in `merged_prs[]`), renumber remaining PRs/patches `0001..MMMM`, and commit the manifest-only final commit (`sha: "SELF"`).
3. Run `scripts/sync-drive-patches.sh --manifest-dir . ...` so Drive mirrors the exact new `0001..MMMM` series and trashes stale `MMMM+1..NNNN` patches.

---

## 6. Bundled Resources

Load these resources with `get_skill_resources` when executing specific phases:

- `scripts/sync-drive-patches.sh` — Producer script: generates `--binary --numbered` patches, updates existing Drive files in-place, prunes stale patches via `trash`, syncs `PR_SERIES_MANIFEST.{md,json}` + `README.md`, maintains `drive-ids.json`, supports `--dry-run`.
- `scripts/apply-drive-pr-series.sh` — Integrator script: downloads Drive folder read-only, validates `PR_SERIES_MANIFEST.json` + patch SHAs/numbering, runs isolated `git am --3way` verification, creates stacked PR branches or a single integration branch, and optionally pushes + opens/updates GitHub PRs via `gh`.
- `references/manifest-schema.md` — Exact `PR_SERIES_MANIFEST.json` v1 schema, `SELF` commit rules, `MERGE_LEDGER.json` contract, and Markdown sync invariants.
- `references/upstream-rebase-playbook.md` — Detailed step-by-step recovery commands for clean rebases, squash-merges (`--onto`), `git rerere`, lockfile regeneration, reviewer-edited GitHub PRs, and Drive sync recovery.
