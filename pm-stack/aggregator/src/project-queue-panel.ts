import type { QueueSnapshot } from "./queue.ts";
import { adaptQueueSnapshotForLifecycle, type BrokerLifecycleBase } from "./work-lifecycle-broker.ts";
import { projectWorkView, type WorkView } from "./work-projection.ts";
import type { GhItem, ProjectPoolItem, RefKey } from "./model.ts";

/** The #9921 queue-panel data: the broker snapshot plus the MOB-02
 * lifecycle views projected at this boundary (#20424, design note
 * doc/2026-12-06T06-10-33Z_design_mob-02-runtime-integration-boundary).
 * Additive and optional: absent snapshot or zero joined tasks leaves
 * the snapshot untouched, and the panel renders exactly as before. */
export interface ProjectQueuePanelData extends QueueSnapshot {
  workViews?: WorkView[];
}

/** #20424: wire the MOB-02 lifecycle projection at the #9921
 * project-page boundary. For each broker task whose GitHub join is
 * "dedupe" or "payload", build one projection input via the merged
 * adapter — the base assembled only from sources this context already
 * reads (the page's items map and Project pool) — and project it with
 * projectWorkView. Fail-closed: an unavailable snapshot emits no
 * views; an unjoined task emits no view; session and completion
 * facets stay absent (no readback / receipt source exists at this
 * boundary), so a claimed task never verifies its session binding and
 * a closed issue alone never projects Done. Read-only: no new
 * fetches beyond the source.queue() read the context already makes. */
export function buildProjectWorkViews(
  snapshot: QueueSnapshot | null,
  items: Map<RefKey, GhItem>,
  pool: ProjectPoolItem[],
  generatedAt: string,
): WorkView[] {
  if (!snapshot || !snapshot.available) return [];
  const poolByRef = new Map(pool.map((entry) => [entry.ref, entry]));
  const views: WorkView[] = [];
  for (const task of snapshot.tasks) {
    if (task.join !== "dedupe" && task.join !== "payload") continue;
    if (!task.repo || task.issue === null) continue;
    const ref = `${task.repo}#${task.issue}` as RefKey;
    const item = items.get(ref);
    const poolItem = poolByRef.get(ref);
    const base: BrokerLifecycleBase = {
      work: { authority_id: task.repo, work_id: ref },
      generated_at: generatedAt,
      source_refs: [{ kind: "github_issue", repository_id: task.repo, resource_id: String(task.issue) }],
    };
    if (item) {
      base.github_state = { value: item.state, source: "github", observed_at: item.updatedAt };
      base.github_updated_at = { value: item.updatedAt, source: "github", observed_at: item.updatedAt };
      base.github_labels = { value: item.labels, source: "github", observed_at: item.updatedAt };
      base.github_author = { value: item.author, source: "github", observed_at: item.updatedAt };
    }
    if (poolItem) {
      if (poolItem.status !== null) {
        base.project_status = { value: poolItem.status, source: "github_project", observed_at: poolItem.updatedAt };
      }
      base.project_area = { value: poolItem.area, source: "github_project", observed_at: poolItem.updatedAt };
      base.project_horizon = { value: poolItem.horizon, source: "github_project", observed_at: poolItem.updatedAt };
    }
    views.push(projectWorkView(adaptQueueSnapshotForLifecycle(snapshot, task.id, base)));
  }
  return views;
}

/** Attach the projected views to the queue-panel data, additively:
 * the field is present only when at least one joined task projected. */
export function projectQueuePanelData(
  snapshot: QueueSnapshot | null,
  items: Map<RefKey, GhItem>,
  pool: ProjectPoolItem[],
  generatedAt: string,
): ProjectQueuePanelData | null {
  if (!snapshot) return null;
  const workViews = buildProjectWorkViews(snapshot, items, pool, generatedAt);
  return workViews.length ? { ...snapshot, workViews } : snapshot;
}
