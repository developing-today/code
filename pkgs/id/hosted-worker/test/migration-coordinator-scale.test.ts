// Bounded blob-copy concurrency, lease heartbeat, and progress tests (#3404, #15828, #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { PersistentHostedAccountDirectory, type HostedDirectoryDatabase } from "../src/persistent-account-directory.ts";
import {
  DEFAULT_BLOB_COPY_CONCURRENCY,
  MAX_BLOB_COPY_CONCURRENCY,
  driveMigration,
  type MigrationPorts,
  type MigrationProgressEvent,
} from "../src/migration-coordinator.ts";
import { FailClosed } from "../src/routing.ts";

const SUBJECT = "subject-scale-1";
const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

function makeDirectory() {
  const db = new DatabaseSync(":memory:");
  for (const name of ["0001_hosted_accounts.sql", "0002_legacy_hosted_accounts.sql", "0003_migration_leases.sql"]) {
    db.exec(readFileSync(new URL(`../migrations/${name}`, import.meta.url), "utf8"));
  }
  const adapter: HostedDirectoryDatabase = {
    prepare(query) {
      let values: Array<string | number | null> = [];
      return {
        bind(...bound) {
          values = bound;
          return this;
        },
        async first<T extends Record<string, unknown>>() {
          return ((db.prepare(query).get(...values) as T | undefined) ?? null);
        },
        async all<T extends Record<string, unknown>>() {
          return db.prepare(query).all(...values) as T[];
        },
      };
    },
  };
  return new PersistentHostedAccountDirectory(adapter);
}

function fakePorts(opts: {
  directory: PersistentHostedAccountDirectory;
  blobCount: number;
  copyDelayMs?: number;
  failOnHash?: string;
  clockStepMs?: number;
}) {
  let nowMs = 1_000_000;
  let inFlight = 0;
  let peakInFlight = 0;
  let copiedCount = 0;
  const blobs = Array.from({ length: opts.blobCount }, (_, i) => ({
    hash: (i + 1).toString(16).padStart(64, "0"),
    size: 1024,
  }));
  const digest = "ff".repeat(32);

  const ports: MigrationPorts = {
    directory: opts.directory,
    async control(_record, _jurisdiction, _method, path) {
      if (path === "/v1/migration/snapshot") {
        return Response.json({
          digest,
          client_side_encryption: false,
          tables: { blobs },
        });
      }
      if (path === "/v1/migration/target") {
        return Response.json({
          staged: { migration_id: "mig-scale", digest },
        });
      }
      return Response.json({ ok: true });
    },
    async copyBlob(_bindingId, hash) {
      inFlight++;
      if (inFlight > peakInFlight) peakInFlight = inFlight;
      if (opts.clockStepMs) nowMs += opts.clockStepMs;
      await new Promise((resolve) => setTimeout(resolve, opts.copyDelayMs ?? 5));
      inFlight--;
      if (opts.failOnHash && hash === opts.failOnHash) {
        throw new FailClosed(503, "migration_step_failed", `injected failure on ${hash}`);
      }
      copiedCount++;
    },
    now: () => nowMs,
  };
  return { ports, getPeak: () => peakInFlight, getCopied: () => copiedCount, blobs };
}

test("driveMigration copies blobs with bounded concurrency and emits progress events", async () => {
  const directory = makeDirectory();
  await directory.signup({ subjectKey: SUBJECT, bindingId: BINDING, jurisdiction: "us" });
  const { ports, getPeak, getCopied } = fakePorts({ directory, blobCount: 10, copyDelayMs: 10 });
  const events: MigrationProgressEvent[] = [];

  const final = await driveMigration(ports, {
    subjectKey: SUBJECT,
    migrationId: "mig-scale",
    targetJurisdiction: "eu",
    owner: "coord-1",
    leaseTtlMs: 30_000,
    blobCopyConcurrency: DEFAULT_BLOB_COPY_CONCURRENCY,
    onProgress: (ev) => events.push(ev),
  });

  assert.equal(final.phase, "stable");
  assert.equal(final.jurisdiction, "eu");
  assert.equal(getCopied(), 10);
  assert.ok(getPeak() >= 2 && getPeak() <= DEFAULT_BLOB_COPY_CONCURRENCY);
  assert.equal(events.filter((e) => e.phase === "copy_blob").length, 10);
});

test("driveMigration renews lease during slow blob copies and validates config bounds", async () => {
  const directory = makeDirectory();
  await directory.signup({ subjectKey: SUBJECT, bindingId: BINDING, jurisdiction: "us" });
  let acquireCount = 0;
  const origAcquire = directory.acquireLease.bind(directory);
  directory.acquireLease = async (...args) => {
    acquireCount++;
    return origAcquire(...args);
  };
  const { ports } = fakePorts({ directory, blobCount: 6, copyDelayMs: 2, clockStepMs: 5_000 });

  await assert.rejects(
    () =>
      driveMigration(ports, {
        subjectKey: SUBJECT,
        migrationId: "mig-bad",
        targetJurisdiction: "eu",
        owner: "coord-1",
        leaseTtlMs: 0,
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_migration_config",
  );

  await assert.rejects(
    () =>
      driveMigration(ports, {
        subjectKey: SUBJECT,
        migrationId: "mig-bad",
        targetJurisdiction: "eu",
        owner: "coord-1",
        leaseTtlMs: 30_000,
        blobCopyConcurrency: MAX_BLOB_COPY_CONCURRENCY + 1,
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_migration_config",
  );

  await driveMigration(ports, {
    subjectKey: SUBJECT,
    migrationId: "mig-scale",
    targetJurisdiction: "eu",
    owner: "coord-1",
    leaseTtlMs: 30_000,
    blobCopyConcurrency: 2,
    leaseRenewIntervalMs: 8_000,
  });
  // Initial lease + 5 phase transitions + at least 1 mid-copy heartbeat renewal
  assert.ok(acquireCount >= 7, `expected heartbeat lease renewals, saw ${acquireCount} acquires`);
});
