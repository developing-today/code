# private-laptop-bridge-smoke — live Worker snapshot

- Source: live download from the Cloudflare Workers Scripts API (account 234b866b99ce2b142d7963d8d139cbfa), 2026-12-15T13:23:21Z.
- Why preserved: Smoke-test fixture. Live snapshot preserved (in-repo source: pm-stack/private-laptop-bridge, no wrangler config).
- Deployed modified_on: 2026-11-23T03:39:28.241771Z
- Deployed etag: 493b8042f5bb93796942ae3b3710aa7b12f2688d5bcac9bbe9bd2df7d1e8cbd7
- Files:
  - `part-smoke.js` — 2007 bytes, sha256 `310d4313ca0918cdec8651bae15346cded1c7283edf5587338de515f8891cb8f`
  - `part-smoke.js.map.map` — 3264 bytes, sha256 `6eb4406e389d4d5736177efb65295d635d346d6949f41bbe8836884b7b94bbfe`
  - `cf-settings.json` — settings/bindings as returned by the API (secret_text bindings carry names only; the API never returns secret values).
  - `cf-script-list-entry.json` — script list metadata (etag, modified_on, handlers).
  - `download.multipart.bin` — the raw multipart download, byte-for-byte as received.
