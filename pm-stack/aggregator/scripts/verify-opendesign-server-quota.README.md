# Verify OpenDesign server-quota adoption (#5060)

From `pm-stack/aggregator`:

```sh
bun run scripts/verify-opendesign-server-quota.ts --expected-active-credential cred_RECORDED_INFERENCE_KEY_ID
```

Record the existing active OpenDesign inference-key credential ID **before** binding.
Deploy a server containing fork opencode#3038 and #3044, then separately bind the existing
session cookie/workspace as `integrationID: opendesign`, `activate: false`,
`value.type: session-cookie`, `value.quotaOnly: true`. This command does none of
those operations. Never activate the quota cookie over the inference key.

Auth discovery matches `gather-quota.ts`: `OPENCODE_AUTH_FILE`, default
`$HOME/.local/state/opencode/service-prod.json`; `OPENCODE_URL`, default
`http://127.0.0.1:13420`. Auth JSON has `password` and optional `username`
(default `opencode`). No secret or response body is printed. All HTTP requests
are GET, with redirects refused. Schema, credentials, provider quota, and a second
credential read are checked. The quota answer must identify the sole marked
inactive cookie, while the recorded key remains active. At least one window
must contain a finite used percentage in 0–100; fetchedAt must be no older than
ten minutes and no more than one minute in the future. Zero usage is valid.

Exit 0: `PASS adoption-ready`. Exit 1: sanitized failed prerequisite. Exit 2:
invalid arguments (before file/network IO). `--help` must appear alone.

The response must expose `credentialId` equal to the marked cookie ID. Fork#3038
adds quota-only credential selection; fork#3044 adds the selected credential ID
to the provider-quota result (merge `8243c533be0532b0507b59b0600b0c908e5cb7e1`).
A server without that attribution will fail `answered-credential` even if upstream
quota succeeds. Check the deployed server revision rather than binding again or
replacing the inference key. Updating the root flake pin prepares deployment;
it does not prove that the running server has adopted the new revision.

This proves server readiness and compatibility with the gatherer's decoder and
keeper-skip policy, **not an actual scheduled gatherer tick**. Separately verify
a scheduled in-process quota refresh in the `pm-aggregator` service logs emits
both `managed-store keeper skipped — OpenCode server answered` and
`quota answered by OpenCode provider API` before retiring any legacy fallback.
The standalone `quota-gatherer.timer` was retired; do not reinstall it to obtain
this evidence. Do not retire the fallback solely because this preflight passes.

See Surface 6 (`PM-core quota refresh (#8570)`) of
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) and
[`pm-stack/aggregator/src/pm-core-scheduler.ts`](../src/pm-core-scheduler.ts)
(`QUOTA_CADENCE_MS`, every 15 minutes plus an immediate refresh at process
start) for the canonical schedule entry and the 2026-12-04 retirement record
of `quota-gatherer.timer`.
