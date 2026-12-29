# cold-store-reaper — live Worker snapshot

- Source: live download from the Cloudflare Workers Scripts API (account 234b866b99ce2b142d7963d8d139cbfa), 2026-12-15T13:23:21Z.
- Why preserved: No source in any repo (the repo cold-store source deploys as cold-store-rehydrator; what this live Worker serves is not in the repo). The live deployed script was the only copy.
- Deployed modified_on: 2026-10-25T22:15:15.411349Z
- Deployed etag: e7fd42bf377897aecb4d4567ed783ae5045e41fb7ad0194073f51e742c5dc912
- Files:
  - `part-index.js` — 2349 bytes, sha256 `5a78011f0e9e2361658e33ef38bae66051012b51f48598a748ed850aad1e5ebe`
  - `cf-settings.json` — settings/bindings as returned by the API (secret_text bindings carry names only; the API never returns secret values).
  - `cf-script-list-entry.json` — script list metadata (etag, modified_on, handlers).
  - `download.multipart.bin` — the raw multipart download, byte-for-byte as received.
