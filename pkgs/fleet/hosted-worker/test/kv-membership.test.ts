// KV membership admission tests (#19904). Oracle: without the dedicated
// authoritative tenancy backend, the hosted Worker must refuse membership
// mutations before accepting any caller-supplied group data.

import assert from "node:assert/strict";
import { test } from "node:test";
import { dispatch } from "../src/router.ts";
import { openD1KvTenancyStore } from "../src/d1-kv-tenancy.ts";
import { makeHarness, BINDING_B } from "./helpers.ts";
import { withDb } from "./d1-double.ts";

// Keep one signing key/JWKS per issuer in this file. The auth verifier
// caches the fetched JWKS by URI across requests.
const h = await makeHarness();

test("membership mutation fails closed when the authoritative backend is absent", async () => {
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

test(
  "kv-admin membership and namespace-owner mutations append audited TENANCY_D1 events",
  withDb(async (db) => {
    const store = openD1KvTenancyStore(db);
    h.deps.kvTenancyAuthority = store;
    const admin = await h.sign(h.rpPayload({ roles: ["owner", "kv-admin"] }));
    const membership = await dispatch(
      new Request("https://fleet-hosted.test/v1/kv/memberships", {
        method: "POST",
        headers: { authorization: `Bearer ${admin}`, "content-type": "application/json" },
        body: JSON.stringify({
          operation: "add",
          mutation_id: "route-member-add-1",
          binding_id: BINDING_B,
          group_id: "repo-code",
          expected_revision: 0,
        }),
      }),
      h.deps,
    );
    assert.equal(membership.status, 200);
    assert.deepEqual(await membership.json(), {
      mutation_id: "route-member-add-1",
      actor_binding_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      binding_id: BINDING_B,
      group_id: "repo-code",
      operation: "add",
      revision: 1,
      recorded_at: (await store.lookupGroupMembership(BINDING_B, "repo-code"))?.recordedAt,
    });
    assert.equal((await store.lookupGroupMembership(BINDING_B, "repo-code"))?.active, true);

    const owner = await dispatch(
      new Request("https://fleet-hosted.test/v1/kv/namespace-owners", {
        method: "POST",
        headers: { authorization: `Bearer ${admin}`, "content-type": "application/json" },
        body: JSON.stringify({
          operation: "assign",
          mutation_id: "route-owner-assign-1",
          registry: "fleet",
          namespace: "build",
          owner_binding_id: BINDING_B,
          expected_revision: 0,
        }),
      }),
      h.deps,
    );
    assert.equal(owner.status, 200);
    assert.equal(
      ((await owner.json()) as { actor_binding_id: string }).actor_binding_id,
      "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    );
    assert.deepEqual(await store.lookupNamespaceOwner("fleet", "build"), {
      registry: "fleet",
      namespace: "build",
      ownerBindingId: BINDING_B,
      active: true,
      revision: 1,
    });
  }),
);

test(
  "membership and namespace-owner mutations require independent kv-admin authorization",
  withDb(async (db) => {
    h.deps.kvTenancyAuthority = openD1KvTenancyStore(db);
    const ordinary = await h.sign(h.rpPayload());
    const response = await dispatch(
      new Request("https://fleet-hosted.test/v1/kv/memberships", {
        method: "POST",
        headers: { authorization: `Bearer ${ordinary}`, "content-type": "application/json" },
        body: JSON.stringify({
          operation: "add",
          mutation_id: "unauthorized-member-add",
          binding_id: BINDING_B,
          group_id: "repo-code",
          expected_revision: 0,
        }),
      }),
      h.deps,
    );
    assert.equal(response.status, 403);
    assert.equal(((await response.json()) as { error: string }).error, "kv_admin_required");
    assert.equal(await h.deps.kvTenancyAuthority.lookupGroupMembership(BINDING_B, "repo-code"), null);
  }),
);
