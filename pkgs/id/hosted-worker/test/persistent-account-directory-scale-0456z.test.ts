import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import {
  PersistentHostedAccountDirectory,
  type HostedDirectoryDatabase,
  type HostedDirectoryStatement,
} from "../src/persistent-account-directory.ts";
import { FailClosed } from "../src/routing.ts";

function bindingFor(n: number): string {
  return n.toString(16).padStart(32, "0");
}

function sqliteD1(db: DatabaseSync): HostedDirectoryDatabase {
  return {
    prepare(query: string): HostedDirectoryStatement {
      let values: Array<string | number | null> = [];
      return {
        bind(...bound) {
          values = bound;
          return this;
        },
        async first<T extends Record<string, unknown>>() {
          await Promise.resolve();
          return (db.prepare(query).get(...values) as T | undefined) ?? null;
        },
        async all<T extends Record<string, unknown>>() {
          await Promise.resolve();
          return db.prepare(query).all(...values) as T[];
        },
      };
    },
  };
}

async function createTestDirectory() {
  const db = new DatabaseSync(":memory:");
  for (const migration of [
    "0001_hosted_accounts.sql",
    "0002_legacy_hosted_accounts.sql",
    "0003_migration_leases.sql",
  ]) {
    const schema = await readFile(new URL(`../migrations/${migration}`, import.meta.url), "utf8");
    db.exec(schema);
  }
  return { db, directory: new PersistentHostedAccountDirectory(sqliteD1(db)) };
}

test("persistent directory handles 40 concurrent signups across 20 subjects with exact idempotency", async () => {
  const { db, directory } = await createTestDirectory();
  try {
    const tasks = [];
    for (let i = 1; i <= 20; i++) {
      const subjectKey = `sub-${String(i).padStart(3, "0")}`;
      const bindingId = bindingFor(i);
      const jurisdiction = i % 2 === 0 ? "eu" : "us";
      tasks.push(directory.signup({ subjectKey, bindingId, jurisdiction }));
      tasks.push(directory.signup({ subjectKey, bindingId, jurisdiction: jurisdiction === "eu" ? "us" : "eu" }));
    }
    const records = await Promise.all(tasks);
    assert.equal(records.length, 40);
    for (let i = 0; i < 40; i += 2) {
      assert.deepEqual(records[i], records[i + 1]);
    }
    const rowCount = db.prepare("SELECT COUNT(*) AS count FROM hosted_accounts").get() as { count: number };
    assert.equal(rowCount.count, 20);

    await assert.rejects(
      directory.signup({ subjectKey: "sub-001", bindingId: bindingFor(999), jurisdiction: "us" }),
      (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "duplicate_subject_conflict",
    );
    await assert.rejects(
      directory.signup({ subjectKey: "sub-fresh", bindingId: bindingFor(1), jurisdiction: "us" }),
      (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "binding_conflict",
    );
  } finally {
    db.close();
  }
});

test("migration lease acquisition, renewal, takeover token monotonicity, and CAS fencing hold under contention", async () => {
  const { db, directory } = await createTestDirectory();
  try {
    const bindingId = bindingFor(42);
    const account = await directory.signup({ subjectKey: "mig-sub", bindingId, jurisdiction: "us" });

    await assert.rejects(
      directory.acquireLease("mig-sub", "   ", 1000, 5000),
      (err: unknown) => err instanceof FailClosed && err.code === "invalid_lease_owner",
    );
    await assert.rejects(
      directory.acquireLease("mig-sub", "a".repeat(129), 1000, 5000),
      (err: unknown) => err instanceof FailClosed && err.code === "invalid_lease_owner",
    );
    await assert.rejects(
      directory.acquireLease("mig-sub", "coord-a", 1000, 0),
      (err: unknown) => err instanceof FailClosed && err.code === "invalid_lease_ttl",
    );

    const leaseA = await directory.acquireLease("mig-sub", "coord-a", 1000, 5000);
    assert.equal(leaseA.token, 1);
    assert.equal(leaseA.expiresMs, 6000);
    assert.equal(await directory.leaseHeld("mig-sub", leaseA, 5999), true);
    assert.equal(await directory.leaseHeld("mig-sub", leaseA, 6000), false);

    // Renewal by same owner keeps token and extends expiry.
    const renewed = await directory.acquireLease("mig-sub", "coord-a", 3000, 5000);
    assert.equal(renewed.token, 1);
    assert.equal(renewed.expiresMs, 8000);

    // Competing coordinator cannot steal before expiry.
    await assert.rejects(
      directory.acquireLease("mig-sub", "coord-b", 7999, 5000),
      (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "lease_held",
    );

    // At expiry, coordinator B takes over and fencing token rises monotonically.
    const leaseB = await directory.acquireLease("mig-sub", "coord-b", 8000, 5000);
    assert.equal(leaseB.token, 2);

    // Stale coordinator A cannot transition using its lost lease.
    await assert.rejects(
      directory.transition(
        account,
        { type: "start_migration", migrationId: "mig-1", targetJurisdiction: "eu" },
        { lease: leaseA, nowMs: 8001 },
      ),
      (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "lease_lost",
    );

    // Coordinator B transitions cleanly and routing metadata projection matches.
    const moved = await directory.transition(
      account,
      { type: "start_migration", migrationId: "mig-1", targetJurisdiction: "eu" },
      { lease: leaseB, nowMs: 8001 },
    );
    assert.equal(moved.jurisdictionPending, "eu");
    const meta = await directory.findRoutingMetadataByBindingId(bindingId);
    assert.deepEqual(meta, {
      jurisdiction: moved.jurisdiction,
      jurisdictionPending: moved.jurisdictionPending,
      migrationId: moved.migrationId,
      phase: moved.phase,
      routingEpoch: moved.routingEpoch,
    });

    // Release lease early and verify stale release does not affect a newer holder.
    await directory.releaseLease("mig-sub", leaseB);
    assert.equal(await directory.leaseHeld("mig-sub", leaseB, 8002), false);
    const leaseC = await directory.acquireLease("mig-sub", "coord-c", 8002, 5000);
    assert.equal(leaseC.token, 3);
    await directory.releaseLease("mig-sub", leaseB);
    assert.equal(await directory.leaseHeld("mig-sub", leaseC, 8003), true);
  } finally {
    db.close();
  }
});

test("legacy inventory sorts 50 entries and corrupt stored records fail closed", async () => {
  const { db, directory } = await createTestDirectory();
  try {
    for (let i = 50; i >= 1; i--) {
      await directory.inventoryLegacy({
        subjectKey: `legacy-${String(i).padStart(3, "0")}`,
        bindingId: bindingFor(1000 + i),
      });
    }
    const list = await directory.listLegacyInventory();
    assert.equal(list.length, 50);
    assert.equal(list[0].subjectKey, "legacy-001");
    assert.equal(list[49].subjectKey, "legacy-050");

    // Corrupt a hosted_accounts row and confirm read-only lookups fail closed with 503.
    await directory.signup({ subjectKey: "good-sub", bindingId: bindingFor(5000), jurisdiction: "us" });
    db.prepare("UPDATE hosted_accounts SET phase = 'corrupted_phase' WHERE subject_key = ?").run("good-sub");
    await assert.rejects(
      directory.findByBindingId(bindingFor(5000)),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "invalid_directory_record",
    );
    await assert.rejects(
      directory.findRoutingMetadataByBindingId(bindingFor(5000)),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "invalid_directory_record",
    );
  } finally {
    db.close();
  }
});
