import type { QueueSnapshot } from "./queue.ts";
import type { WorkProjectionInput } from "./work-projection.ts";

/** Projection context excluding the queue-owned lifecycle facets. */
export type BrokerLifecycleBase = Omit<WorkProjectionInput, "broker_observed_at" | "queue" | "claim">;

/**
 * Adapt one existing read-only queue snapshot into lifecycle projection input.
 * The broker observation is the snapshot's fetchedAt, never projection time.
 * A missing/unavailable/invalid source removes queue evidence so it cannot
 * promote work. Session binding remains unknown: queue rows do not prove it.
 */
export function adaptQueueSnapshotForLifecycle(
  snapshot: QueueSnapshot,
  taskId: number,
  base: BrokerLifecycleBase,
): WorkProjectionInput {
  const task = snapshot.tasks.find((candidate) => candidate.id === taskId);
  const observedAt = snapshot.available ? fetchedAtIso(snapshot.fetchedAt) : null;
  if (observedAt === null || !task) return { ...base };

  const observedMs = Date.parse(observedAt);
  const leaseMs = task.leaseUntil === null ? Number.NaN : Date.parse(task.leaseUntil);
  return {
    ...base,
    broker_observed_at: observedAt,
    queue: {
      parked: task.status === "parked" ? { reason: "broker_task_parked" } : undefined,
      blocked: task.status === "blocked",
    },
    claim:
      task.status === "claimed"
        ? {
            state: "claimed",
            worker: task.worker ?? undefined,
            lane: task.lane ?? undefined,
            fresh: Number.isFinite(leaseMs) && leaseMs > observedMs,
            session_binding: "unknown",
          }
        : { state: "unclaimed", session_binding: "unknown" },
  };
}

function fetchedAtIso(fetchedAt: number): string | null {
  if (!Number.isFinite(fetchedAt)) return null;
  try {
    const date = new Date(fetchedAt);
    return Number.isFinite(date.getTime()) ? date.toISOString() : null;
  } catch {
    return null;
  }
}
