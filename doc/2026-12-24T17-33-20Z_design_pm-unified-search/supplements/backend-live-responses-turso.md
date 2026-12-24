# Backend live responses — two-corpus correction (#30595)

Recorded 2026-12-24 from `pm-search-door` version
`32b2a561-f371-4d93-ac40-c260dded316a`, after Drew's source-of-truth
correction. Raw JSON: `search-turso.json` alongside this file.

## /health

`sources` now reports five booleans, all true: `atlasLive`,
`atlasLedger`, `drive`, `github`, `callerTable`.

## Query "provider quota registry" (search-turso.json)

| source       | label                          | status    | results | first result                                                                                                                                                                                |
| ------------ | ------------------------------ | --------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| atlas-live   | Atlas (live)                   | ok        | 5       | session `muse:753bf82c-7f93-47fd-9a4d-18e9165d2230`, score 0.124542 — the same top chunk the `atlas-search` Worker returns when called directly (hybrid FTS + vector over the Turso shards) |
| atlas-ledger | Atlas Ledger                   | ok        | 5       | `_manifest.json` (score 1.0) — group note: "Ledger snapshot: 2026-11-05 — publisher revival in progress"                                                                                    |
| drive        | Drive — patch exchange         | ok        | 0       | no exchange folder name contains all three tokens (correct name-match behaviour)                                                                                                            |
| github       | GitHub — developing-today/code | ok        | 10      | issue #12694                                                                                                                                                                                |
| idgraph      | ID graph                       | not_wired | 0       | explicit stub note                                                                                                                                                                          |
| fleet        | Fleet queue & decisions        | not_wired | 0       | explicit stub note                                                                                                                                                                          |

The two Atlas groups are independent calls to independent corpora:
`atlas-live` goes through the `ATLAS_SEARCH_SVC` service binding to
the `atlas-search` Worker with the `ATLAS_GATE_TOKEN` secret;
`atlas-ledger` goes to the Cloudflare AI Search API with
`CF_API_TOKEN`. Neither is a fallback for the other — if one fails,
its group reports `error` and the other still answers.
