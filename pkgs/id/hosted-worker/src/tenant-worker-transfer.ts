/** Freeze, copy, verify and activate one tenant's state in its WFP UserDO.
 * Publish central dispatch only after activation proof; an uncertain
 * activation leaves the source fenced until recovery proves readiness. */
import { FailClosed, SUPPORTED_JURISDICTIONS } from "./routing.ts";
import { tenantWorkerScriptName } from "./tenant-worker-binding.ts";
import type { TenantWorkerActivation } from "./tenancy-registry.ts";
import type { Jurisdiction } from "./routing.ts";
import type { MigrationSnapshot } from "./migration-snapshot.ts";

export interface TenantWorkerTransferPorts {
  sourceState(): Promise<Record<string, unknown>>;
  sourceFence(): Promise<Record<string, unknown>>;
  sourceControl(path: string, body: Record<string, unknown>): Promise<Record<string, unknown>>;
  targetControl(path: string, body?: Record<string, unknown>): Promise<Record<string, unknown>>;
  publish(activation: TenantWorkerActivation): Promise<void>;
}

export interface TenantWorkerTransferInput {
  tenantId: string;
  databaseId: string;
  jurisdiction: Jurisdiction;
  moduleDigest: string;
  activatedAt: string;
}

export type TransferPhase =
  | "preflight"
  | "freeze"
  | "snapshot"
  | "target_check"
  | "discard"
  | "import"
  | "verify_stage"
  | "activate"
  | "publish"
  | "seal"
  | "unfreeze";

export interface TransferPhaseEvent {
  phase: TransferPhase;
  migrationId: string;
  durationMs: number;
  outcome: "ok" | "error";
}

export interface TenantWorkerTransferOptions {
  onPhase?: (event: TransferPhaseEvent) => void;
  now?: () => number;
}

const migrationPattern = /^[A-Za-z0-9._:-]{1,128}$/;
const digestPattern = /^[0-9a-f]{64}$/;

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new FailClosed(503, "tenant_worker_transfer_failed", `${label} returned malformed state`);
  }
  return value as Record<string, unknown>;
}

function activatedRecord(raw: unknown): Record<string, unknown> | null {
  if (raw === null || raw === undefined) return null;
  let value = raw;
  if (typeof raw === "string") {
    try {
      value = JSON.parse(raw);
    } catch {
      throw new FailClosed(503, "tenant_worker_transfer_failed", "target activation record is malformed");
    }
  }
  return record(value, "target activation");
}

function requireOk(raw: unknown, label: string): Record<string, unknown> {
  const value = record(raw, label);
  if (typeof value.error === "string") {
    throw new FailClosed(503, "tenant_worker_transfer_failed", `${label} refused: ${value.error}`);
  }
  return value;
}

/** Run or resume transfer for the deterministic tenant script. Retries
 * reuse the same migration id and can recover after activation but before
 * the central dispatch record is written. */
export async function transferTenantWorkerState(
  input: TenantWorkerTransferInput,
  ports: TenantWorkerTransferPorts,
  options?: TenantWorkerTransferOptions,
): Promise<TenantWorkerActivation> {
  if (
    typeof input.tenantId !== "string" ||
    input.tenantId.trim() === "" ||
    input.tenantId !== input.tenantId.trim() ||
    typeof input.databaseId !== "string"
  ) {
    throw new FailClosed(400, "invalid_worker_activation", "Worker transfer receipt is incomplete");
  }
  if (
    typeof input.jurisdiction !== "string" ||
    !(SUPPORTED_JURISDICTIONS as readonly string[]).includes(input.jurisdiction)
  ) {
    throw new FailClosed(400, "invalid_worker_activation", "Worker transfer jurisdiction is unsupported");
  }
  const databaseId = input.databaseId.toLowerCase();
  let scriptName: string;
  try {
    scriptName = tenantWorkerScriptName(databaseId);
  } catch {
    throw new FailClosed(400, "invalid_worker_activation", "tenant Worker requires a Cloudflare D1 database id");
  }
  if (!digestPattern.test(input.moduleDigest) || !Number.isFinite(Date.parse(input.activatedAt))) {
    throw new FailClosed(400, "invalid_worker_activation", "Worker transfer receipt is incomplete");
  }
  const migrationId = `tenant-worker-${databaseId}`;
  if (!migrationPattern.test(migrationId)) {
    throw new FailClosed(400, "invalid_worker_activation", "tenant Worker migration id is malformed");
  }

  const now = options?.now ?? Date.now;
  const emitPhase = (phase: TransferPhase, startMs: number, outcome: "ok" | "error") => {
    if (!options?.onPhase) return;
    try {
      options.onPhase({
        phase,
        migrationId,
        durationMs: Math.max(0, now() - startMs),
        outcome,
      });
    } catch {
      // Observability listeners must never disrupt transfer or rollback control flow.
    }
  };
  const tracePhase = async <T>(phase: TransferPhase, fn: () => Promise<T>): Promise<T> => {
    const startMs = now();
    try {
      const result = await fn();
      emitPhase(phase, startMs, "ok");
      return result;
    } catch (error) {
      emitPhase(phase, startMs, "error");
      throw error;
    }
  };

  const sourceStatus = await tracePhase("preflight", async () =>
    requireOk(record(await ports.sourceFence(), "source fence"), "source fence"),
  );
  const fence = sourceStatus.fence === null ? null : record(sourceStatus.fence, "source fence record");
  // On a retry use migration control and the bound snapshot identity.
  // Serving reads remain available while fenced, but are unnecessary
  // recovery dependencies and must not alter frozen continuity state.
  if (fence === null) {
    const source = record(await ports.sourceState(), "source state");
    if (
      source.binding_id !== input.tenantId ||
      source.jurisdiction !== input.jurisdiction ||
      typeof source.client_side_encryption !== "boolean"
    ) {
      throw new FailClosed(409, "tenant_worker_source_mismatch", "source UserDO does not match this tenant");
    }
  }
  const epochFloor = sourceStatus.epoch_floor;
  if (typeof epochFloor !== "number" || !Number.isSafeInteger(epochFloor) || epochFloor < 0) {
    throw new FailClosed(503, "tenant_worker_transfer_failed", "source fence epoch is malformed");
  }
  let freezeEpoch: number;
  if (fence !== null) {
    if (fence.migration_id !== migrationId || (fence.state !== "frozen" && fence.state !== "sealed")) {
      throw new FailClosed(409, "tenant_worker_source_fenced", "source UserDO is held by another migration");
    }
    if (typeof fence.routing_epoch !== "number" || !Number.isSafeInteger(fence.routing_epoch)) {
      throw new FailClosed(503, "tenant_worker_transfer_failed", "source fence epoch is malformed");
    }
    freezeEpoch = fence.routing_epoch;
  } else {
    if (epochFloor >= Number.MAX_SAFE_INTEGER) {
      throw new FailClosed(409, "tenant_worker_source_fenced", "source fence epoch cannot advance safely");
    }
    freezeEpoch = epochFloor + 1;
  }
  if (freezeEpoch >= Number.MAX_SAFE_INTEGER) {
    throw new FailClosed(409, "tenant_worker_source_fenced", "source fence epoch cannot advance safely");
  }
  const freeze = { migration_id: migrationId, routing_epoch: freezeEpoch };
  // Unknown status is not evidence of inactivity. Existing fences may
  // belong to a previous attempt whose activation response was lost.
  let targetMayBeActive = true;
  try {
    if (fence === null) {
      await tracePhase("freeze", async () =>
        requireOk(await ports.sourceControl("/v1/migration/freeze", freeze), "source freeze"),
      );
    }
    const snapshot = (await tracePhase("snapshot", async () =>
      record(await ports.sourceControl("/v1/migration/snapshot", freeze), "source snapshot"),
    )) as unknown as MigrationSnapshot;
    if (
      snapshot.migration_id !== migrationId ||
      snapshot.routing_epoch !== freezeEpoch ||
      snapshot.binding_id !== input.tenantId ||
      typeof snapshot.client_side_encryption !== "boolean" ||
      snapshot.digest === undefined ||
      !digestPattern.test(snapshot.digest)
    ) {
      throw new FailClosed(
        409,
        "tenant_worker_snapshot_mismatch",
        "source snapshot does not match the transfer intent",
      );
    }

    const before = await tracePhase("target_check", async () =>
      requireOk(await ports.targetControl("/v1/migration/target"), "target status"),
    );
    if (before.activated === undefined) {
      throw new FailClosed(503, "tenant_worker_transfer_failed", "target status omitted activation proof");
    }
    let activated = activatedRecord(before.activated);
    if (activated !== null) {
      const activationEpochIsValid =
        typeof activated.routing_epoch === "number" &&
        Number.isSafeInteger(activated.routing_epoch) &&
        (fence?.state === "sealed"
          ? activated.routing_epoch === freezeEpoch
          : activated.routing_epoch === freezeEpoch + 1);
      if (
        activated.migration_id !== migrationId ||
        activated.digest !== snapshot.digest ||
        activated.tenant_database_id !== databaseId ||
        !activationEpochIsValid
      ) {
        throw new FailClosed(
          409,
          "tenant_worker_activation_mismatch",
          "target activation proof does not match source state and D1 binding",
        );
      }
    } else {
      // Only this invocation's fresh freeze may be undone. A null status
      // on a retry cannot rule out a previously dispatched activation
      // request that is still in flight.
      targetMayBeActive = fence !== null;
      const staged =
        before.staged === null || before.staged === undefined ? null : record(before.staged, "target staged snapshot");
      if (staged !== null && staged.migration_id !== migrationId) {
        throw new FailClosed(409, "tenant_worker_target_mismatch", "target is staged for another migration");
      }
      if (staged !== null && staged.digest !== snapshot.digest) {
        await tracePhase("discard", async () =>
          requireOk(
            await ports.targetControl("/v1/migration/discard", {
              migration_id: migrationId,
              routing_epoch: freezeEpoch,
            }),
            "stale target discard",
          ),
        );
      }
      const imported = await tracePhase("import", async () =>
        requireOk(
          await ports.targetControl("/v1/migration/import", snapshot as unknown as Record<string, unknown>),
          "target import",
        ),
      );
      if (imported.idempotent !== undefined && typeof imported.idempotent !== "boolean") {
        throw new FailClosed(503, "tenant_worker_transfer_failed", "target import acknowledgement is malformed");
      }
      const stagedResponse = await tracePhase("verify_stage", async () =>
        requireOk(await ports.targetControl("/v1/migration/target"), "target verification"),
      );
      if (stagedResponse.activated !== null) {
        targetMayBeActive = true;
        throw new FailClosed(409, "tenant_worker_activation_mismatch", "target activation changed during staging");
      }
      const verifiedStage = record(stagedResponse.staged, "target staged snapshot");
      if (verifiedStage.migration_id !== migrationId || verifiedStage.digest !== snapshot.digest) {
        throw new FailClosed(409, "tenant_worker_target_mismatch", "target did not retain the source snapshot digest");
      }
      const activationEpoch = freezeEpoch + 1;
      if (!Number.isSafeInteger(activationEpoch)) {
        throw new FailClosed(409, "tenant_worker_source_fenced", "target activation epoch cannot advance safely");
      }
      // Sending activation crosses the rollback boundary: a transport
      // error (or error response) does not prove the target did not commit.
      targetMayBeActive = true;
      const result = await tracePhase("activate", async () =>
        requireOk(
          await ports.targetControl("/v1/migration/activate", {
            migration_id: migrationId,
            routing_epoch: activationEpoch,
            tenant_database_id: databaseId,
          }),
          "target activation",
        ),
      );
      activated = record(result.activated, "target activation result");
      if (
        activated.migration_id !== migrationId ||
        activated.digest !== snapshot.digest ||
        activated.tenant_database_id !== databaseId ||
        activated.routing_epoch !== activationEpoch
      ) {
        throw new FailClosed(
          409,
          "tenant_worker_activation_mismatch",
          "target activation proof does not match source state and D1 binding",
        );
      }
    }

    const proof: TenantWorkerActivation = {
      databaseId,
      scriptName,
      moduleDigest: input.moduleDigest,
      stateDigest: snapshot.digest,
      migrationId,
      activatedAt: input.activatedAt,
    };
    await tracePhase("publish", async () => {
      await ports.publish(proof);
    });
    const activationEpoch = activated?.routing_epoch;
    if (typeof activationEpoch !== "number" || !Number.isSafeInteger(activationEpoch)) {
      throw new FailClosed(503, "tenant_worker_transfer_failed", "target activation epoch is malformed");
    }
    await tracePhase("seal", async () =>
      requireOk(
        await ports.sourceControl("/v1/migration/seal", {
          migration_id: migrationId,
          routing_epoch: activationEpoch,
        }),
        "source seal",
      ),
    );
    return proof;
  } catch (error) {
    // Restore only a fresh source proven safe before any activation attempt.
    // Uncertainty and all resumed transfers retain the source fence.
    if (!targetMayBeActive && fence === null) {
      await tracePhase("unfreeze", async () =>
        ports.sourceControl("/v1/migration/unfreeze", {
          migration_id: migrationId,
          routing_epoch: freezeEpoch + 1,
        }),
      ).catch(() => ({}));
    }
    if (error instanceof FailClosed) throw error;
    throw new FailClosed(503, "tenant_worker_transfer_failed", "tenant state transfer did not complete");
  }
}
