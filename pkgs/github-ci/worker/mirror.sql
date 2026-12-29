-- GitHub mirror schema (#8580, fleet unification slice 2).
-- Home: the fleet-queue Turso database. The github-ci Worker ensures
-- these tables idempotently on every mirror write (src/mirror.ts
-- MIRROR_DDL mirrors this file); this file is the human-readable DDL
-- of record and the rebuild starting point.
--
-- The mirror is a READ MODEL: rebuildable from GitHub by the
-- backfill/repair sweep, never a second truth. github_mirror_meta
-- carries the staleness readout (last webhook, last successful
-- backfill) — it informs readers; it never gates work (#8575).

CREATE TABLE IF NOT EXISTS github_mirror_issues (
  repo TEXT NOT NULL, number INTEGER NOT NULL,
  title TEXT, body_hash TEXT, state TEXT,
  labels TEXT NOT NULL DEFAULT '[]',
  assignees TEXT NOT NULL DEFAULT '[]',
  comments INTEGER NOT NULL DEFAULT 0,
  comments_gh_updated_at TEXT,
  latest_agent_note_id INTEGER, latest_agent_note_url TEXT,
  author TEXT, html_url TEXT,
  gh_created_at TEXT, gh_updated_at TEXT,
  parent_number INTEGER,
  mirrored_at TEXT NOT NULL,
  PRIMARY KEY (repo, number));

CREATE TABLE IF NOT EXISTS github_mirror_pull_requests (
  repo TEXT NOT NULL, number INTEGER NOT NULL,
  title TEXT, body TEXT, body_hash TEXT, state TEXT,
  visibility TEXT,
  merged INTEGER NOT NULL DEFAULT 0,
  draft INTEGER NOT NULL DEFAULT 0,
  head_sha TEXT, head_ref TEXT, base_ref TEXT,
  head_repo TEXT,
  is_fork INTEGER NOT NULL DEFAULT 0,
  merged_at TEXT,
  mergeable TEXT,
  source_provenance TEXT,
  labels TEXT NOT NULL DEFAULT '[]',
  assignees TEXT NOT NULL DEFAULT '[]',
  comments INTEGER NOT NULL DEFAULT 0,
  comments_gh_updated_at TEXT,
  latest_agent_note_id INTEGER, latest_agent_note_url TEXT,
  author TEXT, html_url TEXT,
  gh_created_at TEXT, gh_updated_at TEXT,
  mirrored_at TEXT NOT NULL,
  PRIMARY KEY (repo, number));

CREATE TABLE IF NOT EXISTS github_mirror_meta (
  repo TEXT PRIMARY KEY,
  last_webhook_at TEXT, last_webhook_event TEXT,
  last_backfill_at TEXT,
  stale_after_seconds INTEGER NOT NULL DEFAULT 3600,
  source_provenance TEXT,
  last_sync_at TEXT,
  last_generation_id TEXT);

-- Deletion tombstones: an issues "deleted" delivery removes the
-- mirror row and records the deleted issue's updated_at here, so a
-- delayed pre-deletion snapshot or comment is absorbed by the
-- marker instead of resurrecting the row (the projector's
-- deletionBlocks rule; Codex P2 on PR #8604).
CREATE TABLE IF NOT EXISTS github_mirror_tombstones (
  repo TEXT NOT NULL, number INTEGER NOT NULL,
  gh_updated_at TEXT,
  mirrored_at TEXT NOT NULL,
  PRIMARY KEY (repo, number));

-- Deleted agent-note markers: an agent note's "deleted" delivery
-- clears the latest-note pointer AND records the comment id here, so
-- a delayed created/edited redelivery of the same comment cannot
-- resurrect the pointer through the empty-pointer branch (Codex P2
-- on PR #8604). A recreated note always has a new comment id, so a
-- marker never suppresses a live note.
CREATE TABLE IF NOT EXISTS github_mirror_deleted_notes (
  repo TEXT NOT NULL, number INTEGER NOT NULL,
  comment_id INTEGER NOT NULL,
  mirrored_at TEXT NOT NULL,
  PRIMARY KEY (repo, number, comment_id));

-- GitHub-side change history (#14170 Q7; design
-- doc/2026-11-24T07-23-14Z_design_queue-metadata-history §8): one
-- append-only row per observed change the mirror's upserts would
-- otherwise overwrite silently — body edits (hashes only, never
-- bodies), comment-count deltas (counts only, never comment
-- bodies), and sub-issue parent changes (parent_number above is the
-- projection; this table is its change log). kind is one of
-- body_edited | comment_added | comment_removed |
-- comment_count_changed | parent_changed (linked | unlinked |
-- state_changed are reserved vocabulary, not written by Q7).
-- Capture is FAIL-OPEN: a failed history write never fails the
-- mirror upsert it describes, so history reads as "as observed"
-- and the backfill sweep's own diff rows repair missed deliveries.
CREATE TABLE IF NOT EXISTS github_issue_history (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  repo TEXT NOT NULL, number INTEGER NOT NULL,
  is_pr INTEGER NOT NULL DEFAULT 0,
  kind TEXT NOT NULL,
  detail TEXT NOT NULL DEFAULT '{}',
  actor TEXT, gh_updated_at TEXT,
  mirrored_at TEXT NOT NULL);

CREATE INDEX IF NOT EXISTS github_issue_history_issue
  ON github_issue_history(repo, number, id);

-- Label add/remove history (#14170 Q5; design §7.2): one append-only
-- row per observed change to an issue's or PR's label set — the
-- exact names added and removed (diffed stored → incoming under the
-- upserts' own acceptance rules) and the full set after the change.
-- action is the webhook action (labeled | unlabeled | opened |
-- edited | synchronize | …) or 'backfill' for sweep-written rows;
-- actor is the webhook sender login or 'backfill'. Each item gets a
-- defined START row the first time its labels are observed (the
-- whole set as added, removed = '[]'), written only while the item
-- has no label history, so any item's timeline replays from row 1.
-- Labels belong to the issue, not to queue tasks: queue items read
-- this by joining on their issue ref (design D6). FAIL-OPEN like
-- github_issue_history.
CREATE TABLE IF NOT EXISTS github_label_history (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  repo TEXT NOT NULL, number INTEGER NOT NULL,
  is_pr INTEGER NOT NULL DEFAULT 0,
  added TEXT NOT NULL DEFAULT '[]',
  removed TEXT NOT NULL DEFAULT '[]',
  label_set TEXT NOT NULL,
  action TEXT NOT NULL,
  actor TEXT, gh_updated_at TEXT,
  mirrored_at TEXT NOT NULL);

CREATE INDEX IF NOT EXISTS github_label_history_issue
  ON github_label_history(repo, number, id);

-- Epic #32234 (M1 event ingestion): delivery-ID idempotency ledger.
-- Duplicate/replayed X-GitHub-Delivery headers short-circuit as
-- 200 { ok: true, duplicate: true } without double-writing or
-- double-dispatching. Failed deliveries remain retryable.
CREATE TABLE IF NOT EXISTS github_webhook_deliveries (
  delivery_id TEXT PRIMARY KEY,
  event TEXT NOT NULL,
  repo TEXT,
  action TEXT,
  received_at TEXT NOT NULL,
  status TEXT NOT NULL,
  payload_hash TEXT NOT NULL);

CREATE INDEX IF NOT EXISTS github_webhook_deliveries_received
  ON github_webhook_deliveries(received_at);

-- Non-default branch and tag ref tracking across push/create/delete.
-- Delete events write tombstones (deleted = 1) while preserving the last
-- known oid so history is not silently dropped.
CREATE TABLE IF NOT EXISTS github_mirror_refs (
  repo TEXT NOT NULL,
  ref_name TEXT NOT NULL,
  oid TEXT,
  kind TEXT NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  last_event_at TEXT NOT NULL,
  last_delivery_id TEXT,
  stale_after_seconds INTEGER NOT NULL DEFAULT 3600,
  source_provenance TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  PRIMARY KEY (repo, ref_name));

CREATE INDEX IF NOT EXISTS github_mirror_refs_repo_kind
  ON github_mirror_refs(repo, kind, deleted);

-- Coalescing per-repo rehost sync queue with bounded retry and dead-letter.
-- Status transitions: pending | running | retry | dead_letter | synced.
CREATE TABLE IF NOT EXISTS github_rehost_sync_queue (
  repo TEXT PRIMARY KEY,
  generation_seq INTEGER NOT NULL DEFAULT 1,
  dirty_refs_json TEXT NOT NULL DEFAULT '[]',
  status TEXT NOT NULL DEFAULT 'pending',
  attempts INTEGER NOT NULL DEFAULT 0,
  max_attempts INTEGER NOT NULL DEFAULT 5,
  next_retry_at TEXT,
  last_error TEXT,
  last_dispatched_at TEXT,
  last_synced_at TEXT,
  source_provenance TEXT,
  updated_at TEXT NOT NULL);

CREATE INDEX IF NOT EXISTS github_rehost_sync_queue_status
  ON github_rehost_sync_queue(status, next_retry_at);

-- PR metadata replication (#32402, #32234): full comment, review, and
-- head-SHA-bound check summary read models. Bodies/summaries are stored
-- as NULL for non-public repos. Actions logs/artifacts are never stored.
CREATE TABLE IF NOT EXISTS github_mirror_pr_comments (
  repo TEXT NOT NULL,
  pr_number INTEGER NOT NULL,
  comment_id INTEGER NOT NULL,
  kind TEXT NOT NULL,
  body TEXT,
  author TEXT,
  html_url TEXT,
  path TEXT,
  line INTEGER,
  side TEXT,
  commit_id TEXT,
  in_reply_to_id INTEGER,
  thread_id TEXT,
  thread_resolved INTEGER,
  gh_created_at TEXT,
  gh_updated_at TEXT,
  deleted_at TEXT,
  mirrored_at TEXT NOT NULL,
  PRIMARY KEY (repo, pr_number, kind, comment_id));

CREATE INDEX IF NOT EXISTS github_mirror_pr_comments_pr
  ON github_mirror_pr_comments(repo, pr_number, kind, gh_created_at, comment_id);

CREATE TABLE IF NOT EXISTS github_mirror_pr_reviews (
  repo TEXT NOT NULL,
  pr_number INTEGER NOT NULL,
  review_id INTEGER NOT NULL,
  state TEXT,
  body TEXT,
  author TEXT,
  commit_id TEXT,
  html_url TEXT,
  submitted_at TEXT,
  dismissed_at TEXT,
  mirrored_at TEXT NOT NULL,
  PRIMARY KEY (repo, pr_number, review_id));

CREATE INDEX IF NOT EXISTS github_mirror_pr_reviews_pr
  ON github_mirror_pr_reviews(repo, pr_number, submitted_at, review_id);

CREATE TABLE IF NOT EXISTS github_mirror_check_summaries (
  repo TEXT NOT NULL,
  head_sha TEXT NOT NULL,
  check_id TEXT NOT NULL,
  source TEXT NOT NULL,
  name TEXT,
  app_slug TEXT,
  status TEXT,
  conclusion TEXT,
  summary TEXT,
  details_url TEXT,
  started_at TEXT,
  completed_at TEXT,
  gh_updated_at TEXT,
  mirrored_at TEXT NOT NULL,
  PRIMARY KEY (repo, head_sha, source, check_id));

CREATE INDEX IF NOT EXISTS github_mirror_check_summaries_sha
  ON github_mirror_check_summaries(repo, head_sha, source, name);

-- Additive upgrade notes (applied idempotently by ensureMirrorColumns in src/mirror.ts):
-- ALTER TABLE github_mirror_pull_requests ADD COLUMN body TEXT;
-- ALTER TABLE github_mirror_pull_requests ADD COLUMN visibility TEXT;
-- ALTER TABLE github_mirror_pull_requests ADD COLUMN head_repo TEXT;
-- ALTER TABLE github_mirror_pull_requests ADD COLUMN is_fork INTEGER NOT NULL DEFAULT 0;
-- ALTER TABLE github_mirror_pull_requests ADD COLUMN merged_at TEXT;
-- ALTER TABLE github_mirror_pull_requests ADD COLUMN mergeable TEXT;
-- ALTER TABLE github_mirror_pull_requests ADD COLUMN source_provenance TEXT;
-- ALTER TABLE github_mirror_meta ADD COLUMN stale_after_seconds INTEGER NOT NULL DEFAULT 3600;
-- ALTER TABLE github_mirror_meta ADD COLUMN source_provenance TEXT;
-- ALTER TABLE github_mirror_meta ADD COLUMN last_sync_at TEXT;
-- ALTER TABLE github_mirror_meta ADD COLUMN last_generation_id TEXT;
