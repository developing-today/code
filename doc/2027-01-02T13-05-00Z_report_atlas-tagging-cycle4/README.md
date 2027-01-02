# Atlas tagging cycle 4, lane 3/8 (#37138)

$0, no GCP/Gemini, no Workers AI neurons. Deterministic keyword taxonomy
(`deterministic-keyword-v1`), text never leaves the process; internal
content store only this cycle (secret store not opened). Counts only.

## Index check

`idx_messages_session_id` already live on atlas-core-internal-content
(created cycle 2 lane 7/8, PR #37216) — verified, not recreated:
`EXPLAIN QUERY PLAN ... WHERE session_id=?` reads
`SEARCH messages USING INDEX idx_messages_session_id (session_id=?)`.

## Tool change

`pkgs/atlas-search/tools/atlas_tag_enrich.py`: bounded batches now fetch
message heads per session through that index instead of the full
`GROUP BY` head scan; `--limit` caps the batch; `--only-empty` re-tags
stamped-but-empty sessions (the head-text upgrade that waited on the
index); sensitivity gate refuses sensitive/private/local-only/
secret-bearing on the internal store (counted, never stamped).
Oracle tests 10/10 (`tools/tests/test_atlas_tag_enrich.py`, run directly;
pytest absent on seat).

## Batches (verified by independent read-back census)

|                     | before                           | after                                      |
| ------------------- | -------------------------------- | ------------------------------------------ |
| sessions (internal) | 109,402 stamped of 112,147       | **112,151 / 112,151 stamped, 0 unstamped** |
| tagged non-empty    | 97,623 (89.2% of cycle-1 corpus) | **98,164 (87.5%)**                         |
| stamped-empty       | 11,779                           | 13,987                                     |

- New sessions since cycle 1: 2,749 scanned/written (run
  `tag-20270102T125807Z-36e26a83`; 2,745 at census + 4 ingested live),
  479 tagged non-empty (17.4% — new corpus is GitHub-kind, taxonomy
  under-fires on issue titles), 705 empty projects filled, 0 topics
  filled, 0 refused-sensitive (all personal).
- Head-text upgrade: 2,000 stamped-empty re-tagged with indexed heads
  (run `tag-20270102T130153Z-2b0a2564`), 62 upgraded empty→tagged.
- Arithmetic closes: 97,623 + 479 + 62 = 98,164.

Remaining: 13,987 stamped-empty (taxonomy coverage, not stamping);
constant `--only-untagged --limit N` cadence keeps new sessions stamped.
