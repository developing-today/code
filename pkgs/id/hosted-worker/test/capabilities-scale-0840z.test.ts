import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  CAPABILITIES_SCHEMA,
  CF_ERROR_R2_FEDRAMP_ACCESS_DENIED,
  CF_ERROR_WFP_NOT_ENABLED,
  buildCapabilitiesReport,
  classifyCloudflareError,
  handleCapabilitiesRequest,
} from "../src/capabilities.ts";
import { FailClosed } from "../src/routing.ts";

describe("capabilities: classifyCloudflareError precedence and safety", () => {
  it("prioritizes HTTP 429 and 5xx as retryable transient_http over entitlement codes", () => {
    const rateLimited = classifyCloudflareError({ status: 429, code: CF_ERROR_WFP_NOT_ENABLED });
    assert.equal(rateLimited.kind, "transient_http");
    assert.equal(rateLimited.retryable, true);
    assert.equal(rateLimited.entitled, true);
    assert.equal(rateLimited.reason, "rate_limited");

    const serverErr = classifyCloudflareError({ statusCode: 503, errors: [{ code: 10003, message: "ignored" }] });
    assert.equal(serverErr.kind, "transient_http");
    assert.equal(serverErr.retryable, true);
    assert.equal(serverErr.reason, "upstream_5xx");
  });

  it("classifies WFP 10121 and R2 FedRAMP 10003 as non-retryable unentitled", () => {
    const wfp = classifyCloudflareError({ errors: [{ code: CF_ERROR_WFP_NOT_ENABLED, message: "not enabled" }] });
    assert.equal(wfp.kind, "wfp_unentitled");
    assert.equal(wfp.retryable, false);
    assert.equal(wfp.entitled, false);
    assert.equal(wfp.cfCode, CF_ERROR_WFP_NOT_ENABLED);
    assert.equal(wfp.reason, "wfp_not_enabled");

    const fedramp = classifyCloudflareError(new Error('upstream failed with "code": 10003'));
    assert.equal(fedramp.kind, "fedramp_unentitled");
    assert.equal(fedramp.retryable, false);
    assert.equal(fedramp.entitled, false);
    assert.equal(fedramp.cfCode, CF_ERROR_R2_FEDRAMP_ACCESS_DENIED);
    assert.equal(fedramp.reason, "r2_fedramp_access_denied");
  });

  it("maps FailClosed, 401/403, network/timeout errors, and unknown fallbacks cleanly", () => {
    const fc503 = classifyCloudflareError(new FailClosed(503, "custom_unconfigured", "missing binding"));
    assert.equal(fc503.kind, "configuration");
    assert.equal(fc503.retryable, false);
    assert.equal(fc503.reason, "custom_unconfigured");

    const fc403 = classifyCloudflareError(new FailClosed(403, "caller_denied", "forbidden"));
    assert.equal(fc403.kind, "auth_or_permission");
    assert.equal(fc403.entitled, false);

    const auth401 = classifyCloudflareError({ status: 401 });
    assert.equal(auth401.kind, "auth_or_permission");
    assert.equal(auth401.reason, "unauthorized");

    const timeout = classifyCloudflareError(new Error("socket hang up during upstream request"));
    assert.equal(timeout.kind, "transient_network");
    assert.equal(timeout.retryable, true);

    const unknown = classifyCloudflareError({ message: "opaque failure" });
    assert.equal(unknown.kind, "unknown");
    assert.equal(unknown.retryable, false);
  });
});

describe("capabilities: buildCapabilitiesReport and handleCapabilitiesRequest", () => {
  it("reports fail_closed on empty env with known entitlement codes and applies observedErrors", () => {
    const report = buildCapabilitiesReport(
      {},
      {
        hasPrimaryUserNamespace: false,
        observedErrors: {
          tenant_workers: { code: CF_ERROR_WFP_NOT_ENABLED },
          queues: { status: 429 },
        },
      },
    );
    assert.equal(report.schema, CAPABILITIES_SCHEMA);
    assert.equal(report.overall, "fail_closed");
    assert.equal(report.fail_closed, true);
    assert.equal(report.available_jurisdictions.length, 0);
    assert.equal(report.bindings.tenant_workers.status, "unentitled");
    assert.equal(report.bindings.tenant_workers.cf_error_code, CF_ERROR_WFP_NOT_ENABLED);
    assert.equal(report.bindings.queues.status, "transient_error");
    assert.equal(report.bindings.queues.retryable, true);
    assert.equal(report.jurisdictions.fedramp.user_blobs.known_entitlement_code, CF_ERROR_R2_FEDRAMP_ACCESS_DENIED);
  });

  it("handles GET, HEAD, and rejects non-GET/HEAD with 405 and no-store", async () => {
    const getRes = handleCapabilitiesRequest(
      new Request("https://hosted.example/v1/capabilities", { method: "GET" }),
      {},
      { hasPrimaryUserNamespace: false },
    );
    assert.equal(getRes.status, 200);
    assert.equal(getRes.headers.get("cache-control"), "no-store");
    const body = (await getRes.json()) as { schema: string; overall: string };
    assert.equal(body.schema, CAPABILITIES_SCHEMA);
    assert.equal(body.overall, "fail_closed");

    const headRes = handleCapabilitiesRequest(
      new Request("https://hosted.example/v1/capabilities", { method: "HEAD" }),
      {},
      { hasPrimaryUserNamespace: false },
    );
    assert.equal(headRes.status, 200);
    assert.equal(await headRes.text(), "");

    const postRes = handleCapabilitiesRequest(
      new Request("https://hosted.example/v1/capabilities", { method: "POST" }),
      {},
      { hasPrimaryUserNamespace: false },
    );
    assert.equal(postRes.status, 405);
    assert.equal(postRes.headers.get("allow"), "GET, HEAD");
  });
});
