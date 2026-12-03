# cold-store-rehydrator (Worker)

The read path of the Drive cold store (design section 6): given an object's
sha256, pull its zstd frame out of its Drive bundle by byte range,
decompress it, verify the hash, and return the original bytes. This is the
v1 slice — it serves the object on the same request; filling R2 first and
flipping the manifest state back to `hot` belong to the caller's layer.

## Endpoints

| Route                 | Auth                                         | Result                                                                                                 |
| --------------------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `GET /health`         | none                                         | `{"ok": true}`                                                                                         |
| `GET /fetch/<sha256>` | `Authorization: Bearer <REHYDRATOR_API_KEY>` | `200` + object bytes; `401` without the key; `404` unknown sha; `502` on any Drive/decode/hash failure |

Successful fetches carry `X-Cold-Store-Sha256`, `X-Cold-Store-Bundle`, and
`Content-Length` headers. Bytes are **never** returned unverified — a sha256
mismatch after decompression is a 502, not a best-effort serve.

## How it works

1. The Worker looks the sha up in the D1 binding **MANIFEST** (database
   `cold-store-manifest`): `objects → members → bundles` yields the Drive
   file id, the frame's offset/length inside the bundle, and the object's
   expected sha256/size. The manifest is kept current by the reaper's
   `cold-store sync-manifest`.
2. The job is handed to the Durable Object **BUNDLE_FLIGHT**, keyed by
   bundle id (`idFromName(bundle_id)`). One instance per bundle
   single-flights concurrent work: identical concurrent member requests
   join one in-flight Drive pull; the Google access token is cached in DO
   storage until ~60 s before expiry.
3. Inside the DO: refresh-token exchange at
   `https://oauth2.googleapis.com/token`, then
   `GET https://www.googleapis.com/drive/v3/files/<id>?alt=media` with
   `Range: bytes=<offset>-<offset+frame_length-1>`. The single frame is
   decompressed with [fzstd](https://www.npmjs.com/package/fzstd)
   (pure-JS, decompress-only) and sha256-verified.

## Layout

```
src/index.js      Worker entry point + BundleFlight Durable Object
src/decoder.js    the one zstd-frame decoder (fzstd) — shared with the proof test
test/run-local-proof.mjs   npm test: packs a real bundle with the Python
                           reaper, decodes a member frame with src/decoder.js,
                           asserts the sha256 (the decoder that ships is the
                           decoder that is tested)
dist/worker.js    esbuild bundle — local build output; the deploy
                  artifact is the flake package build (package.nix)
wrangler.toml     binding configuration the deploy app stages with
                  the built bundle (ids are not secrets)
package.nix       the bundle as a flake package (lockfile-pinned deps)
deploy.sh/.mjs    the deploy app: wrangler versions flow (see Deploy)
```

## Build

```sh
npm ci
npm run build     # esbuild -> dist/worker.js (single self-contained file)
npm test          # local frame-decode proof (needs python3 + the zstd CLI)
```

Commit `package.json`, `package-lock.json`, and `src/` together. The
committed `dist/` is a convenience copy for local inspection only —
deploys upload the flake-built bundle, never the committed one.

## Production releases

Changes under `pkgs/cold-store-reaper/worker/` on `main` run
`.github/workflows/cold-store-rehydrator-deploy.yml`. The workflow installs
the test tools, runs `npm test` and `npm run build`, then calls the shared CF
versions workflow. It keeps the current version at 100%, stages the candidate
at 0%, requires `/version` to report the exact merge SHA, promotes only after
that gate, and records the deployed commit in `pm-stack/platform/workers.json`.
To roll back, dispatch `.github/workflows/cf-worker-versions-release.yml`
from `main`, choose `cold-store-rehydrator`, select `rollback`, and enter the
version id.

## Secret maintenance (the deploy app — issue #5767 phase 2)

Use the checkout deploy app to provision or rotate the Worker's secrets.
Routine code releases and rollbacks go through Actions.

```sh
nix run .#cold-store-rehydrator-deploy            # provision or rotate secrets
nix run .#cold-store-rehydrator-deploy -- --dry-run
```

The deploy app (deploy.sh + deploy.mjs, registered as the
`cold-store-rehydrator` target of the `deploy` CLI) replaces the old
manual REST PUT of the committed bundle: it stages the flake-built
bundle (`nix build .#cold-store-rehydrator`) with `wrangler.toml`,
uploads it as a git-SHA-tagged version through the wrangler versions
flow, creates the deployment at 100%, and (re)sets the Worker's
secrets from Bitwarden by name — `REHYDRATOR_API_KEY`
(`cold-store.rehydrator-api-key`), `GOOGLE_CLIENT_ID`,
`GOOGLE_CLIENT_SECRET`, `GOOGLE_REFRESH_TOKEN`
(`google.cold-store-reaper.client-id` / `.client-secret` /
`.refresh-token`; the Google pair/refresh token are the same grant
the reaper uses). The D1/DO bindings and the `BundleFlight` migration
come from `wrangler.toml`. The manual REST PUT remains possible in an
emergency but is no longer the deploy path.

Until `sync-manifest` has run at least once against a manifest containing
verified bundles, every `/fetch/<sha>` is a well-formed 404.
