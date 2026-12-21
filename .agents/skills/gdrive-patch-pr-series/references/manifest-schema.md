# Manifest & Coordination Schemas (`gdrive-patch-pr-series`)

## 1. `PR_SERIES_MANIFEST.json` (Schema v1)

Every synced branch repository root carries `PR_SERIES_MANIFEST.json` and a 1:1 human-readable `PR_SERIES_MANIFEST.md`.

```json
{
  "schema_version": 1,
  "repository": "owner/repo",
  "branch": "feat/central-branch",
  "base_ref": "main",
  "base_sha": "<40-hex commit SHA of base_ref>",
  "head_sha": "SELF",
  "total_commits": 5,
  "total_prs": 3,
  "drive_root_id": "<Google Drive root folder ID>",
  "drive_folder_url": "https://drive.google.com/drive/folders/<root_id>",
  "drive_branch_path": "antigravity-patches/<owner>-<repo>/<branch-slug>",
  "apply_instructions": "Checkout main at <base_sha>, download 0001..0005, and run `git am --3way patches/*.patch`.",
  "out_of_scope_triage": [
    {
      "feature_id": 30,
      "title": "Optional Deferred Epic",
      "issues": [11967],
      "disposition": "separate_repo",
      "reason": "Substantive rationale (>=15 chars) explaining why this item is excluded."
    }
  ],
  "merged_prs": [],
  "prs": [
    {
      "order": 1,
      "id": "PR-01",
      "branch_slug": "pr-01-foundation",
      "patch_start": 1,
      "patch_end": 2,
      "title": "feat(scope): short conventional title <= 89 chars",
      "description": "Multi-sentence PR body (>=20 chars) describing scope, design, and testing.",
      "labels": ["enhancement"],
      "dependencies": [],
      "issues": { "fixes": [], "refs": [123] },
      "commits": [
        {
          "index": 1,
          "sha": "<40-hex SHA>",
          "subject": "feat(scope): first commit subject",
          "patch": "0001-feat-scope-first-commit-subject.patch"
        },
        {
          "index": 2,
          "sha": "<40-hex SHA>",
          "subject": "feat(scope): second commit subject",
          "patch": "0002-feat-scope-second-commit-subject.patch"
        }
      ],
      "apply_commands": [
        "git checkout -b pr-01-foundation main",
        "git am --3way patches/0001-feat-scope-first-commit-subject.patch patches/0002-feat-scope-second-commit-subject.patch"
      ],
      "verification_commands": [
        "cargo test"
      ]
    }
  ]
}
```

### Mandatory Validation Invariants
1. **Strict Partition (`1..total_commits`):**
   - `prs[0].patch_start == 1`
   - `prs[k].patch_start == prs[k-1].patch_end + 1` (no gaps, no overlaps)
   - `prs[last].patch_end == total_commits` (zero orphaned commits)
   - `prs[k].commits.length == patch_end - patch_start + 1`
2. **Acyclic DAG Ordering:**
   - `prs[k].order == k + 1` and `prs[k].id == "PR-" + zeroPad2(k + 1)`
   - Every entry in `prs[k].dependencies` MUST reference a strictly earlier PR ID (`PR-01..PR-0k`).
   - All `branch_slug` values are unique and match `/^[a-z0-9][a-z0-9/_-]*$/`.
3. **Final Manifest-Only `SELF` Rule:**
   - `"head_sha": "SELF"` and final commit `"sha": "SELF"` are ONLY permitted when the final commit modifies **exclusively** `PR_SERIES_MANIFEST.json` and `PR_SERIES_MANIFEST.md`.
   - Use a short deterministic subject for the final commit (e.g., `docs(repo): add PR_SERIES_MANIFEST`) so `git format-patch` never truncates the filename ambiguously (`NNNN-docs-repo-add-PR_SERIES_MANIFEST.patch`).
4. **Markdown 1:1 Sync (`PR_SERIES_MANIFEST.md`):**
   - Must contain the `base_sha` 8-char prefix and `git am` apply instructions.
   - Must contain every PR's `id`, `branch_slug`, `title`, every commit's `.patch` filename, every non-`SELF` 8-char commit SHA, and every `#issue` referenced in `issues.fixes` / `issues.refs`.
   - Must mirror any `out_of_scope_triage` entries (title and `#issue`).

---

## 2. `MERGE_LEDGER.json` (Optional Integrator → Producer Handoff)

Stored in the Drive branch folder by the Integrator whenever one or more PRs merge upstream into `main`, so a Producer without GitHub write access (or returning after an offline session) knows *exactly* how to rebase cleanly:

```json
{
  "schema_version": 1,
  "updated_at": "2026-12-01T00:00:00Z",
  "repository": "owner/repo",
  "branch": "feat/central-branch",
  "upstream_base_ref": "main",
  "upstream_main_sha": "<new-main-HEAD-sha>",
  "merged_prs": [
    {
      "id": "PR-01",
      "branch_slug": "pr-01-foundation",
      "github_pr": 17101,
      "merge_method": "squash",
      "merged_commit_sha": "<sha-on-origin-main>",
      "last_producer_commit_sha": "<last-sha-in-PR-01-from-manifest>"
    }
  ],
  "open_prs": [
    {
      "id": "PR-02",
      "branch_slug": "pr-02-next",
      "github_pr": 17102,
      "base": "main",
      "head_sha": "<current-github-pr-head-sha>",
      "has_reviewer_commits": false
    }
  ]
}
```

### How Producer Consumes `MERGE_LEDGER.json`
- If `merged_prs` has entries with `merge_method == "squash"`: rebase with `git rebase --onto <upstream_main_sha> <highest_last_producer_commit_sha> <branch>`.
- If `open_prs` has `has_reviewer_commits == true`: fetch `origin pull/<github_pr>/head:pr-<github_pr>` first and rebase downstream commits onto it before re-exporting Drive patches.

---

## 3. `drive-ids.json` (Local Producer Cache)

Maintained automatically by `scripts/sync-drive-patches.sh` at `${PATCHES_ROOT}/drive-ids.json` (default `/home/antigravity/.local/patches/drive-ids.json`). Tracks Drive folder IDs and per-file IDs so repeated syncs call `gdrive mutate update <file-id>` in-place instead of creating duplicate files on Drive.
