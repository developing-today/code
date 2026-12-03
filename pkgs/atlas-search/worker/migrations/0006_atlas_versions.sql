-- Schema version registry for Atlas stores (#18611, design #9099 §6.2).
-- Applied after 0005_retention_modes_and_reports.sql.
--
-- One append-only table records every version a query answer can cite:
-- Worker deploys (written by G4's deploy step), one row per applied D1
-- migration file and per applied Turso *_vN.sql file, each carrying the
-- file's SHA-256. Rows are appended, never updated or deleted; the
-- current row for a (kind, name) is its latest applied row. The
-- registry digest (src/version_registry.ts) is SHA-256 over the sorted
-- current (kind, name, version, digest) rows, and is what a query
-- record carries in provenance.store_schemas (§6.2).
--
-- Additive only, per the §C migration discipline (#9095): this
-- migration adds one table and one index, and narrows nothing.
CREATE TABLE atlas_versions (
  kind          TEXT    NOT NULL CHECK (kind IN ('worker', 'd1-schema', 'turso-schema', 'query-parameters', 'trace-schema')),
  name          TEXT    NOT NULL CHECK (length(name) > 0),
  version       TEXT    NOT NULL CHECK (length(version) > 0),
  digest        TEXT    NOT NULL CHECK (length(digest) > 0),
  applied_at_ms INTEGER NOT NULL,
  source        TEXT    NOT NULL CHECK (length(source) > 0)
);
CREATE INDEX atlas_versions_kind_name ON atlas_versions (kind, name, applied_at_ms);
