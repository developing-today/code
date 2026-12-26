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

test("beginMigration and full happy-path lifecycle preserve routing epoch and invariants", () => {
  const initial = beginMigration(
    { activeJurisdiction: "us", routingEpoch: 4 },
    { migrationId: "mig-us-eu-1", targetJurisdiction: "eu" },
  );
  assert.equal(initial.phase, "pending");
  assert.equal(initial.routingEpoch, 5);
  assert.equal(initial.activeJurisdiction, "us");
  assert.equal(canAbortMigration(initial), true);
  assert.deepEqual(allowedMigrationEvents(initial), ["freeze-acknowledged", "abort"]);

  const active = applyMigrationEvents(initial, [
    { type: "freeze-acknowledged" },
    { type: "snapshot-verified" },
    { type: "switch" },
    { type: "activate-target" },
  ]);
  assert.equal(active.phase, "active");
  assert.equal(active.activeJurisdiction, "eu");
  assert.equal(active.routingEpoch, 6);
  assert.equal(active.sourceFrozen, true);
  assert.equal(active.targetServing, true);
  assert.equal(isTerminalMigrationPhase(active.phase), true);
  assert.equal(canAbortMigration(active), false);
  assert.deepEqual(allowedMigrationEvents(active), []);
  assert.deepEqual(toDirectoryRoute(active), { activeJurisdiction: "eu", routingEpoch: 6 });
});

test("abort transitions, post-switch refusal, and MAX_SAFE_INTEGER epoch headroom are enforced", () => {
  const pending = beginMigration(
    { activeJurisdiction: "eu", routingEpoch: 0 },
    { migrationId: "mig-abort-1", targetJurisdiction: "us" },
  );
  const frozen = transitionMigration(pending, { type: "freeze-acknowledged" });
  const aborted = transitionMigration(frozen, { type: "abort" });
  assert.equal(aborted.phase, "aborted");
  assert.equal(aborted.activeJurisdiction, "eu");
  assert.equal(aborted.sourceFrozen, false);
  assert.equal(aborted.routingEpoch, 2);
  assert.equal(isTerminalMigrationPhase(aborted.phase), true);

  const switched = applyMigrationEvents(pending, [
    { type: "freeze-acknowledged" },
    { type: "snapshot-verified" },
    { type: "switch" },
  ]);
  assert.equal(canAbortMigration(switched), false);
  assert.throws(() => transitionMigration(switched, { type: "abort" }), MigrationTransitionError);

  assert.throws(
    () =>
      beginMigration(
        { activeJurisdiction: "us", routingEpoch: Number.MAX_SAFE_INTEGER },
        { migrationId: "mig-overflow", targetJurisdiction: "eu" },
      ),
    MigrationTransitionError,
  );

  const atLimit = beginMigration(
    { activeJurisdiction: "us", routingEpoch: Number.MAX_SAFE_INTEGER - 1 },
    { migrationId: "mig-limit", targetJurisdiction: "eu" },
  );
  assert.equal(atLimit.routingEpoch, Number.MAX_SAFE_INTEGER);
  assert.equal(canAbortMigration(atLimit), false);
  assert.deepEqual(allowedMigrationEvents(atLimit), ["freeze-acknowledged"]);
  const verifiedAtLimit = applyMigrationEvents(atLimit, [
    { type: "freeze-acknowledged" },
    { type: "snapshot-verified" },
  ]);
  assert.deepEqual(allowedMigrationEvents(verifiedAtLimit), []);
  assert.throws(() => transitionMigration(verifiedAtLimit, { type: "switch" }), MigrationTransitionError);
});

test("summarizeMigrations aggregates 6,000 fleet migrations across all six phases in O(n)", () => {
  const states: MigrationState[] = [];
  for (let i = 0; i < 1_000; i++) {
    const base = beginMigration(
      { activeJurisdiction: i % 2 === 0 ? "us" : "eu", routingEpoch: i },
      { migrationId: `mig-${i}`, targetJurisdiction: i % 2 === 0 ? "eu" : "us" },
    );
    const frozen = transitionMigration(base, { type: "freeze-acknowledged" });
    const verified = transitionMigration(frozen, { type: "snapshot-verified" });
    const switched = transitionMigration(verified, { type: "switch" });
    const active = transitionMigration(switched, { type: "activate-target" });
    const aborted = transitionMigration(base, { type: "abort" });
    states.push(base, frozen, verified, switched, active, aborted);
  }

  const summary = summarizeMigrations(states);
  assert.equal(summary.total, 6_000);
  assert.equal(summary.active, 1_000);
  assert.equal(summary.aborted, 1_000);
  assert.equal(summary.inFlight, 4_000);
  assert.equal(summary.frozenCount, 4_000);
  assert.equal(summary.targetServingCount, 1_000);
  assert.equal(summary.maxRoutingEpoch, 1_001);
  assert.deepEqual(summary.byPhase, {
    pending: 1_000,
    frozen: 1_000,
    verified: 1_000,
    switched: 1_000,
    active: 1_000,
    aborted: 1_000,
  });
});
