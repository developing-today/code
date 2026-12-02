# U6 registry-backed non-PM Worker release inventory

**Date:** 2026-12-02

**Tracking issue:** [#18339](https://github.com/developing-today/code/issues/18339), U6 of [#14134](https://github.com/developing-today/code/issues/14134)

**Registry snapshot:** `pm-stack/platform/workers.json` at `09ddc2bac7e8a7d4fceba16d9e55c8c94b89ed03`

## Method and limits

Read every `workers.json` row, the workflow named by each in-service row, and the Worker deploy entry point where the registry's `next` field named one. Compare workflow trigger modes and promotion steps in the repository. This is a source inventory, not a live status probe of every Cloudflare deployment. The #18339 first acceptance criterion is satisfied when this record is merged and linked from the issue.

## Registry counts and scope

At the snapshot, `workers.json` has 24 entries: 20 `in service`, 4 `not deployed`; 18 in-service rows say `deploy: actions` and 2 say `deploy: by hand`. Six in-service rows belong to PM Workers owned by #14107 and are excluded from U6. That leaves 14 active non-PM Workers in U6's stated scope.

The `pm-stack/platform/README.md` count from 2026-11-30 was stale (19 in service, 5 not deployed, 17 Actions). This PR updates it to this snapshot's 20 in service, 4 not deployed, 18 Actions, and 2 by hand. By-hand rows do not receive an automatic `lastDeployedCommit` update.

## Active non-PM release paths

| Worker | Registry path and release metadata | Current release path | U6 status |
| --- | --- | --- | --- |
| `github-ci` | `pkgs/github-ci/worker`; `github-ci-worker-deploy.yml` | Main push and manual dispatch. Merged U6 slices now test, stage at 0%, verify the version-overridden `/version` response equals the commit, promote, and record the workflow. Production runs #46862439118 and #46863493983 verified this path. | Gate complete for this Worker. |
| `message-bridge` | `pkgs/message-bridge/worker`; `message-bridge-deploy.yml` | Main push and manual dispatch; Nix builds/tests, then `deploy.mjs --code-only` uploads and deploys a version and checks health with rollback support. The current flow changes traffic before the health check; it does not stage the candidate at 0% and verify the exact commit first. | Automatic trigger exists; staged commit gate remains. |
| `d1-gateway` | `pkgs/d1-gateway/worker`; `d1-gateway-deploy.yml` | Main push and manual dispatch; Nix builds/tests, then `deploy.sh` uploads and deploys at 100% before checking `/health`'s Cloudflare version id (not the merge SHA). A failed deploy health check exits without restoring the previous version. | Automatic trigger exists; fail-closed staged gate is the next slice. |
| `fleet-hosted` | `pkgs/fleet/hosted-worker`; `cf-worker-versions-release.yml` | Manual `workflow_dispatch` through the shared versions release. Existing Workers use the U6 helper's 0%-candidate and exact-commit gate. | Automatic main trigger remains. |
| `cold-store-rehydrator` | `pkgs/cold-store-reaper/worker`; `cf-worker-versions-release.yml` | Manual `workflow_dispatch` through the shared versions release; the bundle build runs before release. | Automatic main trigger remains. |
| `fleet-git-rehost` | `infra/github-backup/rehost/worker`; registry says `cf-worker-versions-release.yml` | The shared release workflow is manual. The same registry row's `next` field also names `deploy.sh` and a backup-laptop publisher; that script calls direct `wrangler deploy`. This is a conflicting release-path record and an alternate manual path. | Reconcile both paths; retain no direct deploy route after automation is verified. |
| `lab-ops-hub` | `pkgs/lab-ops-hub`; `cf-worker-versions-release.yml` | Manual `workflow_dispatch` through the shared versions release. | Automatic main trigger remains. |
| `cf-container-hello` | `pkgs/cf-container-hello`; `cf-worker-versions-release.yml` | Manual `workflow_dispatch` through the shared versions release. | Automatic main trigger remains. |
| `atlas-search` | `pkgs/atlas-search/worker`; `deploy: by hand`, no workflow | The registry calls this a named Atlas exception to the Cloudflare-first shared release; its package still has a direct `npm run deploy`. #18339 excludes PM Workers only, so this active non-PM Worker remains in U6's stated scope. | Needs an Atlas-owned automatic, staged release path; keep its Atlas data bindings and secrets intact. |
| `developing-today-backup` | `infra/github-backup/worker`; `github-backup-worker-release.yml` | Manual two-operation workflow: upload an inactive version, then separately promote a selected version in a protected environment. | Automatic main trigger remains. |
| `pkarr` | `pkgs/pkarr-worker`; `pkarr-worker-deploy.yml` | Manual two-operation workflow with a protected environment, upload receipt, source ancestry check, and separate promote step. | Automatic main trigger remains; preserve provenance checks. |
| `mcpx` | `pkgs/mcpx/worker`; publish + promote workflows | Manual publish uploads an immutable version; a second manual workflow promotes it. | Automatic main trigger remains; preserve provenance checks. |
| `desktop-commander` | `pkgs/desktop-commander/worker`; publish + promote workflows | Manual upload with a protected environment, followed by a separate promotion workflow. | Automatic main trigger remains; preserve secret handling and promotion checks. |
| `muse-agent-handoff` | `scripts/muse/handoff/worker`; upload + promote workflows | Manual staged upload; production upload follows isolated staging smoke, then a separate promotion workflow. | Automatic main trigger remains; preserve the staging gate. |

## PM and not-deployed exclusions

The six PM Workers remain with #14107: `pm-console-edge`, `pm-service`, `pm-dispatch-hosted`, `pm-notify`, `decision-events`, and `voice-line`. The four registry rows marked `not deployed` are `fleet-conductor-hosted`, `id-hosted-worker`, `id-worker-poc`, and `id-d1-journal-poc`; they are not production Workers at this snapshot.

## Next implementation order

1. `d1-gateway`: it already deploys on main, has a version endpoint, and currently promotes before health verification without restoring the previous version on failure.
2. `message-bridge`: keep its build/test and rollback behavior, but verify the candidate at 0% traffic against the exact `/version` commit before promotion.
3. Add automatic main triggers to the shared manual-version workers, one Worker at a time.
4. Migrate the protected upload/promote Workers without discarding artifact provenance or staging safeguards.
5. Reconcile `fleet-git-rehost`'s registry / `deploy.sh` mismatch and give Atlas an Atlas-owned release workflow.

The daily drift census remains the read-only verifier for deployed commit versus `main`; this inventory does not add a second census.
