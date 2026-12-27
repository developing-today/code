// Membership source + grant-admission tests (#19904). Oracles are the
// issue's acceptance bullets: membership is keyed by canonical bindingId
// + normalized group id; mutations carry append-only audit evidence and
// are idempotent per mutation id; stale/ambiguous state fails closed;
// grant admission requires kv-admin independently of membership and
// checks current membership and namespace ownership before any grant
// write (evaluateGrantAdmission performs no writes at all).

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  AppendOnlyMembershipLog,
  FixtureNamespaceOwnershipDirectory,
  MembershipMutationError,
  evaluateGrantAdmission,
  type MembershipAuditEvent,
} from "../src/membership.ts";
import { MembershipLookupError } from "../src/tenancy.ts";
import { BINDING_A, BINDING_B, BINDING_C } from "./helpers.ts";

const T1 = "2026-12-04T22:00:00Z";
const T2 = "2026-12-04T22:05:00Z";

function event(overrides: Partial<MembershipAuditEvent> = {}): MembershipAuditEvent {
  return {
    mutationId: "mut-1",
    actorBindingId: BINDING_A,
    subjectBindingId: BINDING_B,
    groupId: "Kv-Operators",
    operation: "add",
    revision: 1,
    recordedAt: T1,
    ...overrides,
  };
}

test("membership oracle: an add event makes the subject a current member, keyed by bindingId + normalized group", async () => {
  const log = new AppendOnlyMembershipLog([event()]);
  const record = await log.lookupGroupMembership(BINDING_B, "kv-operators");
  assert.deepEqual(record, {
    bindingId: BINDING_B,
    groupId: "kv-operators",
    active: true,
    revision: 1,
    recordedAt: T1,
  });
  // Keyed by bindingId only: another binding, or a name-shaped key, is nothing.
  assert.equal(await log.lookupGroupMembership(BINDING_C, "kv-operators"), null);
});

test("membership oracle: a later remove event retires the member and no older add restores it", async () => {
  const log = new AppendOnlyMembershipLog([
    event(),
    event({ mutationId: "mut-2", operation: "remove", revision: 2, recordedAt: T2 }),
  ]);
  const record = await log.lookupGroupMembership(BINDING_B, "kv-operators");
  assert.equal(record?.active, false);
  assert.equal(record?.revision, 2);
  // Replaying the original add is idempotent — it does not resurrect membership.
  log.append(event());
  assert.equal((await log.lookupGroupMembership(BINDING_B, "kv-operators"))?.active, false);
});

test("membership oracle: replaying a mutation id with a different payload is a typed conflict", () => {
  const log = new AppendOnlyMembershipLog([event()]);
  assert.throws(
    () => log.append(event({ operation: "remove" })),
    (error: unknown) => error instanceof MembershipMutationError && error.code === "conflict",
  );
  assert.equal(log.auditEvents().length, 1);
});

test("membership oracle: a stale or repeated revision is refused and the log is unchanged", () => {
  const log = new AppendOnlyMembershipLog([
    event(),
    event({ mutationId: "mut-2", operation: "remove", revision: 2, recordedAt: T2 }),
  ]);
  assert.throws(
    () => log.append(event({ mutationId: "mut-3", revision: 2, recordedAt: T2 })),
    (error: unknown) => error instanceof MembershipMutationError && error.code === "stale_revision",
  );
  assert.equal(log.auditEvents().length, 2);
});

test("membership oracle: malformed events are refused (non-canonical binding, bad revision, non-UTC time)", () => {
  const log = new AppendOnlyMembershipLog();
  for (const bad of [
    event({ actorBindingId: "not-a-binding" }),
    event({ subjectBindingId: "someone@example.com" }),
    event({ revision: 0 }),
    event({ recordedAt: "yesterday" }),
    event({ groupId: "../kv" }),
  ]) {
    assert.throws(() => log.append(bad), MembershipMutationError);
  }
  assert.equal(log.auditEvents().length, 0);
});

test("membership oracle: every accepted mutation leaves append-only audit evidence naming actor, subject, group, operation, revision and time", () => {
  const log = new AppendOnlyMembershipLog([
    event(),
    event({ mutationId: "mut-2", operation: "remove", revision: 2, recordedAt: T2 }),
  ]);
  // Stored events carry the normalized group id.
  assert.deepEqual(log.auditEvents(), [
    event({ groupId: "kv-operators" }),
    event({
      mutationId: "mut-2",
      groupId: "kv-operators",
      operation: "remove",
      revision: 2,
      recordedAt: T2,
    }),
  ]);
});

function admissionSetup() {
  const log = new AppendOnlyMembershipLog([event()]);
  const ownership = new FixtureNamespaceOwnershipDirectory([
    {
      registry: "central",
      namespace: "shared",
      owner_binding_id: BINDING_B,
      active: true,
      revision: 1,
    },
  ]);
  return { log, ownership };
}

const ADMIT_REQUEST = {
  callerBindingId: BINDING_B,
  callerActive: true,
  callerIsKvAdmin: true,
  groupId: "kv-operators",
  registry: "central",
  namespace: "shared",
};

test("admission oracle: an active kv-admin member with a recorded namespace owner is admitted", async () => {
  const { log, ownership } = admissionSetup();
  const decision = await evaluateGrantAdmission(log, ownership, ADMIT_REQUEST);
  assert.equal(decision.admitted, true);
});

test("admission oracle: membership alone never admits — kv-admin is required independently", async () => {
  const { log, ownership } = admissionSetup();
  const decision = await evaluateGrantAdmission(log, ownership, {
    ...ADMIT_REQUEST,
    callerIsKvAdmin: false,
  });
  assert.deepEqual(decision.admitted === false && decision.code, "kv_admin_required");
});

test("admission oracle: an active member and kv-admin who does not own the namespace is refused", async () => {
  const { log } = admissionSetup();
  const nonOwner = new FixtureNamespaceOwnershipDirectory([
    {
      registry: "central",
      namespace: "shared",
      owner_binding_id: BINDING_A,
      active: true,
      revision: 1,
    },
  ]);
  const decision = await evaluateGrantAdmission(log, nonOwner, ADMIT_REQUEST);
  assert.equal(decision.admitted === false && decision.code, "namespace_owner_mismatch");
});

test("admission oracle: an inactive principal, absent member, and removed member are each refused with a typed code", async () => {
  const { log, ownership } = admissionSetup();
  const inactive = await evaluateGrantAdmission(log, ownership, {
    ...ADMIT_REQUEST,
    callerActive: false,
  });
  assert.equal(inactive.admitted === false && inactive.code, "principal_inactive");

  const absent = await evaluateGrantAdmission(log, ownership, {
    ...ADMIT_REQUEST,
    callerBindingId: BINDING_C,
  });
  assert.equal(absent.admitted === false && absent.code, "membership_absent");

  log.append(event({ mutationId: "mut-2", operation: "remove", revision: 2, recordedAt: T2 }));
  const removed = await evaluateGrantAdmission(log, ownership, ADMIT_REQUEST);
  assert.equal(removed.admitted === false && removed.code, "membership_inactive");
});

test("admission oracle: a membership lookup failure refuses closed as membership_unavailable", async () => {
  const { ownership } = admissionSetup();
  const broken = {
    async lookupGroupMembership(): Promise<never> {
      throw new MembershipLookupError("unavailable", "backend down");
    },
  };
  const decision = await evaluateGrantAdmission(broken, ownership, ADMIT_REQUEST);
  assert.equal(decision.admitted === false && decision.code, "membership_unavailable");
});

test("admission oracle: an unknown or inactive namespace ownership record refuses admission", async () => {
  const { log } = admissionSetup();
  const noOwner = new FixtureNamespaceOwnershipDirectory([]);
  const unknown = await evaluateGrantAdmission(log, noOwner, ADMIT_REQUEST);
  assert.equal(unknown.admitted === false && unknown.code, "namespace_owner_unknown");

  const inactiveOwner = new FixtureNamespaceOwnershipDirectory([
    {
      registry: "central",
      namespace: "shared",
      owner_binding_id: BINDING_A,
      active: false,
      revision: 1,
    },
  ]);
  const inactive = await evaluateGrantAdmission(log, inactiveOwner, ADMIT_REQUEST);
  assert.equal(inactive.admitted === false && inactive.code, "namespace_owner_inactive");
});
