import { test } from "node:test";
import assert from "node:assert/strict";
import {
  MigrationTransitionError,
  beginMigration,
  transitionMigration,
  type MigrationState,
} from "../src/migration-control.ts";

test("beginMigration validates identity, distinct jurisdictions, and safe routingEpoch bounds", () => {
  assert.throws(
    () =>
      beginMigration({ activeJurisdiction: "us", routingEpoch: 0 }, { migrationId: "   ", targetJurisdiction: "eu" }),
    MigrationTransitionError,
  );
  assert.throws(
    () =>
      beginMigration({ activeJurisdiction: "us", routingEpoch: 0 }, { migrationId: "m1", targetJurisdiction: "us" }),
    MigrationTransitionError,
  );
  assert.throws(
    () =>
      beginMigration({ activeJurisdiction: "us", routingEpoch: -1 }, { migrationId: "m1", targetJurisdiction: "eu" }),
    MigrationTransitionError,
  );
  assert.throws(
    () =>
      beginMigration(
        { activeJurisdiction: "us", routingEpoch: Number.MAX_SAFE_INTEGER },
        { migrationId: "m1", targetJurisdiction: "eu" },
      ),
    MigrationTransitionError,
  );

  const started = beginMigration(
    { activeJurisdiction: "us", routingEpoch: 4 },
    { migrationId: "mig-1946z", targetJurisdiction: "eu" },
  );
  assert.deepEqual(started, {
    migrationId: "mig-1946z",
    sourceJurisdiction: "us",
    targetJurisdiction: "eu",
    activeJurisdiction: "us",
    routingEpoch: 5,
    phase: "pending",
    sourceFrozen: false,
    targetServing: false,
  });
});

test("transitionMigration enforces strict lifecycle progression and refuses post-switch abort", () => {
  const s0 = beginMigration(
    { activeJurisdiction: "eu", routingEpoch: 10 },
    { migrationId: "mig-2", targetJurisdiction: "us" },
  );
  assert.throws(() => transitionMigration(s0, { type: "snapshot-verified" }), MigrationTransitionError);
  assert.throws(() => transitionMigration(s0, { type: "switch" }), MigrationTransitionError);
  assert.throws(() => transitionMigration(s0, { type: "activate-target" }), MigrationTransitionError);

  const s1 = transitionMigration(s0, { type: "freeze-acknowledged" });
  assert.equal(s1.phase, "frozen");
  assert.equal(s1.sourceFrozen, true);
  assert.equal(s1.routingEpoch, 11);

  const s2 = transitionMigration(s1, { type: "snapshot-verified" });
  assert.equal(s2.phase, "verified");
  assert.equal(s2.routingEpoch, 11);

  const s3 = transitionMigration(s2, { type: "switch" });
  assert.equal(s3.phase, "switched");
  assert.equal(s3.activeJurisdiction, "us");
  assert.equal(s3.routingEpoch, 12);
  assert.equal(s3.targetServing, false);

  assert.throws(() => transitionMigration(s3, { type: "abort" }), MigrationTransitionError);

  const s4 = transitionMigration(s3, { type: "activate-target" });
  assert.equal(s4.phase, "active");
  assert.equal(s4.targetServing, true);
  assert.throws(() => transitionMigration(s4, { type: "abort" }), MigrationTransitionError);
});

test("transitionMigration supports pre-switch abort and rejects corrupted phase invariants", () => {
  const pending = beginMigration(
    { activeJurisdiction: "us", routingEpoch: 1 },
    { migrationId: "mig-3", targetJurisdiction: "eu" },
  );
  const frozen = transitionMigration(pending, { type: "freeze-acknowledged" });
  const verified = transitionMigration(frozen, { type: "snapshot-verified" });

  for (const preSwitch of [pending, frozen, verified]) {
    const aborted = transitionMigration(preSwitch, { type: "abort" });
    assert.equal(aborted.phase, "aborted");
    assert.equal(aborted.activeJurisdiction, "us");
    assert.equal(aborted.sourceFrozen, false);
    assert.equal(aborted.targetServing, false);
    assert.equal(aborted.routingEpoch, preSwitch.routingEpoch + 1);
  }

  const corrupted: MigrationState = {
    ...verified,
    sourceFrozen: false,
  };
  assert.throws(() => transitionMigration(corrupted, { type: "switch" }), MigrationTransitionError);
});
