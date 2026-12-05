// KV membership admission tests (#19904). Oracle: without the dedicated
// authoritative tenancy backend, the hosted Worker must refuse membership
// mutations before accepting any caller-supplied group data.

import assert from "node:assert/strict";
import { test } from "node:test";
import { dispatch } from "../src/router.ts";
import { makeHarness, BINDING_B } from "./helpers.ts";

test("membership mutation fails closed when the authoritative backend is absent", async () => {
  const h = await makeHarness();
  const admin = await h.sign(h.rpPayload({ roles: ["owner", "kv-admin"] }));
  const response = await dispatch(
    new Request("https://fleet-hosted.test/v1/kv/memberships", {
      method: "POST",
      headers: {
        authorization: `Bearer ${admin}`,
        "content-type": "application/json",
      },
      body: JSON.stringify({
        operation: "add",
        mutation_id: "missing-backend-probe",
        binding_id: BINDING_B,
        group_id: "repo-code",
        expected_revision: 0,
      }),
    }),
    h.deps,
  );

  assert.equal(response.status, 503);
  assert.deepEqual(await response.json(), {
    error: "kv_membership_unavailable",
    message: "authoritative tenancy membership is not configured",
  });
});
