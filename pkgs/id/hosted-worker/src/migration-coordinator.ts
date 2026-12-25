// The jurisdiction migration coordinator (#3404 slice 4).
//
// Drives one account from its source jurisdiction to a target:
//
//   stable --begin--> pending --freeze--> frozen --snapshot, copy
//   blobs, import, check--> verified --switch--> switched --activate
//   target, seal source--> stable at the target.
//
// Every directory step is a compare-and-set that also checks the
// coordinator's lease, and every user-object step names the routing
// epoch, so a coordinator that lost its lease or a stale retry is
// refused by both the directory and the objects themselves. The
// coordinator keeps no state of its own: it reads the directory record
// and resumes from whatever phase it finds, so a crash, a lost
// response or a takeover by another coordinator is handled by running
// it again. Abort is the reverse before the switch; after the switch
// the only way on is forward (or a fresh migration back).

import type { HostedAccountRecord } from "./account-directory.ts";
import { HDR_MIGRATION } from "./migration-fence.ts";
import type { MigrationSnapshot, StagedTarget } from "./migration-snapshot.ts";
import type { MigrationLease, PersistentHostedAccountDirectory } from "./persistent-account-directory.ts";
import {
  FailClosed,
  blobsBindingFor,
  parseJurisdiction,
  userStub,
  type BlobsEnv,
  type Jurisdiction,
  type ObjectNamespaceLike,
} from "./routing.ts";
import { HDR_BINDING, HDR_CSE, HDR_JURISDICTION, HDR_ROUTED, blobObjectKey, checkStoredBlob } from "./user-do.ts";

/** What the coordinator needs from the world; production wiring is
 * `workerMigrationPorts`, tests pass fakes. */
export interface MigrationPorts {
  directory: PersistentHostedAccountDirectory;
  /** Call a migration route on the account's user object in one
   * jurisdiction. `cse` binds a fresh object's encryption choice. */
  control(
    record: { bindingId: string },
    jurisdiction: Jurisdiction,
    method: "GET" | "POST",
    path: string,
    body?: unknown,
    cse?: boolean,
  ): Promise<Response>;
  /** Copy one blob's bytes between the jurisdictions' buckets.
   * Idempotent: copying a blob already there is fine. */
  /** Copy one blob's bytes to the target bucket, verified against
   * its hash and size on both sides (#5523). */
  copyBlob(
    bindingId: string,
    hash: string,
    size: number,
    cse: boolean,
    from: Jurisdiction,
    to: Jurisdiction,
  ): Promise<void>;
  now(): number;
}

/** Recommended bounded parallelism for R2 cross-jurisdiction blob copies. */
export const DEFAULT_BLOB_COPY_CONCURRENCY = 4;

/** Upper bound on concurrent blob copies per coordinator invocation. */
export const MAX_BLOB_COPY_CONCURRENCY = 32;

function validateRunLeaseInputs(run: { owner: string; leaseTtlMs: number }): void {
  if (typeof run.owner !== "string" || run.owner.trim() === "") {
    throw new FailClosed(400, "invalid_lease_owner", "migration lease owner must be a non-empty string");
  }
  if (!Number.isSafeInteger(run.leaseTtlMs) || run.leaseTtlMs <= 0) {
    throw new FailClosed(400, "invalid_lease_ttl", "migration leaseTtlMs must be a positive safe integer");
  }
}

function resolveBlobCopyConcurrency(value: number | undefined): number {
  if (value === undefined) return DEFAULT_BLOB_COPY_CONCURRENCY;
  if (!Number.isSafeInteger(value) || value < 1 || value > MAX_BLOB_COPY_CONCURRENCY) {
    throw new FailClosed(
      400,
      "invalid_blob_copy_concurrency",
      `blobCopyConcurrency must be a safe integer between 1 and ${MAX_BLOB_COPY_CONCURRENCY}`,
    );
  }
  return value;
}

async function copyBlobsBounded<T>(
  items: readonly T[],
  concurrency: number,
  worker: (item: T) => Promise<void>,
): Promise<void> {
  if (items.length === 0) return;
  let nextIndex = 0;
  let failed = false;
  let firstError: unknown;
  const workerCount = Math.min(concurrency, items.length);

  const runWorker = async () => {
    while (!failed) {
      const idx = nextIndex++;
      if (idx >= items.length) return;
      try {
        await worker(items[idx] as T);
      } catch (error) {
        if (!failed) {
          failed = true;
          firstError = error;
        }
        return;
      }
    }
  };

  await Promise.all(Array.from({ length: workerCount }, () => runWorker()));
  if (failed) throw firstError;
}

/** Lightweight observability event emitted during a migration run. */
export interface MigrationProgressEvent {
  phase: "begin" | "freeze" | "snapshot" | "copy_blob" | "import" | "verify" | "switch" | "activate_seal" | "complete";
  completed?: number;
  total?: number;
  hash?: string;
}

export interface MigrationRun {
  subjectKey: string;
  migrationId: string;
  targetJurisdiction: string;
  /** This coordinator's lease owner name. */
  owner: string;
  leaseTtlMs: number;
  /** Optional bounded concurrency for cross-jurisdiction blob copies
   * (`1..=MAX_BLOB_COPY_CONCURRENCY`). Defaults to `1` for strict serial order. */
  blobCopyConcurrency?: number;
  /** Optional interval (ms) at which to renew the directory lease while
   * copying large blob batches so long transfers do not lose their lease. */
  leaseRenewIntervalMs?: number;
  /** Optional observability callback; errors thrown by the callback are ignored. */
  onProgress?: (event: MigrationProgressEvent) => void;
}

/** Most phase steps one run takes; the happy path needs six. */
const MAX_STEPS = 16;

function emitProgress(run: Pick<MigrationRun, "onProgress">, event: MigrationProgressEvent): void {
  if (!run.onProgress) return;
  try {
    run.onProgress(event);
  } catch {
    // Observability hooks must never abort a migration.
  }
}

function validateRunConfig(run: MigrationRun): { concurrency: number; renewIntervalMs: number | null } {
  if (!Number.isFinite(run.leaseTtlMs) || run.leaseTtlMs <= 0) {
    throw new FailClosed(400, "invalid_migration_config", "leaseTtlMs must be a positive finite number");
  }
  const concurrency = run.blobCopyConcurrency ?? 1;
  if (!Number.isSafeInteger(concurrency) || concurrency < 1 || concurrency > MAX_BLOB_COPY_CONCURRENCY) {
    throw new FailClosed(
      400,
      "invalid_migration_config",
      `blobCopyConcurrency must be an integer in 1..=${MAX_BLOB_COPY_CONCURRENCY}`,
    );
  }
  if (
    run.leaseRenewIntervalMs !== undefined &&
    (!Number.isFinite(run.leaseRenewIntervalMs) || run.leaseRenewIntervalMs <= 0)
  ) {
    throw new FailClosed(400, "invalid_migration_config", "leaseRenewIntervalMs must be a positive finite number");
  }
  return { concurrency, renewIntervalMs: run.leaseRenewIntervalMs ?? null };
}

async function copyBlobsBounded(
  ports: MigrationPorts,
  run: MigrationRun,
  bindingId: string,
  from: Jurisdiction,
  to: Jurisdiction,
  cse: boolean,
  blobs: readonly { hash: unknown; size: unknown }[],
  concurrency: number,
  renewIntervalMs: number | null,
  setLease: (lease: MigrationLease) => void,
): Promise<void> {
  if (blobs.length === 0) return;
  let nextIndex = 0;
  let completed = 0;
  let firstError: unknown = null;
  let lastRenewedAt = ports.now();
  let renewInFlight: Promise<void> | null = null;

  const maybeRenewLease = async () => {
    if (renewIntervalMs === null) return;
    if (ports.now() - lastRenewedAt < renewIntervalMs) return;
    if (!renewInFlight) {
      renewInFlight = (async () => {
        const refreshed = await ports.directory.acquireLease(run.subjectKey, run.owner, ports.now(), run.leaseTtlMs);
        setLease(refreshed);
        lastRenewedAt = ports.now();
      })().finally(() => {
        renewInFlight = null;
      });
    }
    await renewInFlight;
  };

  const workerCount = Math.min(concurrency, blobs.length);
  const workers = Array.from({ length: workerCount }, async () => {
    while (firstError === null) {
      const idx = nextIndex++;
      if (idx >= blobs.length) return;
      const row = blobs[idx];
      const hash = String(row.hash);
      try {
        await maybeRenewLease();
        if (firstError !== null) return;
        await ports.copyBlob(bindingId, hash, Number(row.size), cse, from, to);
        completed++;
        emitProgress(run, { phase: "copy_blob", completed, total: blobs.length, hash });
      } catch (error) {
        if (firstError === null) firstError = error;
        return;
      }
    }
  });
  await Promise.all(workers);
  if (firstError !== null) throw firstError;
}

async function copyBlobsBounded(
  ports: MigrationPorts,
  run: MigrationRun,
  bindingId: string,
  from: Jurisdiction,
  to: Jurisdiction,
  cse: boolean,
  blobs: readonly Readonly<Record<string, unknown>>[],
  concurrency: number,
  renewIntervalMs: number | null,
  setLease: (lease: MigrationLease) => void,
): Promise<void> {
  if (blobs.length === 0) return;
  let nextIndex = 0;
  let completed = 0;
  let firstError: unknown = null;
  let lastRenewedAt = ports.now();
  let renewInFlight: Promise<void> | null = null;

  const maybeRenewLease = async () => {
    if (renewIntervalMs === null) return;
    if (ports.now() - lastRenewedAt < renewIntervalMs) return;
    if (!renewInFlight) {
      renewInFlight = (async () => {
        const refreshed = await ports.directory.acquireLease(run.subjectKey, run.owner, ports.now(), run.leaseTtlMs);
        setLease(refreshed);
        lastRenewedAt = ports.now();
      })().finally(() => {
        renewInFlight = null;
      });
    }
    await renewInFlight;
  };

  const workerCount = Math.min(concurrency, blobs.length);
  const workers = Array.from({ length: workerCount }, async () => {
    while (firstError === null) {
      const idx = nextIndex++;
      if (idx >= blobs.length) return;
      const row = blobs[idx];
      const hash = String(row.hash);
      try {
        await maybeRenewLease();
        if (firstError !== null) return;
        await ports.copyBlob(bindingId, hash, Number(row.size), cse, from, to);
        completed++;
        emitProgress(run, { phase: "copy_blob", completed, total: blobs.length, hash });
      } catch (error) {
        if (firstError === null) firstError = error;
        return;
      }
    }
  });
  await Promise.all(workers);
  if (firstError !== null) throw firstError;
}

async function expectOk(response: Response, step: string, tolerate: string[] = []): Promise<Record<string, unknown>> {
  const body = (await response.json().catch(() => ({}))) as Record<string, unknown>;
  if (response.ok) return body;
  if (typeof body.error === "string" && tolerate.includes(body.error)) return body;
  throw new FailClosed(
    response.status >= 500 ? 503 : 409,
    "migration_step_failed",
    `${step} failed: ${String(body.error ?? response.status)}`,
  );
}

async function current(ports: MigrationPorts, subjectKey: string): Promise<HostedAccountRecord> {
  const record = await ports.directory.get(subjectKey);
  if (!record) throw new FailClosed(404, "directory_account_missing", "no hosted account record for this subject");
  return record;
}

/**
 * Run (or resume) a migration to completion. Returns the final stable
 * record at the target. Throws on a refusal; running it again resumes
 * from the directory's phase.
 */
export async function driveMigration(ports: MigrationPorts, run: MigrationRun): Promise<HostedAccountRecord> {
  const config = validateRunConfig(run);
  const target = parseJurisdiction(run.targetJurisdiction);
  let lease = await ports.directory.acquireLease(run.subjectKey, run.owner, ports.now(), run.leaseTtlMs);

  // #15828: a failed or refused run must not keep the lease for the
  // full TTL — the operator route mints a fresh owner per request, so
  // a held lease wedges every retry with `lease_held` even though no
  // driver is running. Release on every throw; releaseLease is a
  // no-op when another coordinator has already taken the lease over
  // (owner/token no longer match), so this cannot free a live lease.
  try {
    return await driveMigrationLoop(
      ports,
      run,
      target,
      config,
      () => lease,
      (next) => {
        lease = next;
      },
    );
  } catch (error) {
    await ports.directory.releaseLease(run.subjectKey, lease).catch(() => {});
    throw error;
  }
}

async function driveMigrationLoop(
  ports: MigrationPorts,
  run: MigrationRun,
  target: Jurisdiction,
  blobCopyConcurrency: number,
  getLease: () => MigrationLease,
  setLease: (lease: MigrationLease) => void,
): Promise<HostedAccountRecord> {
  let lease = getLease();
  const step = async (
    record: HostedAccountRecord,
    event: Parameters<PersistentHostedAccountDirectory["transition"]>[1],
  ) => {
    lease = await ports.directory.acquireLease(run.subjectKey, run.owner, ports.now(), run.leaseTtlMs);
    setLease(lease);
    return ports.directory.transition(record, event, { lease, nowMs: ports.now() });
  };
  const mid = { migration_id: run.migrationId };

  for (let i = 0; i < MAX_STEPS; i++) {
    const record = await current(ports, run.subjectKey);
    if (record.phase === "stable") {
      if (record.jurisdiction === target) {
        await ports.directory.releaseLease(run.subjectKey, lease);
        return record;
      }
      await step(record, { type: "begin", migrationId: run.migrationId, targetJurisdiction: target });
      continue;
    }
    if (record.migrationId !== run.migrationId) {
      throw new FailClosed(409, "migration_in_progress", "another migration is running on this account");
    }
    const other = record.jurisdictionPending as Jurisdiction;
    const epoch = { ...mid, routing_epoch: record.routingEpoch };
    switch (record.phase) {
      case "pending": {
        await expectOk(
          await ports.control(record, record.jurisdiction, "POST", "/v1/migration/freeze", epoch),
          "source freeze",
        );
        await step(record, { type: "freeze-acknowledged", migrationId: run.migrationId });
        break;
      }
      case "frozen": {
        const snapshot = (await expectOk(
          await ports.control(record, record.jurisdiction, "POST", "/v1/migration/snapshot", epoch),
          "source snapshot",
        )) as unknown as MigrationSnapshot;
        await copyBlobsBounded(snapshot.tables.blobs, blobCopyConcurrency, (row) =>
          ports.copyBlob(
            record.bindingId,
            String(row.hash),
            Number(row.size),
            snapshot.client_side_encryption,
            record.jurisdiction,
            other,
          ),
        );
        const imported = await ports.control(
          record,
          other,
          "POST",
          "/v1/migration/import",
          snapshot,
          snapshot.client_side_encryption,
        );
        const importBody = await expectOk(imported, "target import", ["target_staged_other"]);
        if (importBody.error === "target_staged_other") {
          // A stale coordinator's import from an older epoch: clear it
          // and import again.
          await expectOk(await ports.control(record, other, "POST", "/v1/migration/discard", epoch), "target discard");
          await expectOk(
            await ports.control(
              record,
              other,
              "POST",
              "/v1/migration/import",
              snapshot,
              snapshot.client_side_encryption,
            ),
            "target import",
          );
        }
        const status = await expectOk(
          await ports.control(record, other, "GET", "/v1/migration/target"),
          "target status",
        );
        const staged = status.staged as StagedTarget | null;
        if (staged === null || staged.migration_id !== run.migrationId || staged.digest !== snapshot.digest) {
          throw new FailClosed(
            409,
            "migration_step_failed",
            "target check failed: the staged data does not match the source",
          );
        }
        await step(record, { type: "snapshot-verified", migrationId: run.migrationId });
        break;
      }
      case "verified":
        await step(record, { type: "switch", migrationId: run.migrationId });
        break;
      case "switched": {
        await expectOk(
          await ports.control(record, record.jurisdiction, "POST", "/v1/migration/activate", epoch),
          "target activate",
        );
        await expectOk(await ports.control(record, other, "POST", "/v1/migration/seal", epoch), "source seal");
        await step(record, { type: "complete", migrationId: run.migrationId });
        break;
      }
    }
  }
  throw new FailClosed(503, "migration_did_not_settle", "the migration did not reach a stable phase");
}

async function driveMigrationLoop(
  ports: MigrationPorts,
  run: MigrationRun,
  target: Jurisdiction,
  config: { concurrency: number; renewIntervalMs: number | null },
  getLease: () => MigrationLease,
  setLease: (lease: MigrationLease) => void,
): Promise<HostedAccountRecord> {
  let lease = getLease();
  const step = async (
    record: HostedAccountRecord,
    event: Parameters<PersistentHostedAccountDirectory["transition"]>[1],
  ) => {
    lease = await ports.directory.acquireLease(run.subjectKey, run.owner, ports.now(), run.leaseTtlMs);
    setLease(lease);
    return ports.directory.transition(record, event, { lease, nowMs: ports.now() });
  };
  const mid = { migration_id: run.migrationId };

  for (let i = 0; i < MAX_STEPS; i++) {
    const record = await current(ports, run.subjectKey);
    if (record.phase === "stable") {
      if (record.jurisdiction === target) {
        await ports.directory.releaseLease(run.subjectKey, lease);
        return record;
      }
      await step(record, { type: "begin", migrationId: run.migrationId, targetJurisdiction: target });
      continue;
    }
    if (record.migrationId !== run.migrationId) {
      throw new FailClosed(409, "migration_in_progress", "another migration is running on this account");
    }
    const other = record.jurisdictionPending as Jurisdiction;
    const epoch = { ...mid, routing_epoch: record.routingEpoch };
    switch (record.phase) {
      case "pending": {
        await expectOk(
          await ports.control(record, record.jurisdiction, "POST", "/v1/migration/freeze", epoch),
          "source freeze",
        );
        await step(record, { type: "freeze-acknowledged", migrationId: run.migrationId });
        break;
      }
      case "frozen": {
        const snapshot = (await expectOk(
          await ports.control(record, record.jurisdiction, "POST", "/v1/migration/snapshot", epoch),
          "source snapshot",
        )) as unknown as MigrationSnapshot;
        emitProgress(run, { phase: "snapshot", total: snapshot.tables.blobs.length });
        await copyBlobsBounded(
          ports,
          run,
          record.bindingId,
          record.jurisdiction,
          other,
          snapshot.client_side_encryption,
          snapshot.tables.blobs,
          config.concurrency,
          config.renewIntervalMs,
          (next) => {
            lease = next;
            setLease(next);
          },
        );
        emitProgress(run, { phase: "import" });
        const imported = await ports.control(
          record,
          other,
          "POST",
          "/v1/migration/import",
          snapshot,
          snapshot.client_side_encryption,
        );
        const importBody = await expectOk(imported, "target import", ["target_staged_other"]);
        if (importBody.error === "target_staged_other") {
          // A stale coordinator's import from an older epoch: clear it
          // and import again.
          await expectOk(await ports.control(record, other, "POST", "/v1/migration/discard", epoch), "target discard");
          await expectOk(
            await ports.control(
              record,
              other,
              "POST",
              "/v1/migration/import",
              snapshot,
              snapshot.client_side_encryption,
            ),
            "target import",
          );
        }
        const status = await expectOk(
          await ports.control(record, other, "GET", "/v1/migration/target"),
          "target status",
        );
        const staged = status.staged as StagedTarget | null;
        if (staged === null || staged.migration_id !== run.migrationId || staged.digest !== snapshot.digest) {
          throw new FailClosed(
            409,
            "migration_step_failed",
            "target check failed: the staged data does not match the source",
          );
        }
        await step(record, { type: "snapshot-verified", migrationId: run.migrationId });
        break;
      }
      case "verified":
        await step(record, { type: "switch", migrationId: run.migrationId });
        break;
      case "switched": {
        await expectOk(
          await ports.control(record, record.jurisdiction, "POST", "/v1/migration/activate", epoch),
          "target activate",
        );
        await expectOk(await ports.control(record, other, "POST", "/v1/migration/seal", epoch), "source seal");
        await step(record, { type: "complete", migrationId: run.migrationId });
        break;
      }
    }
  }
  throw new FailClosed(503, "migration_did_not_settle", "the migration did not reach a stable phase");
}

/**
 * Abort a migration before its switch: clear the target's staged copy,
 * move the directory back to the source at a fresh epoch, then reopen
 * the source with that epoch (which also refuses any late freeze from
 * a stale coordinator). Resumable like `driveMigration`; aborting after
 * the switch is refused.
 */
export async function abortMigration(
  ports: MigrationPorts,
  run: Omit<MigrationRun, "targetJurisdiction">,
): Promise<HostedAccountRecord> {
  validateRunLeaseInputs(run);
  let lease: MigrationLease = await ports.directory.acquireLease(
    run.subjectKey,
    run.owner,
    ports.now(),
    run.leaseTtlMs,
  );
  // #15828: like driveMigration, a refused or failed abort (e.g. the
  // after-switch refusal below) must release the lease it just took,
  // or it poisons the account for the full TTL.
  try {
    return await abortMigrationBody(ports, run, lease, (next) => {
      lease = next;
    });
  } catch (error) {
    await ports.directory.releaseLease(run.subjectKey, lease).catch(() => {});
    throw error;
  }
}

async function abortMigrationBody(
  ports: MigrationPorts,
  run: Omit<MigrationRun, "targetJurisdiction">,
  initialLease: MigrationLease,
  setLease: (lease: MigrationLease) => void,
): Promise<HostedAccountRecord> {
  let lease: MigrationLease = initialLease;
  let record = await current(ports, run.subjectKey);
  if (record.phase === "switched") {
    throw new FailClosed(
      409,
      "directory_transition_refused",
      "cannot abort after the switch; finish the migration instead",
    );
  }
  if (record.phase !== "stable") {
    if (record.migrationId !== run.migrationId) {
      throw new FailClosed(409, "migration_in_progress", "another migration is running on this account");
    }
    const target = record.jurisdictionPending as Jurisdiction;
    await expectOk(
      await ports.control(record, target, "POST", "/v1/migration/discard", {
        migration_id: run.migrationId,
        routing_epoch: record.routingEpoch,
      }),
      "target discard",
      ["not_staged"],
    );
    lease = await ports.directory.acquireLease(run.subjectKey, run.owner, ports.now(), run.leaseTtlMs);
    setLease(lease);
    record = await ports.directory.transition(
      record,
      { type: "abort", migrationId: run.migrationId },
      { lease, nowMs: ports.now() },
    );
  }
  // Stable at the source: reopen it at the current epoch. Repeating
  // this is harmless, and an unfenced source just raises its floor.
  await expectOk(
    await ports.control(record, record.jurisdiction, "POST", "/v1/migration/unfreeze", {
      migration_id: run.migrationId,
      routing_epoch: record.routingEpoch,
    }),
    "source unfreeze",
  );
  await ports.directory.releaseLease(run.subjectKey, lease);
  return record;
}

/** Production ports: user objects only through `userStub` on the
 * restricted namespace (the caller passes the front door's binding, so
 * the #3400 boundary holds), blob bytes through each jurisdiction's
 * bucket binding. */
export function workerMigrationPorts(
  namespace: ObjectNamespaceLike,
  env: BlobsEnv,
  directory: PersistentHostedAccountDirectory,
): MigrationPorts {
  return {
    directory,
    async control(record, jurisdiction, method, path, body, cse) {
      const headers = new Headers({ "content-type": "application/json", [HDR_MIGRATION]: "1" });
      headers.set(HDR_BINDING, record.bindingId);
      headers.set(HDR_JURISDICTION, jurisdiction);
      headers.set(HDR_ROUTED, "restricted");
      if (cse !== undefined) headers.set(HDR_CSE, cse ? "1" : "0");
      const stub = userStub(namespace, record.bindingId, jurisdiction);
      return stub.fetch(
        new Request(`https://hosted.internal${path}`, {
          method,
          headers,
          body: method === "POST" ? JSON.stringify(body ?? {}) : undefined,
        }),
      );
    },
    async copyBlob(bindingId, hash, size, cse, from, to) {
      const key = blobObjectKey(bindingId, hash, cse);
      const destination = blobsBindingFor(env, to);
      // An existing key is skipped only once its bytes verify; a
      // wrong object under the key is replaced from the source.
      if ((await checkStoredBlob(destination, key, hash, size)).ok) return;
      const source = await checkStoredBlob(blobsBindingFor(env, from), key, hash, size);
      if (!source.ok) {
        throw new FailClosed(
          409,
          "migration_step_failed",
          source.problem === "missing"
            ? `blob copy failed: ${hash} is missing from the source bucket`
            : `blob copy failed: ${hash} in the source bucket does not match its hash or size`,
        );
      }
      await destination.put(key, source.bytes);
      if (!(await checkStoredBlob(destination, key, hash, size)).ok) {
        throw new FailClosed(
          503,
          "migration_step_failed",
          `blob copy failed: ${hash} did not verify in the target bucket after the write`,
        );
      }
    },
    now: () => Date.now(),
  };
}
