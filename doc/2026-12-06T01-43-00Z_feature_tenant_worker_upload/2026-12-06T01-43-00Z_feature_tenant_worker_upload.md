# Tenant Worker upload control path (#20353)

Lane: oc-code-08. This bounded slice resumes PR #20358 and supplies the missing production caller of `tenantWorkerBindings`. It does not authorize a route switch.

## Contract

`TenantOpsDO` exposes a platform-only `POST /v1/tenant/worker/upload`. Tenant and D1 identity come from the object's persisted registry row, never the body. The trusted platform configuration supplies a bundled ES module and jurisdiction bucket names. The management token is held only by the uploader and is never included in multipart bindings, journal records or returned proof.

The uploader PUTs the deterministic script name with exactly one D1 binding, its plain-text D1 identity, the script-local UserDO namespace and the jurisdiction's blob bucket. Declarative SQLite `UserDO` exports provision the namespace once and retain it on retry/update. Non-success HTTP/envelope responses or mismatched script identity produce no receipt. Repeated upload uses the same name and bindings; it does not activate the target or publish a readiness record.

Source: [Cloudflare WFP upload API](https://developers.cloudflare.com/api/resources/workers_for_platforms/subresources/dispatch/subresources/namespaces/subresources/scripts/methods/update/) (read 2026-12-06): module uploads use multipart metadata and a named JavaScript ES module part; declarative durable-object exports auto-provision on first deploy and preserve the namespace on subsequent deploys.

## Verified when

Focused remote tests exercise the actual multipart request against a fake Cloudflare API, compare two distinct tenants' exact binding metadata and script URLs, demonstrate deterministic retries, reject invalid/envelope/identity failures without a receipt, and prove the TenantOps route cannot use body-supplied tenant/database IDs or an owner actor. The oracle is the documented upload wire contract plus persisted tenant identity, not successful API invocation alone.

## Remaining safety prerequisite

The source-to-target migration coordinator, full retained metering/residency metadata and a central readiness gate are not implemented by this slice. Existing migration snapshots cover KV, blobs and bridge tables but omit the UserDO `meta` counters/residency. Do not merge the parent routing PR #20331 or claim #20353 complete on the strength of an upload receipt. No production upload/deploy is performed while implementing or testing this slice.
