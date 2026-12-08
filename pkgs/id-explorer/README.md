# id-explorer — the `id` web interface on Cloudflare

The browser UI for `id` (pkgs/id, WEB.md) deployed on the fleet
Cloudflare account as a **Worker + Container**: a thin Worker
(`src/index.ts`) forwards every request to one Cloudflare Container
running the `id` binary built with `--features web`. It is a server,
not a static site — Pages cannot host it.

- URL: https://id-explorer.developing-today.workers.dev
- Image: `registry.cloudflare.com/234b866b99ce2b142d7963d8d139cbfa/id-explorer:v1`
  (the tag lives in `wrangler.jsonc` and in the deploy workflow's
  `IMAGE_TAG`; move both together)
- The container runs its **own node identity and data dir** (`/data`
  in the image's entrypoint). It is a fresh public-network node with
  a browser UI — never a copy of, or a window into, any operator's
  node data.

## Auth

The id web security layer's token gate is the control (pkgs/id
WEB.md, "Security Layer"):

- The token is a Worker secret, `ID_WEB_TOKEN`. The Worker passes it
  to the container as the container's `ID_WEB_TOKEN` env var, which
  the `id` CLI reads natively; it also **fails closed (503) before
  starting any container** while the secret is unset, so a deploy
  that forgets the secret exposes nothing.
- The token value lives in the vault under the name
  `id-explorer.web-token` (never in this repo). Sign in by opening
  `https://id-explorer.developing-today.workers.dev/?token=<token>`
  once; the server sets the `id_token` cookie and redirects to the
  clean URL.
- `--web-cookie-secure` is set in the image entrypoint: it declares
  the Worker's HTTPS termination in front of the plain-HTTP
  listener, which the security layer's Origin check requires, and
  marks the session cookie `Secure`.
- `POST /v1/runs` and the session surfaces refuse proxied requests
  by design (loopback clients only), so they stay unreachable
  through the Worker.

## Persistence — read this before trusting the node

Cloudflare Container disks are **ephemeral**: `/data` does not
survive a container restart (sleep, redeploy, platform move). The
node's identity and store reset with it. Treat this deployment as a
demo/explorer node whose contents are disposable; anything that
matters must live on a node with a real disk. `sleepAfter` is 10
minutes in `src/index.ts`.

## Deploy

Image and Worker releases run through GitHub Actions
(`.github/workflows/id-explorer-deploy.yml`): the image is built in
Actions (no sandbox/laptop builds) and pushed to the account
registry, then the Worker is released with `deploy.mjs`. The
workflow runs on changes to this package and on manual dispatch;
changes under pkgs/id alone do not refresh the shipped binary —
dispatch the workflow to pick up a newer `id`.

By hand (same steps the workflow runs):

```bash
.github/workflows/id-explorer-deploy.yml   # dispatch: build + push + deploy
pkgs/id-explorer/deploy.sh                 # Worker only (wrangler deploy)
pkgs/id-explorer/deploy.sh secret          # (re)set the ID_WEB_TOKEN secret
pkgs/id-explorer/deploy.sh status          # what /version and /worker-marker answer
```

`deploy.sh` resolves the Cloudflare token by name
(`cloudflare.api-token-account-wide`) and the web token by name
(`id-explorer.web-token`) at run time; no secret is printed or
written to disk.

## Layout

- `Dockerfile` — multi-stage: Bun builds the web assets, Cargo
  builds `id --features web` (rustup honours pkgs/id's
  `rust-toolchain.toml`), slim runtime with the house image shape
  (absolute entrypoint, explicit PATH, bash + coreutils).
- `src/index.ts` — the Worker and the `IdExplorerContainer`
  Durable Object class.
- `wrangler.jsonc` — Worker + container + Durable Object wiring.
- `deploy.mjs` / `deploy.sh` — the release verbs (strict command
  line, #3352 pattern from pkgs/cf-container-hello).

## Target architecture — hosted multi-tenant explorer (Drew, 2026-12-07)

This deployment is **phase 1**: a single-tenant container running a
stock `id` node, token-gated. Drew's product spec for the service
this becomes (recorded 2026-12-07; the follow-up design issue under
the ID programme epic carries the spec in full):

- The server partitions all data by user ID (multi-tenant).
- A new browser connection gets a random identity stored in a
  cookie (anonymous-first accounts).
- Anyone can access all PUBLIC id items.
- Each user gets PRIVATE storage up to 20 GB.
- Accounts can be MERGED (e.g. an anonymous cookie account merged
  into a signed-in account).
- SSO sign-in attaches to accounts: Google first, other providers
  later.

Phase 1 is deliberately shaped so the multi-tenant service can
replace the single-tenant container **without a URL change**: the
public name is the Worker (`id-explorer` on workers.dev), not the
container; the container behind it is disposable and holds no data
of record; no phase-1 state needs migrating (the node is fresh and
ephemeral by design). The multi-user service is a separate design +
build under the ID programme — it is not built into this deployment.

## Deployment record

- 2026-12-07: first deployment. (Filled in on the landing PR with
  the deployed commit, image digest, and the outside verification
  results.)
