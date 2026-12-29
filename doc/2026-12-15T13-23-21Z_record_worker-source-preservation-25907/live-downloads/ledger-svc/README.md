# ledger-svc — live Worker snapshot

- Source: live download from the Cloudflare Workers Scripts API (account 234b866b99ce2b142d7963d8d139cbfa), 2026-12-15T13:23:21Z.
- Why preserved: Source lives in hatch-personal workspace/webhook-gateway/ledger-svc (committed + pushed; hatch-personal main 14f4d7aad3). Live deployed bundle also snapshotted here.
- Deployed modified_on: 2026-11-06T06:40:40.725781Z
- Deployed etag: df7e80e9bee31fead8c8a9e4dce980420ecb0d5680507c136099aeaa3d300511
- Files:
  - `part-index.js` — 932 bytes, sha256 `a2803917368c2f15df3db26b157c9261b54e2e12a2f4d72a4ff79fb36ca51f19`
  - `cf-settings.json` — settings/bindings as returned by the API (secret_text bindings carry names only; the API never returns secret values).
  - `cf-script-list-entry.json` — script list metadata (etag, modified_on, handlers).
  - `download.multipart.bin` — the raw multipart download, byte-for-byte as received.
