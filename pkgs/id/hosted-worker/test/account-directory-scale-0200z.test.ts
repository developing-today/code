// Lane C (0200z) scale and hardening tests for src/account-directory.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  HOSTED_DIRECTORY_ALLOWLISTED_COLUMNS,
  HOSTED_MIGRATION_PHASES,
  HostedAccountDirectory,
  createHostedAccountRecord,
  inventoryLegacyHostedAccount,
  migrationShapeError,
  planDirectoryTransition,
  sameDirectoryRecord,
  updateHostedAccountRecord,
  type HostedAccountRecord,
} from "../src/account-directory.ts";
import { FailClosed, SUPPORTED_JURISDICTIONS } from "../src/routing.ts";

function bindingHex(n: number): string {
  return n.toString(16).padStart(32, "0");
}

function assertFailClosed(fn: () => unknown, code: string, status?: number): void {
  assert.throws(fn, (err: unknown) => {
    if (!(err instanceof FailClosed)) return false;
    if (err.code !== code) return false;
    if (status !== undefined && err.status !== status) return false;
    return true;
  });
}

test("bulk signup scales across all jurisdictions with defensive copy isolation and idempotency", () => {
  const dir = new HostedAccountDirectory();
  const count = 450;

  for (let i = 1; i <= count; i++) {
    const jurisdiction = SUPPORTED_JURISDICTIONS[i % SUPPORTED_JURISDICTIONS.length];
    const subjectKey = `sub-scale-${i}`;
    const bindingId = bindingHex(i);
    const created = dir.signup({ subjectKey, bindingId, jurisdiction });

    assert.equal(created.subjectKey, subjectKey);
    assert.equal(created.bindingId, bindingId);
    assert.equal(created.jurisdiction, jurisdiction);
    assert.equal(created.jurisdictionPending, null);
    assert.equal(created.migrationId, null);
    assert.equal(created.phase, "stable");
    assert.equal(created.routingEpoch, 0);

    // Mutating returned object must not leak into directory state.
    created.routingEpoch = 9999;
    created.phase = "switched";

    const fetched = dir.get(subjectKey);
    assert.ok(fetched);
    assert.equal(fetched.routingEpoch, 0);
    assert.equal(fetched.phase, "stable");

    // Duplicate signup with matching bindingId is idempotent and preserves original jurisdiction.
    const otherJurisdiction = SUPPORTED_JURISDICTIONS[(i + 1) % SUPPORTED_JURISDICTIONS.length];
    const dup = dir.signup({ subjectKey, bindingId, jurisdiction: otherJurisdiction });
    assert.equal(dup.jurisdiction, jurisdiction);
    assert.equal(sameDirectoryRecord(fetched, dup), true);

    // Conflicting bindingId fails closed with 409.
    assertFailClosed(
      () => dir.signup({ subjectKey, bindingId: bindingHex(i + 10000), jurisdiction }),
      "duplicate_subject_conflict",
      409,
    );
  }

  assert.equal(dir.size, count);
  assert.equal(dir.legacySize, 0);
  assert.equal(HOSTED_DIRECTORY_ALLOWLISTED_COLUMNS.length, 7);
  assert.equal(HOSTED_MIGRATION_PHASES.length, 5);
});

test("legacy inventory enforces mutual exclusion with validated accounts and forbids relabelling", () => {
  const dir = new HostedAccountDirectory();
  const legacyCount = 200;

  for (let i = 1; i <= legacyCount; i++) {
    const subjectKey = `legacy-sub-${i}`;
    const bindingId = bindingHex(20000 + i);

    assertFailClosed(
      () => inventoryLegacyHostedAccount({ subjectKey, bindingId, jurisdiction: "us" }),
      "legacy_jurisdiction_unverifiable",
      403,
    );

    const entry = dir.inventoryLegacy({ subjectKey, bindingId, jurisdiction: i % 2 === 0 ? null : "" });
    assert.equal(entry.jurisdiction, null);
    assert.equal(entry.classification, "legacy-unrestricted");

    // Repeat inventory with same binding is idempotent.
    const repeat = dir.inventoryLegacy({ subjectKey, bindingId });
    assert.deepEqual(repeat, entry);

    // Conflicting binding on legacy subject fails closed.
    assertFailClosed(
      () => dir.inventoryLegacy({ subjectKey, bindingId: bindingHex(30000 + i) }),
      "duplicate_subject_conflict",
      409,
    );

    // Validated signup on an inventoried legacy subject must fail closed.
    assertFailClosed(
      () => dir.signup({ subjectKey, bindingId, jurisdiction: "eu" }),
      "legacy_subject_requires_migration",
      409,
    );
  }

  assert.equal(dir.legacySize, legacyCount);

  // Validated subject cannot be inventoried as legacy afterwards.
  const active = dir.signup({ subjectKey: "active-only", bindingId: bindingHex(99999), jurisdiction: "us" });
  assertFailClosed(
    () => dir.inventoryLegacy({ subjectKey: active.subjectKey, bindingId: active.bindingId }),
    "legacy_subject_already_registered",
    409,
  );
  assertFailClosed(
    () => createHostedAccountRecord({ subjectKey: "   ", bindingId: bindingHex(1), jurisdiction: "us" }),
    "invalid_subject",
    400,
  );
});

test("profile updates reject jurisdiction mutations and preserve record immutability", () => {
  const rec = createHostedAccountRecord({
    subjectKey: "sub-profile-guard",
    bindingId: bindingHex(42),
    jurisdiction: "eu",
  });

  const same = updateHostedAccountRecord(rec, { jurisdiction: "eu" });
  assert.equal(sameDirectoryRecord(rec, same), true);
  assert.notEqual(same, rec);

  const omitted = updateHostedAccountRecord(rec, {});
  assert.equal(sameDirectoryRecord(rec, omitted), true);

  const nulled = updateHostedAccountRecord(rec, { jurisdiction: null });
  assert.equal(sameDirectoryRecord(rec, nulled), true);

  assertFailClosed(() => updateHostedAccountRecord(rec, { jurisdiction: "us" }), "jurisdiction_immutable", 403);
  assertFailClosed(() => updateHostedAccountRecord(rec, { jurisdiction: "fedramp" }), "jurisdiction_immutable", 403);
});

test("multi-cycle migration state machine preserves monotonic epochs, shape invariants, and refusal edges", () => {
  const jurisdictions = [...SUPPORTED_JURISDICTIONS];
  assert.ok(jurisdictions.length >= 2);

  for (let acct = 1; acct <= 40; acct++) {
    let rec = createHostedAccountRecord({
      subjectKey: `sub-mig-${acct}`,
      bindingId: bindingHex(50000 + acct),
      jurisdiction: jurisdictions[0],
    });
    assert.equal(migrationShapeError(rec), null);

    // Cycle 1: full happy path begin -> freeze -> verify -> switch -> complete.
    const mig1 = `mig-${acct}-full`;
    const target1 = jurisdictions[1];
    rec = planDirectoryTransition(rec, { type: "begin", migrationId: mig1, targetJurisdiction: target1 });
    assert.equal(rec.phase, "pending");
    assert.equal(rec.routingEpoch, 1);
    assert.equal(rec.jurisdictionPending, target1);
    assert.equal(migrationShapeError(rec), null);

    // Mismatched migration id is refused.
    assertFailClosed(
      () => planDirectoryTransition(rec, { type: "freeze-acknowledged", migrationId: "wrong-id" }),
      "directory_transition_refused",
      409,
    );

    rec = planDirectoryTransition(rec, { type: "freeze-acknowledged", migrationId: mig1 });
    assert.equal(rec.phase, "frozen");
    assert.equal(rec.routingEpoch, 1);

    rec = planDirectoryTransition(rec, { type: "snapshot-verified", migrationId: mig1 });
    assert.equal(rec.phase, "verified");
    assert.equal(rec.routingEpoch, 1);

    rec = planDirectoryTransition(rec, { type: "switch", migrationId: mig1 });
    assert.equal(rec.phase, "switched");
    assert.equal(rec.jurisdiction, target1);
    assert.equal(rec.jurisdictionPending, jurisdictions[0]);
    assert.equal(rec.routingEpoch, 2);
    assert.equal(migrationShapeError(rec), null);

    // Cannot abort after switch.
    assertFailClosed(
      () => planDirectoryTransition(rec, { type: "abort", migrationId: mig1 }),
      "directory_transition_refused",
      409,
    );

    rec = planDirectoryTransition(rec, { type: "complete", migrationId: mig1 });
    assert.equal(rec.phase, "stable");
    assert.equal(rec.jurisdiction, target1);
    assert.equal(rec.jurisdictionPending, null);
    assert.equal(rec.migrationId, null);
    assert.equal(rec.routingEpoch, 2);

    // Cycle 2: abort from pending/frozen/verified advances epoch each time.
    const mig2 = `mig-${acct}-abort`;
    rec = planDirectoryTransition(rec, { type: "begin", migrationId: mig2, targetJurisdiction: jurisdictions[0] });
    assert.equal(rec.routingEpoch, 3);
    if (acct % 3 === 1) {
      rec = planDirectoryTransition(rec, { type: "freeze-acknowledged", migrationId: mig2 });
    } else if (acct % 3 === 2) {
      rec = planDirectoryTransition(rec, { type: "freeze-acknowledged", migrationId: mig2 });
      rec = planDirectoryTransition(rec, { type: "snapshot-verified", migrationId: mig2 });
    }
    rec = planDirectoryTransition(rec, { type: "abort", migrationId: mig2 });
    assert.equal(rec.phase, "stable");
    assert.equal(rec.jurisdiction, target1);
    assert.equal(rec.routingEpoch, 4);
    assert.equal(migrationShapeError(rec), null);
  }
});

test("migrationShapeError and epoch overflow fail closed on corrupt or boundary records", () => {
  const base = createHostedAccountRecord({
    subjectKey: "sub-edge",
    bindingId: bindingHex(777),
    jurisdiction: "us",
  });

  // Epoch at MAX_SAFE_INTEGER cannot advance.
  const maxEpochRec: HostedAccountRecord = { ...base, routingEpoch: Number.MAX_SAFE_INTEGER };
  assertFailClosed(
    () => planDirectoryTransition(maxEpochRec, { type: "begin", migrationId: "mig-max", targetJurisdiction: "eu" }),
    "directory_transition_refused",
    409,
  );

  // Same-jurisdiction begin refused.
  assertFailClosed(
    () => planDirectoryTransition(base, { type: "begin", migrationId: "mig-same", targetJurisdiction: "us" }),
    "directory_transition_refused",
    409,
  );

  // Invalid migration id fails closed with 400.
  assertFailClosed(
    () => planDirectoryTransition(base, { type: "begin", migrationId: "bad id with spaces", targetJurisdiction: "eu" }),
    "invalid_migration_id",
    400,
  );

  // Corrupt shapes are caught by migrationShapeError and rejected with 503 by planDirectoryTransition.
  const corruptCases: HostedAccountRecord[] = [
    { ...base, routingEpoch: -1 },
    { ...base, jurisdictionPending: "eu" },
    { ...base, phase: "pending", jurisdictionPending: "us", migrationId: "m1", routingEpoch: 1 },
    { ...base, phase: "switched", jurisdictionPending: "eu", migrationId: "m1", routingEpoch: 1 },
    { ...base, phase: "frozen", jurisdictionPending: "eu", migrationId: null, routingEpoch: 1 },
  ];
  for (const corrupt of corruptCases) {
    assert.notEqual(migrationShapeError(corrupt), null);
    assertFailClosed(
      () => planDirectoryTransition(corrupt, { type: "begin", migrationId: "mig-corrupt", targetJurisdiction: "eu" }),
      "invalid_directory_record",
      503,
    );
  }

  // sameDirectoryRecord detects single-field drift.
  assert.equal(sameDirectoryRecord(base, { ...base, routingEpoch: 1 }), false);
  assert.equal(sameDirectoryRecord(base, { ...base, jurisdiction: "eu" }), false);
  assert.equal(sameDirectoryRecord(base, { ...base, bindingId: bindingHex(778) }), false);
});
