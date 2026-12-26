// Scale, error-classification matrix, and fail-closed diagnostics tests for capabilities
// (Refs #28660, Refs #27686, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  buildCapabilitiesReport,
  CAPABILITIES_SCHEMA,
  CF_ERROR_R2_FEDRAMP_ACCESS_DENIED,
  CF_ERROR_WFP_NOT_ENABLED,
  classifyCloudflareError,
  handleCapabilitiesRequest,
} from "../src/capabilities.ts";
import { FailClosed } from "../src/routing.ts";

test("classifyCloudflareError distinguishes rate limits, 5xx, entitlement codes, FailClosed, auth, and network errors", () => {
  const rateLimited = classifyCloudflareError({ status: 429, message: "Too Many Requests" });
  assert.equal(rateLimited.kind, "transient_http");
  assert.equal(rateLimited.retryable, true);
  assert.equal(rateLimited.entitled, true);
  assert.equal(rateLimited.reason, "rate_limited");

  const upstream503 = classifyCloudflareError({ status: 503, message: "Service Unavailable" });
  assert.equal(upstream503.kind, "transient_http");
  assert.equal(upstream503.retryable, true);
  assert.equal(upstream503.reason, "upstream_5xx");

  const wfp = classifyCloudflareError({
    status: 403,
    errors: [{ code: CF_ERROR_WFP_NOT_ENABLED, message: "Workers for Platforms not enabled" }],
  });
  assert.equal(wfp.kind, "wfp_unentitled");
  assert.equal(wfp.retryable, false);
  assert.equal(wfp.entitled, false);
  assert.equal(wfp.cfCode, CF_ERROR_WFP_NOT_ENABLED);

  const fedramp = classifyCloudflareError({
    status: 403,
    errors: [{ code: CF_ERROR_R2_FEDRAMP_ACCESS_DENIED, message: "Access Denied" }],
  });
  assert.equal(fedramp.kind, "fedramp_unentitled");
  assert.equal(fedramp.retryable, false);
  assert.equal(fedramp.entitled, false);
  assert.equal(fedramp.cfCode, CF_ERROR_R2_FEDRAMP_ACCESS_DENIED);

  const fc503 = classifyCloudflareError(new FailClosed(503, "front_door_auth_unconfigured", "missing config"));
  assert.equal(fc503.kind, "configuration");
  assert.equal(fc503.retryable, false);
  assert.equal(fc503.reason, "front_door_auth_unconfigured");

  const fc403 = classifyCloudflareError(new FailClosed(403, "caller_binding_mismatch", "mismatch"));
  assert.equal(fc403.kind, "auth_or_permission");
  assert.equal(fc403.entitled, false);

  const netErr = classifyCloudflareError(new TypeError("fetch failed"));
  assert.equal(netErr.kind, "transient_network");
  assert.equal(netErr.retryable, true);
});

test("buildCapabilitiesReport fails closed on minimal env and never leaks configured secret values", () => {
  const secretToken = "super-secret-migration-token-99999";
  const callerToken = "super-secret-caller-token-88888";
  const report = buildCapabilitiesReport(
    {
      MIGRATION_OPERATOR_TOKEN: secretToken,
      FRONT_DOOR_CALLERS: JSON.stringify([
        { token: callerToken, bindingId: "ab".repeat(16), jurisdiction: "us" },
      ]),
    },
    {
      hasPrimaryUserNamespace: false,
      observedErrors: {
        tenant_workers: { status: 403, errors: [{ code: CF_ERROR_WFP_NOT_ENABLED }] },
        blobs_fedramp: { status: 403, errors: [{ code: CF_ERROR_R2_FEDRAMP_ACCESS_DENIED }] },
      },
    },
  );

  assert.equal(report.schema, CAPABILITIES_SCHEMA);
  assert.equal(report.overall, "fail_closed");
  assert.equal(report.fail_closed, true);
  assert.equal(report.bindings.tenant_workers.status, "unentitled");
  assert.equal(report.bindings.tenant_workers.cf_error_code, CF_ERROR_WFP_NOT_ENABLED);
  assert.equal(report.jurisdictions.fedramp.user_blobs.status, "unentitled");
  assert.equal(report.jurisdictions.fedramp.user_blobs.cf_error_code, CF_ERROR_R2_FEDRAMP_ACCESS_DENIED);

  const serialized = JSON.stringify(report);
  assert.equal(serialized.includes(secretToken), false);
  assert.equal(serialized.includes(callerToken), false);
});

test("handleCapabilitiesRequest rejects non-GET/HEAD methods and serves JSON schema report", async () => {
  const postRes = handleCapabilitiesRequest(
    new Request("https://hosted.example/v1/capabilities", { method: "POST" }),
    {},
    { hasPrimaryUserNamespace: false },
  );
  assert.equal(postRes.status, 405);

  const getRes = handleCapabilitiesRequest(
    new Request("https://hosted.example/v1/capabilities", { method: "GET" }),
    {},
    { hasPrimaryUserNamespace: false },
  );
  assert.equal(getRes.status, 200);
  const body = (await getRes.json()) as { schema: string; overall: string };
  assert.equal(body.schema, CAPABILITIES_SCHEMA);
  assert.equal(body.overall, "fail_closed");
});
