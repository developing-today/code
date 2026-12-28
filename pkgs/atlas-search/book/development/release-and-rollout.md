# Release and rollout

Source: `home/common/default.nix` and `pkgs/atlas-search/worker/README.md`, `pkgs/atlas-search/worker/package.json` and `pkgs/atlas-search/worker/cloudflare.config.ts` in https://github.com/developing-today/code/blob/main/pkgs/atlas-search/worker/README.md — provenance only; this chapter is complete without following it.

Atlas ships as three artefacts on three different paths: the Rust
package (built by Nix, run on the laptop), the service (that package,
run as a systemd user service — through the fleet binary, as explained
below), and the Cloudflare Worker (deployed through the `cf` versions
flow). A change is shipped when every artefact it touches has moved and
been verified in place — not when its pull request merges. The build
itself is [Building and testing](building.md); running the result day to
day is [Running the service and the Worker](../operations/services.md).

## The merge rule

- **CI runs on `main` only.** The Atlas workflows are nightly plus
  dispatch (their actual triggers are stated in
  [Building and testing](building.md)); they are the main-tier safety
  net, not a merge gate, and no pull request waits on them.
- **Merge when verified.** A change merges when its verification —
  local tests, the laptop build, the smoke checks its surface demands —
  has actually run and passed. Finished pull requests do not sit open:
  not merged is not done. A red main after a merge is fixed forward or
  reverted, in the same working session that discovers it.

## The laptop package and the service restart

1. **Build the package** from current `main`:

   ```sh
   nix build path:./pkgs/atlas-search
   ```

   The crane split means a source-only change rebuilds the workspace
   crates, not the dependency tree; the build's check phase runs the
   test suite and its install check runs the smoke script, so a green
   build is already a tested artefact.

2. **Deploy through home configuration.** The service package is
   `pkgs.callPackage ../../pkgs/atlas-search { … }` in
   `home/common/default.nix`, with the toolchain read from
   `pkgs/atlas-search/rust-toolchain.toml`. A home-manager switch is
   what puts the new package in place; nothing is copied into position
   by hand.
3. **Restart the service.** The unit is the systemd **user** service
   `atlas-search.service`: `Restart = on-failure`, `RestartSec = 3`,
   wanted by `default.target`, configuration from
   `~/.local/state/atlas-search/service.json` (mode 0600, written by
   `atlas-search init`). The restart shape is therefore:

   ```sh
   systemctl --user restart atlas-search.service
   ```

4. **Know which binary you just restarted.** The unit's `ExecStart` is
   selected by the home-manager flag `atlasSearchServeViaFleet`, which
   is `true` today: the live service runs **`fleet serve search`** —
   the serve half rehomed into the fleet-search crate (#5604) — not
   `atlas-search serve`. Setting the flag `false` re-points the unit
   at the standalone binary; the unit name, the configuration, the
   port (loopback `127.0.0.1:18760`) and the wire are unchanged, so
   rollback of the serving binary is a single re-point and a restart.
   `init` and `fetch-model` stay on the standalone `atlas-search` in
   both shapes. Debugging "the service" against the standalone binary's
   serve path is debugging the rollback, not the live service.
5. **Verify in place, by surface.** `GET /health` on the loopback port
   answers without auth — `{status: "ok", embedder_state,
queue_depth, …}` — and the embedder state must reach ready; then one
   real search through the surface the change touched (the CLI, the
   service, or `fleet search`), checked against what the change was
   supposed to do. A version string alone is not verification.

Exposure does not change at rollout time: the service binds loopback
only, and its tailnet exposure is a `tailscale serve` mapping created
imperatively in front of it. A rollout that needs a new listener, a new
port or a public route is not a rollout — it is a design change, and it
goes through a design record first.

## The Worker deploy

The Worker does **not** deploy via `wrangler deploy`. `wrangler.toml`
drives local development, tests, and D1 migrations; the deploy source of
truth is `cloudflare.config.ts`, and main-push releases use the Atlas
programme workflow `.github/workflows/atlas-search-worker-deploy.yml`:

1. **Test and migrate.** The workflow runs the Worker typecheck and test
   suite, then applies the pending `atlas-hot-cache` D1 migrations.
2. **Create a version** with the pinned `cf workers versions create`,
   uploading a mode-0600 secrets file assembled from fleet secrets by
   name: `atlas.search-worker-gate-token`,
   `atlas.search-cf-worker-token`,
   `cloudflare.access-atlas-search-client-id`, and
   `cloudflare.access-atlas-search-client-secret`. No secret value lands
   in a config file or the Nix store.
3. **Verify bindings** on that version: the `QUERY_CACHE` Durable
   Object, `SERVICE_BASE`, the exact `HOT_CACHE` D1 binding and
   `HOT_CACHE_ENABLED`, `VERSION` (#15793), `CF_VERSION_METADATA`
   (#18610), all four required secret names, and any configured
   optional MCP secrets (`AGENT_TOKENS`, `AGENT_POLICY`; #8625, #16880).
4. **Stage and gate.** The workflow keeps the previous version at 100%,
   stages the candidate at 0%, and requires the candidate's `/version`
   endpoint to report the exact merge SHA through a version override.
   Only then does it promote the candidate to 100%.
5. **Verify and record.** `/health` and normal `/version` must answer for
   the promoted commit; the workflow records upload and promotion in
   `atlas_versions` and updates `workers.json`. A failed gate restores
   the previous version and never promotes the candidate.

   The recording is the Worker's `record-deploy` script (G4, #18610;
   design #9099 §6.1), run by the deploy step once per upload, promotion
   and rollback: `bun run record-deploy -- --version-id <id> --commit
<sha> --event upload --tag git-<sha12>`, and again with `--event
promotion` after the promotion. Each run appends one `worker` row to
   the `atlas_versions` table in the `atlas-hot-cache` D1 database —
   kind `worker`, name `atlas-search`, version the Cloudflare version
   id, digest the SHA-256 of
   `worker<TAB>atlas-search<TAB><version-id><TAB><commit>`, and the
   commit, tag, event and rollback-of detail as JSON in `source` — via
   `wrangler d1 execute`; the row is the one
   `VersionRegistry.recordWorkerDeploy` builds in
   `src/version_registry.ts`.

6. **Rollback** remains a new deployment at the previous version id, and
   is recorded the same way with `--event rollback --rollback-of
<version rolled back from>` (a rollback recording without
   `--rollback-of` is rejected).

The D1 `database_id` is the provisioned Atlas database
`38a3e95d-163b-49f9-abf4-eeea4cf77cbb` in both config files. The
automatic Worker release applies pending migrations before upload; a
release that omits `HOT_CACHE` or its version registry table fails before
promotion.

## The flag posture

New paths land **flag-off**, and stay off until their own change turns
them on. The standing examples:

- **The D1 hot cache's master flag**, `HOT_CACHE_ENABLED`, is committed
  as `"false"` in both Worker config files. Only the literal string
  `"true"` enables it, and the store also requires the `HOT_CACHE`
  binding to be present. State the current truth precisely when you
  touch it: in the code as it stands, nothing in the request path calls
  the hot-cache store at all, so the flag today changes no behaviour
  either way — its read-path integration is follow-on work (#13105),
  and landing that integration flag-off is the pattern to copy.
- **The service itself landed inert**: in its step 5 the systemd unit
  was declared with no `Install` section, so it could not auto-start;
  the `Install` section arrived at the step-6 cutover. A new service
  role follows the same shape — declared, inert, enabled by a separate
  deliberate change.
- **Experimental search paths are off by default**: the shard
  fan-out behind the EXPERIMENTAL `--shards` flag is the CLI-side
  example. Off by default is the correct posture for a path whose
  evidence is still being gathered.

The rule for a new flag: name it, state its default as a literal value
in [Configuration and environment](../reference/configuration.md),
default it to off, and make the enabling change a separate, verifiable
step from the landing change.

## Rollout checklist

1. Merged to `main` when verified; main-tier CI watched after the merge.
2. Package built from `main`; service restarted; `/health` ok and the
   embedder ready; one real search per touched surface.
3. Worker, if touched: Atlas's main-push release stages a `cf`-created
   version at 0%, checks its exact `/version` commit through an override,
   promotes only after the gate, and reads back `/health` plus the deploy
   registry. A failed gate restores the previous version to 100%.
4. Flags: every new path landed off; every enabling is its own step.
5. This book updated in the same change — including this chapter, if
   the rollout shape itself moved.
