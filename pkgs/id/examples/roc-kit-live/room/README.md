# Run a live game

Extract the room ZIP into a fresh folder. From that folder, use the Wrangler
4 CLI with Node 22 or later for a local preview.

```sh
wrangler dev --local --ip 127.0.0.1 --port 8787
```

Open [the course](http://127.0.0.1:8787/try/live/). Choose **Start solo** to play
alone or **Download** for an offline HTML copy. To check the local Durable
Object, choose **Cloud room**, copy the link into a private window and select
**Join cloud room**. Both seats must join before the timer starts.

**Pair tabs** uses two visible windows in one browser profile. **Iroh peer**
connects two browsers through a relay. Keep the inviting window active. A
loopback link only works on the same machine. Other devices need an HTTPS
origin they can both reach. Only choose Iroh to opt into relay traffic.

The Worker uses one ephemeral room per app and invitation. Treat links as
private. Anyone with the link can take an open seat. Rooms close when empty
or after 30 minutes. Refreshing both clients loses the run.

The ZIP includes the Worker, a Durable Object migration, static assets and
the Iroh license notices. It contains no account settings or credentials.
Review the generated service name and bindings before using a Cloudflare
account. Building the archive and running locally leave production unchanged.
To change rules or visuals, edit the source project and build the room again.

## Runtime and ABI contract

The room Worker ([`worker.mjs`](worker.mjs), configured by [`wrangler.jsonc`](wrangler.jsonc) with
`compatibility_date` `2026-10-01`, `preview_urls: false`, and `run_worker_first: true`) serves static
assets through the `ASSETS` binding and routes live room traffic to the
`GameRoom` Durable Object (`ROOMS` binding, migrated via
`new_sqlite_classes: ["GameRoom"]`). `GameRoom.fetch` passes the bundled
import-free `wasm32` guest module (`./public/try/live/game.wasm`, compiled
against [`../../roc-web-wasm/platform.roc`](../../roc-web-wasm/platform.roc) and the
[`roc-web-wasm` ABI v1](../../roc-web-wasm/ABI.md)) into
`serveLive(this, request, game)` so both browser clients (via
[`../../roc-web-wasm/web/runtime.mjs`](../../roc-web-wasm/web/runtime.mjs)) and the Durable
Object execute the same deterministic `web_*` guest boundary (14 `web_*`
exports plus linear `memory`, with `web_abi_version() -> 1`, distinct from the
16-export Plaza `plaza_*` ABI in [`../../roc-world/ABI.md`](../../roc-world/ABI.md)).
Capability negotiation via `web_wants` (governed by
[`WANTS_PROTOCOL.md`](../../../crates/id-caps/WANTS_PROTOCOL.md) and
[`ABI.md#capability-protocol`](../../roc-world/ABI.md#capability-protocol)) is not
exposed to room guests. Static `.wasm` assets are served with
`Content-Type: application/wasm`, `Cache-Control: private, no-store`,
`Referrer-Policy: no-referrer`, `X-Content-Type-Options: nosniff`, and a CSP
enabling `'wasm-unsafe-eval'` for `'self'` scripts.

## Schedule & CI registry alignment

- **Worker cron triggers:** none (`wrangler.jsonc` for `id-live-__KIT_APP_ID__` declares no `triggers.crons`, serving static `ASSETS` and ephemeral `GameRoom` Durable Object sessions that close when empty or after 30 minutes). Because this template is not a scheduled fleet Worker, it has no Surface 7 row in [`doc/fleet-schedule-registry.md`](../../../../../doc/fleet-schedule-registry.md).
- **Peer stdio boundary:** Distinct from the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../../roc-stdio/platform.roc`](../../roc-stdio/platform.roc)), which does not run a Cloudflare Durable Object or emit browser Wasm records.
- **Workspace CI & exchange contracts:** Repository validation runs via [`.github/workflows/id-check.yml`](../../../../../.github/workflows/id-check.yml) (`id`, `41 8 * * *` / `08:41 UTC` + `workflow_dispatch`, per-job timeouts `5`–`60` min) and [`.github/workflows/id-roc-game.yml`](../../../../../.github/workflows/id-roc-game.yml) (`id roc game`, `17 7 * * *` / `07:17 UTC` + `workflow_dispatch`, per-job timeouts `5`–`180` min); flat `r3` patch handoff is governed by the [Patch-Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md).
