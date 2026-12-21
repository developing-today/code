// TENANCY_D1 persistence oracle: committed append-only events survive a
// store restart, exact mutation replay is idempotent, stale revisions do
// not write, and the latest membership/owner event controls authorization.

import assert from "node:assert/strict";
import { test } from "node:test";
import { D1KvTenancyStore } from "../src/d1-kv-tenancy.ts";
import { MembershipMutationError } from "../src/membership.ts";
import { MembershipBackedTenancyDirectory } from "../src/tenancy.ts";
import { withRestartableDb } from "./d1-double.ts";

const BINDING_A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BINDING_B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

const T1 = "2026-12-05T00:00:00.000Z";
const T2 = "2026-12-05T00:01:00.000Z";

test(
  "TENANCY_D1 keeps membership and ownership audits append-only and current after restart",
  withRestartableDb(async (restart) => {
    let db = restart();
    let store = new D1KvTenancyStore(db);
    const directory = new MembershipBackedTenancyDirectory(
      {
        async resolveSubject() {
          return null;
        },
        async findServiceToken() {
          return null;
        },
        async lookupGroupMembership() {
          return null;
        },
      },
      store,
    );
    const add = {
      mutationId: "member-add-1",
      actorBindingId: BINDING_A,
      subjectBindingId: BINDING_B,
      groupId: "Repo-Code",
      operation: "add" as const,
      revision: 1,
      recordedAt: T1,
    };
    assert.deepEqual(await store.appendMembership(add, 0), { ...add, groupId: "repo-code" });
    assert.equal((await store.lookupGroupMembership(BINDING_B, "repo-code"))?.active, true);
    assert.equal((await directory.lookupGroupMembership(BINDING_B, "repo-code"))?.active, true);

    // The server timestamp may differ on a retry; the mutation's signed
    // payload still identifies the same operation and returns the first row.
    assert.deepEqual(await store.appendMembership({ ...add, recordedAt: T2 }, 0), { ...add, groupId: "repo-code" });
    await assert.rejects(
      store.appendMembership({ ...add, operation: "remove", recordedAt: T2 }, 0),
      (error: unknown) => error instanceof MembershipMutationError && error.code === "conflict",
    );
    await assert.rejects(
      store.appendMembership({ ...add, mutationId: "member-stale", revision: 1, recordedAt: T2 }, 0),
      (error: unknown) => error instanceof MembershipMutationError && error.code === "stale_revision",
    );

    const remove = { ...add, mutationId: "member-remove-2", operation: "remove" as const, revision: 2, recordedAt: T2 };
    await store.appendMembership(remove, 1);
    const owner = {
      mutationId: "owner-assign-1",
      actorBindingId: BINDING_A,
      registry: "fleet",
      namespace: "build",
      ownerBindingId: BINDING_B,
      operation: "assign" as const,
      revision: 1,
      recordedAt: T1,
    };
    await store.appendNamespaceOwnership(owner, 0);
    assert.equal((await store.lookupNamespaceOwner("fleet", "build"))?.active, true);

    db = restart();
    store = new D1KvTenancyStore(db);
    const membership = await store.lookupGroupMembership(BINDING_B, "repo-code");
    assert.deepEqual(membership, {
      bindingId: BINDING_B,
      groupId: "repo-code",
      active: false,
      revision: 2,
      recordedAt: T2,
    });
    const ownerRemove = {
      ...owner,
      mutationId: "owner-revoke-2",
      operation: "revoke" as const,
      revision: 2,
      recordedAt: T2,
    };
    await store.appendNamespaceOwnership(ownerRemove, 1);
    assert.deepEqual(await store.lookupNamespaceOwner("fleet", "build"), {
      registry: "fleet",
      namespace: "build",
      ownerBindingId: BINDING_B,
      active: false,
      revision: 2,
    });
    const membershipRows = db.db
      .prepare("SELECT mutation_id, actor_binding_id, subject_binding_id FROM kv_membership_events ORDER BY revision")
      .all();
    assert.deepEqual(
      membershipRows.map((row: Record<string, unknown>) => row["mutation_id"]),
      ["member-add-1", "member-remove-2"],
    );
    assert.ok(membershipRows.every((row: Record<string, unknown>) => row["actor_binding_id"] === BINDING_A));
    const ownerRows = db.db.prepare("SELECT mutation_id FROM kv_namespace_ownership_events ORDER BY revision").all();
    assert.deepEqual(
      ownerRows.map((row: Record<string, unknown>) => row["mutation_id"]),
      ["owner-assign-1", "owner-revoke-2"],
    );
  }),
);
