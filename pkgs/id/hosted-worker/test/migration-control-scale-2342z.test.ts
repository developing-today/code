import assert from "node:assert/strict";
import test from "node:test";
import {
  MigrationTransitionError,
  allowedMigrationEvents,
  applyMigrationEvents,
  beginMigration,
  canAbortMigration,
  isTerminalMigrationPhase,
  summarizeMigrations,
  toDirectoryRoute,
  transitionMigration,
  type MigrationState,
} from "../src/migration-control.ts";

test("beginMigration rejects invalid IDs, identical jurisdictions, and unsafe routing epochs", () => {
  assert.throws(
    () =>
      beginMigration({ activeJurisdiction: "us", routingEpoch: 1 }, { migrationId: "  ", targetJurisdiction: "eu" }),
    MigrationTransitionError,
  );
  assert.throws(
    () =>
      beginMigration({ activeJurisdiction: "us", routingEpoch: 1 }, { migrationId: "m-1", targetJurisdiction: "us" }),
    MigrationTransitionError,
  );
  assert.throws(
    () =>
      beginMigration({ activeJurisdiction: "us", routingEpoch: -1 }, { migrationId: "m-1", targetJurisdiction: "eu" }),
    MigrationTransitionError,
  );
  assert.throws(
    () =>
      beginMigration(
        { activeJurisdiction: "us", routingEpoch: Number.MAX_SAFE_INTEGER },
        { migrationId: "m-1", targetJurisdiction: "eu" },
      ),
    MigrationTransitionError,
  );
});

test("applyMigrationEvents walks full lifecycle with allowedMigrationEvents and toDirectoryRoute", () => {
  const initial = beginMigration(
    { activeJurisdiction: "us", routingEpoch: 4 },
    { migrationId: "mig-42", targetJurisdiction: "eu" },
  );
  assert.deepEqual(allowedMigrationEvents(initial), ["freeze-acknowledged", "abort"]);
  assert.deepEqual(toDirectoryRoute(initial), { activeJurisdiction: "us", routingEpoch: 5 });

  const verified = applyMigrationEvents(initial, [{ type: "freeze-acknowledged" }, { type: "snapshot-verified" }]);
  assert.equal(verified.phase, "verified");
  assert.equal(verified.sourceFrozen, true);
  assert.deepEqual(allowedMigrationEvents(verified), ["switch", "abort"]);

  const active = applyMigrationEvents(verified, [{ type: "switch" }, { type: "activate-target" }]);
  assert.equal(active.phase, "active");
  assert.equal(active.targetServing, true);
  assert.deepEqual(toDirectoryRoute(active), { activeJurisdiction: "eu", routingEpoch: 6 });
  assert.deepEqual(allowedMigrationEvents(active), []);
  assert.equal(isTerminalMigrationPhase(active.phase), true);
  assert.equal(canAbortMigration(active), false);
});

test("epoch headroom at MAX_SAFE_INTEGER removes abort and switch from allowed events", () => {
  const pendingAtMax: MigrationState = {
    migrationId: "mig-max",
    sourceJurisdiction: "us",
    targetJurisdiction: "eu",
    activeJurisdiction: "us",
    routingEpoch: Number.MAX_SAFE_INTEGER,
    phase: "pending",
    sourceFrozen: false,
    targetServing: false,
  };
  assert.equal(canAbortMigration(pendingAtMax), false);
  assert.deepEqual(allowedMigrationEvents(pendingAtMax), ["freeze-acknowledged"]);

  const verifiedAtMax = applyMigrationEvents(pendingAtMax, [
    { type: "freeze-acknowledged" },
    { type: "snapshot-verified" },
  ]);
  assert.deepEqual(allowedMigrationEvents(verifiedAtMax), []);
  assert.throws(() => transitionMigration(verifiedAtMax, { type: "switch" }), MigrationTransitionError);
  assert.throws(() => transitionMigration(verifiedAtMax, { type: "abort" }), MigrationTransitionError);
});

test("summarizeMigrations aggregates 600 tenant states across all 6 phases in one pass", () => {
  const states: MigrationState[] = [];
  for (let i = 0; i < 100; i++) {
    const base = beginMigration(
      { activeJurisdiction: "us", routingEpoch: i },
      { migrationId: `m-${i}`, targetJurisdiction: "eu" },
    );
    states.push(base);
    states.push(transitionMigration(base, { type: "freeze-acknowledged" }));
    states.push(applyMigrationEvents(base, [{ type: "freeze-acknowledged" }, { type: "snapshot-verified" }]));
    states.push(
      applyMigrationEvents(base, [{ type: "freeze-acknowledged" }, { type: "snapshot-verified" }, { type: "switch" }]),
    );
    states.push(
      applyMigrationEvents(base, [
        { type: "freeze-acknowledged" },
        { type: "snapshot-verified" },
        { type: "switch" },
        { type: "activate-target" },
      ]),
    );
    states.push(transitionMigration(base, { type: "abort" }));
  }

  const summary = summarizeMigrations(states);
  assert.equal(summary.total, 600);
  assert.equal(summary.active, 100);
  assert.equal(summary.aborted, 100);
  assert.equal(summary.inFlight, 400);
  assert.equal(summary.frozenCount, 400);
  assert.equal(summary.targetServingCount, 100);
  assert.equal(summary.maxRoutingEpoch, 101);
  assert.deepEqual(summary.byPhase, {
    pending: 100,
    frozen: 100,
    verified: 100,
    switched: 100,
    active: 100,
    aborted: 100,
  });
});
