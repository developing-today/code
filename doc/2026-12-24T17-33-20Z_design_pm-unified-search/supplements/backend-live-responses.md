# Backend live responses — pm-search-door (#30595)

Recorded 2026-12-24 from the deployed Worker
`https://pm-search-door.developing-today.workers.dev`
(first deploy version `2da51b92-1114-4ede-a6fb-de988374521d`;
service-binding fix version `1c5f3ff5-d271-4fd0-b567-ab68208eb972`).
Raw JSON captured alongside this file: `health.json`,
`search-quota.json`, `search-drive.json`.

## /health

All four configuration booleans true — `atlas`, `drive`, `github`,
`callerTable` — i.e. every Worker secret is installed. The caller
gate was verified separately: `POST /search` with no token answers
`401 {"error":"unauthorized"}`.

## Query "provider quota registry" (search-quota.json)

| source  | status    | results | first result                                                                                            |
| ------- | --------- | ------- | ------------------------------------------------------------------------------------------------------- |
| atlas   | ok        | 5       | `_manifest.json` (score 1.0, updatedAt 2026-11-05T15:47:00Z) — group note: "Atlas snapshot: 2026-11-05" |
| drive   | ok        | 0       | — (no exchange folder name contains all three tokens; correct name-match behaviour)                     |
| github  | ok        | 10      | issue #12694 "epic(quota-plane): Stage 3 — predictive, self-tuning quota operations"                    |
| idgraph | not_wired | 0       | explicit stub note                                                                                      |
| fleet   | not_wired | 0       | explicit stub note                                                                                      |

## Query "id caps conformance" (search-drive.json)

| source  | status    | results | first result                                                                                                                                  |
| ------- | --------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| atlas   | ok        | 5       | ranked ledger chunks                                                                                                                          |
| drive   | ok        | 5       | `20261223-150625z-id-caps-conformance-query-surface-proptest-v1` → `https://drive.google.com/drive/folders/1r8Zwj0yt6z-rs1omxHNFR3ztAoa24r81` |
| github  | ok        | 10      | issues + code in developing-today/code                                                                                                        |
| idgraph | not_wired | 0       | explicit stub note                                                                                                                            |
| fleet   | not_wired | 0       | explicit stub note                                                                                                                            |

## Notes from the bring-up

- Worker-to-Worker fetch over the public workers.dev URL fails with
  Cloudflare error 1042; drive-door is therefore called through the
  `DRIVE_DOOR_SVC` service binding (see `pkgs/pm-search/worker`).
- Atlas `max_num_results` is a request, not a cap the instance
  honours exactly; the backend slices chunks to `perSource` itself.
- Drive listings are large (published root alone: 12,294 children);
  the backend caches each root's listing for 600 s via the Cache API
  and name-matches in the Worker, per the design record.
