# Upstream Changes, Rebasing & Conflict Resolution Playbook

Complete step-by-step runbook for keeping a Google Drive patch series cleanly aligned as upstream `main` evolves and PRs land out of order or via squash-merge.

---

## One-Time Setup (Both Producer and Integrator)

Enable `git rerere` so conflict resolutions are recorded once and automatically replayed across rebases and downstream stacked PR branches:

```bash
git config rerere.enabled true
git config rerere.autoupdate true
git config rebase.autoSquash true
git config rebase.updateRefs true
```

---

## Case A: Upstream `main` Advanced With Unrelated Commits

1. Fetch upstream and verify current branch is clean:
   ```bash
   git fetch origin
   git status --short   # must be empty
   ```
2. Drop the old manifest-only tip commit temporarily (it will be regenerated cleanly after rebase), rebase the real code commits onto `origin/main`, and verify:
   ```bash
   # If HEAD is the manifest-only commit:
   git reset --hard HEAD~1
   git rebase origin/main
   ```
3. Run verification tests across affected crates/packages.
4. Regenerate `PR_SERIES_MANIFEST.{json,md}` (with updated `base_sha`, new commit SHAs, and exact patch names), commit the manifest-only commit (`git commit -s -m "docs(repo): add PR_SERIES_MANIFEST"`), and sync Drive:
   ```bash
   bash scripts/sync-drive-patches.sh --manifest-dir . . <drive-repo> <branch> origin/main
   ```

---

## Case B: `PR-01..PR-K` Merged Upstream via Normal Merge or Rebase-Merge

Git computes `git patch-id` for every commit during rebase and automatically skips commits already present on `origin/main`:

```bash
git fetch origin
git reset --hard HEAD~1            # drop old manifest-only commit
git rebase origin/main             # automatically skips landed commits
```

Then remove the landed PRs from `prs[]` in `PR_SERIES_MANIFEST.{json,md}` (optionally recording them in `merged_prs[]`), renumber the remaining PRs `PR-01..PR-MM` and patches `0001..MMMM`, commit the manifest, and run `sync-drive-patches.sh`. The script automatically moves the old `MMMM+1..NNNN` patches to Google Drive Trash!

---

## Case C: `PR-01..PR-K` Were Squash-Merged Upstream (The #1 Gotcha)

**Why plain `git rebase origin/main` fails:** A GitHub squash-merge collapses commits `1..m` into a single commit on `origin/main` whose `git patch-id` does **not** match any individual commit `1..m`. Replaying `1..m` on top of the squash commit causes spurious conflicts.

**Correct procedure (zero false conflicts):**

1. Look up `last_producer_commit_sha` — the last commit SHA of the highest contiguous squash-merged PR (either from `MERGE_LEDGER.json`, `git log`, or the previous `PR_SERIES_MANIFEST.json`).
2. Drop the old manifest-only commit and transplant **only** the unmerged suffix onto `origin/main`:
   ```bash
   git fetch origin
   git reset --hard HEAD~1
   git rebase --onto origin/main <last_producer_commit_sha> <branch>
   ```
3. **If a non-contiguous PR merged out of order** (e.g., `PR-01` and `PR-03` were squash-merged while `PR-02` is still open):
   - Use `git rebase -i origin/main` and mark every commit belonging to `PR-01` and `PR-03` as `drop` (leaving only `PR-02` and `PR-04..NN`).
4. Verify tests, regenerate `PR_SERIES_MANIFEST.{json,md}`, commit manifest, and run `sync-drive-patches.sh`.

---

## Case D: True 3-Way Merge Conflicts During Rebase or `git am`

### On the Producer side (`git rebase`):

- Remember during `git rebase`, `--ours` is **upstream (`origin/main`)** and `--theirs` is **your commit being replayed**!
- **Lockfiles (`Cargo.lock`, `bun.lock`, `package-lock.json`, `flake.lock`):** Never hand-resolve lockfiles:
  ```bash
  git checkout --ours pkgs/id/Cargo.lock
  (cd pkgs/id && cargo metadata --format-version 1 >/dev/null)   # regenerates Cargo.lock
  git add pkgs/id/Cargo.lock
  git rebase --continue
  ```
- **Source files:** Resolve conflict markers carefully, run targeted tests for that commit, `git add <file>`, `git rebase --continue`. With `rerere.enabled=true`, Git records your resolution automatically.
- **If an upstream API signature changed:** Either fix directly inside the conflicting commit during rebase OR create a `git commit --fixup <sha>` and squash via `git rebase -i --autosquash origin/main` before syncing Drive so every commit in the patch series compiles cleanly on its own.

### On the Integrator side (`git am --3way`):

- Always `git fetch origin` first so `base_sha` is in your local object store (`git am --3way` falls back to exact 3-way merge using the `index <old>..<new>` blob hashes in the patch!).
- If `git am --3way` stops on a conflict:
  1. Resolve the conflict, run `git add <resolved>`, and `git am --continue`.
  2. If the conflict was nontrivial, open the PR with the resolved commit and record `"has_reviewer_commits": true` in `MERGE_LEDGER.json` (see Case E) so the Producer folds the resolution back on the next rebase.

---

## Case E: Reviewers Pushed Commits Directly to a GitHub PR Branch

When reviewers push fixup/suggestion commits to `PR-02` on GitHub while the Producer continues working on `PR-03..PR-15`:

1. Producer fetches the live GitHub PR head:
   ```bash
   git fetch origin pull/<PR_NUM>/head:pr-<PR_NUM>
   ```
2. Inspect the reviewer delta against the Producer's previous tip for `PR-02`:
   ```bash
   git log --oneline <old-pr-02-tip>..pr-<PR_NUM>
   ```
3. Transplant all downstream commits (`PR-03..PR-15`) onto the reviewer-updated `pr-<PR_NUM>`:
   ```bash
   git reset --hard HEAD~1   # drop old manifest-only commit
   git rebase --onto pr-<PR_NUM> <old-pr-02-tip> <branch>
   ```
4. Re-verify, regenerate `PR_SERIES_MANIFEST.{json,md}`, commit manifest, and re-sync Drive. Now Drive, Producer, and GitHub PR are 100% unified with zero lost reviewer commits.

---

## Case F: Stacked PR Cascade on GitHub (Integrator Side)

When `PR-01` merges into `main` on GitHub while `PR-02` (branched from `PR-01`) is open:

```bash
# 1. Fetch updated origin/main
git fetch origin

# 2. Retarget PR-02's GitHub base from pr-01-... to main
gh pr edit <PR_02_NUM> --base main

# 3. Rebase PR-02 onto origin/main (use --onto if PR-01 was squash-merged!)
git checkout pr-02-branch
git rebase --onto origin/main <PR_01_OLD_HEAD_SHA> pr-02-branch

# 4. Update GitHub safely (never bare --force)
git push --force-with-lease origin pr-02-branch

# 5. Update MERGE_LEDGER.json on Drive so Producer knows PR-01 landed
```

---

## Case G: Drive Auth Expiry or Interrupted Sync

- If `gdrive` fails with HTTP 401 (`Invalid Credentials` / token expired), **do not** run interactive auth in the VM. Stop, ask the user to reconnect the Google Drive plugin, and once reconnected re-run `scripts/sync-drive-patches.sh`.
- Because `sync-drive-patches.sh` lists remote folder entries before every action, updates matching names in-place (`gdrive mutate update`), uploads missing files (`gdrive mutate upload`), and only trashes stale patches after every upload succeeds, re-running after any interruption is 100% safe and idempotent.
