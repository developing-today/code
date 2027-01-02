-- messages(session_id) index for Atlas content stores (#37138).
--
-- The publish-shaped content DB (sessions -> messages -> chunks)
-- shipped without this index: verified 2027-01-02 on
-- atlas-core-internal-content (644,250 messages, PK autoindex only,
-- session lookup plan = SCAN messages). Session-scoped enrichment
-- fetches rescan the whole table per lease without it.
--
-- New shards include this DDL at creation; existing stores apply it
-- via scripts/atlas/enrichment/messages_session_index.py, which
-- check-firsts, uses a long DDL timeout, polls sqlite_master after
-- hosted 502/timeout (the build may commit server-side), and
-- verifies the plan flips to SEARCH USING INDEX
-- idx_messages_session_id.

CREATE INDEX IF NOT EXISTS idx_messages_session_id
  ON messages (session_id);
