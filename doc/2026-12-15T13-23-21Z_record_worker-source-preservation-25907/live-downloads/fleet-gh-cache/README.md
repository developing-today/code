# fleet-gh-cache — live Worker snapshot

- Source: live download from the Cloudflare Workers Scripts API (account 234b866b99ce2b142d7963d8d139cbfa), 2026-12-15T13:23:21Z.
- Why preserved: No source exists in any repo (the in-repo "fleet gh cache" is a local daemon, not this Worker). The live deployed script was the only copy.
- Deployed modified_on: 2026-11-29T16:01:09.70668Z
- Deployed etag: d8e9a4c097b59d849948045e6e3ef396bd328e7e03526c3da662d0db84e4ca2e
- Files:
  - `part-index.js` — 8338 bytes, sha256 `5a3377be99a122e86cad9747034f664838eff198194ba3a8d2248384828be833`
  - `cf-settings.json` — settings/bindings as returned by the API (secret_text bindings carry names only; the API never returns secret values).
  - `cf-script-list-entry.json` — script list metadata (etag, modified_on, handlers).
  - `download.multipart.bin` — the raw multipart download, byte-for-byte as received.
