-- fleet-config D1 schema of record (#5695 pilot; follow-on #17049).
-- The fleet-config database (UUID 71995a94-7184-4d69-a730-ff7604df02f1,
-- created 2026-11-07) already carries these eight tables and all 54 pilot
-- rows; this migration is the schema-as-code capture of the deployed DDL,
-- read back verbatim from sqlite_master on 2026-11-30 by lane 2222-E
-- (reconciliation recorded on #17049). It exists so the schema lives in
-- the repo, per #17049's acceptance criteria -- it is NOT a pending
-- change to apply against the live database. IF NOT EXISTS keeps it
-- idempotent for a future from-scratch provisioning.
-- Table names are the deployed pilot names (<domain>_sources /
-- public_muse_notes), per the #5695 design record
-- (doc/2026-11-24T05-52-04Z_design_tiny-config-d1-cutover/), which
-- supersedes the retired Postgres-side sources_<domain> names.

CREATE TABLE IF NOT EXISTS ainventory_sources (
  id INTEGER PRIMARY KEY,
  name TEXT,
  kind TEXT,
  drive_file_id TEXT,
  drive_modified_at TEXT,
  import_batch TEXT,
  imported_at TEXT,
  note TEXT
);

CREATE TABLE IF NOT EXISTS automation_sources (
  id INTEGER,
  name TEXT,
  kind TEXT,
  drive_file_id TEXT,
  drive_modified_at TEXT,
  import_batch TEXT,
  imported_at TEXT,
  note TEXT
);

CREATE TABLE IF NOT EXISTS engineering_sources (
  id INTEGER PRIMARY KEY,
  name TEXT,
  kind TEXT,
  drive_file_id TEXT,
  drive_modified_at TEXT,
  import_batch TEXT,
  imported_at TEXT,
  note TEXT
);

CREATE TABLE IF NOT EXISTS finance_sources (
  id INTEGER,
  name TEXT,
  kind TEXT,
  drive_file_id TEXT,
  drive_modified_at TEXT,
  import_batch TEXT,
  imported_at TEXT,
  note TEXT
);

CREATE TABLE IF NOT EXISTS home_sources (
  id INTEGER,
  name TEXT,
  kind TEXT,
  drive_file_id TEXT,
  drive_modified_at TEXT,
  import_batch TEXT,
  imported_at TEXT,
  note TEXT
);

CREATE TABLE IF NOT EXISTS ideas_sources (
  id INTEGER PRIMARY KEY,
  name TEXT,
  kind TEXT,
  path TEXT,
  note TEXT,
  mirrored_at TEXT
);

CREATE TABLE IF NOT EXISTS research_sources (
  id INTEGER,
  name TEXT,
  kind TEXT,
  drive_file_id TEXT,
  drive_modified_at TEXT,
  import_batch TEXT,
  imported_at TEXT,
  note TEXT
);

CREATE TABLE IF NOT EXISTS public_muse_notes (
  id INTEGER PRIMARY KEY,
  title TEXT,
  body TEXT,
  category TEXT,
  created_at TEXT
);
