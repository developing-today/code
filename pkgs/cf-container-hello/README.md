# cf-container-hello — known-good container reference

Clean-room test Worker built 2026-10-25 to debug the Lab Ops Hub
container start failures. It runs Cloudflare's OFFICIAL hello-world
container image (github.com/cloudflare/hello-world-container-image;
Docker Hub `cloudflare/hello-world`, linux/amd64 manifest copied
byte-for-byte into our account registry as `hello-world:v1`).

Routes:

- `/` — singleton `HelloContainer` via `getContainer(env.HELLO_CONTAINER)` (port `8000`, `sleepAfter = "2m"`, `maxInstances: 2`)
- `/name/<name>` — named `HelloContainer` instance via `getContainer(env.HELLO_CONTAINER, name)` with URL-decoded `<name>`
  and returns HTTP 400 `{"error":"malformed percent-encoding in name"}` on malformed percent-encoding (`#2720`)
- `/lite` — `HelloLite` via `getContainer(env.HELLO_LITE, "lite-1")` (port `8000`, `sleepAfter = "2m"`, `instanceType: "lite"`, `maxInstances: 1`)
- `/probe` — `CrawlerProbe` via `getContainer(env.CRAWLER_PROBE, "probe-2")` (port `8080`, `sleepAfter = "2m"`, `maxInstances: 1`)
  running the Lab Ops Hub crawler image inside a fresh container application (isolating image, platform, and application faults)
- `/worker-marker` — plain Worker response, to tell Worker-served from
  container-served apart (public; touches no container)
- `GET /version` — unauthenticated `{ok, service, version}` deployed commit
  stamp read from the deploy-stamped `VERSION` var (falls back to
  `"unknown"` when unset; `405` on non-GET; `#15793`, verified by
  `cf-worker-versions-release.yml` and polled by `pm-console-edge`;
  touches no container)

## Auth — required before any deploy (#955)

Every container-forwarding route (`/probe`, `/lite`, `/name/…`, `/`)
requires `Authorization: Bearer <API_TOKEN>` (or `x-api-token`), where
`API_TOKEN` is a Worker secret:

```
npx wrangler secret put API_TOKEN
```

The gate fails closed, mirroring lab-ops-hub (#441): if the secret is
unset the Worker returns 503 for every container route, and an
unauthenticated request returns 401 before any container starts. Do not
deploy without setting the secret — and do not remove the gate: before
#955 this Worker forwarded `/probe` to the crawler with no auth at all.

## Crawler image — no local copy (#955)

There is deliberately no `image/` directory in this package any more.
The old `image/app.py` was a stale, pre-hardening copy of the crawler
(it fetched any caller-supplied URL, `file://` included, with no SSRF
policy), and `image/container-image-v4.nix` duplicated the production
recipe except for that stale copy. CrawlerProbe now uses the production
image directly: `lab-ops-hub-crawlercontainer:v5`, built by
`pkgs/lab-ops-hub/container-image.nix` from the hardened
`pkgs/lab-ops-hub/container/app.py` (`validate_crawl_url`: public
http(s) only, no localhost/private/non-global targets, redirect targets
re-validated). Rebuild/repush that image from pkgs/lab-ops-hub if the
crawler changes; never fork a copy into this package again.

Findings (full story in pkgs/lab-ops-hub README, "Containers: FIXED"):
the platform and the `lite` type were fine; the Nix v3 image shape
(relative Cmd, no PATH, no shell) and the Oct-20-created container
application were both broken. The fixed-shape (v4, now v5 in
pkgs/lab-ops-hub) crawler image recipe is what the probe runs.

## Tests

The Python suite imports the production crawler validator from
`pkgs/lab-ops-hub`; install its pinned runtime dependency before running:

```
python3 -m pip install -r ../lab-ops-hub/container/requirements.txt
npm test   # python3 -m unittest discover -s test -p "test_*.py"
```

`npm test` discovers and runs all three Python `unittest` suites under `test/`:

- `test/test_probe_hardening.py` (`#955`) — pins the production crawler validator SSRF refusals (`file://`, loopback, private-IP, and redirect-to-private targets), ensures no stale crawler copy exists in this package, checks `CrawlerProbe` references `:v5`, and verifies the fail-closed `API_TOKEN` gate precedes every container forward.
- `test/test_name_decode.py` (`#2720`) — verifies `/name/<name>` wraps `decodeURIComponent` in a guarded `try`/`catch` returning HTTP `400` on malformed percent-encoding while leaving valid names and `401`/`503`/`/worker-marker` paths unchanged.
- `test/test_version_route.py` (`#15793`) — verifies `GET /version` sits ahead of the `API_TOKEN` gate, returns `{ok, service, version}` from `env.VERSION` with `"unknown"` fallback, rejects non-`GET` with HTTP `405`, and confirms both `deploy.mjs` and the shared versions-release workflow stamp `VERSION`.

## CI & Release Workflows

- **Nightly tests (`.github/workflows/cf-container-hello.yml`):** runs
  `npm test` (with `pkgs/lab-ops-hub/container/requirements.txt`) daily at
  `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (`#1439`, `#17379`;
  tracked in `doc/fleet-schedule-registry.md` Surface 4).
- **Deployment config (`cloudflare.config.ts` & `wrangler.jsonc`):**
  `cloudflare.config.ts` mirrors `wrangler.jsonc` for the repository-pinned
  `cf` CLI (defining the `HelloContainer`, `CrawlerProbe`, and `HelloLite`
  containers and SQLite Durable Object exports, and stamping `VERSION` from
  `process.env.GITHUB_SHA ?? "unknown"`).
- **Automatic release (`.github/workflows/cf-container-hello-deploy.yml`):**
  triggers on `main` pushes touching `pkgs/cf-container-hello/**` or
  `.github/workflows/cf-container-hello-deploy.yml`, plus `workflow_dispatch`,
  delegating to `.github/workflows/cf-worker-versions-release.yml`.
- **Cron triggers:** none declared in `wrangler.jsonc` or
  `cloudflare.config.ts`.
