// Usage: node --experimental-transform-types queue_priority_recheck.mjs
// No arguments. One incident, three fixed candidates. Never run a sweep.
// Reuse the Worker verb and D1 store against the already migrated database.
import { D1QueueStore } from "../../pkgs/fleet/hosted-worker/src/d1-queue-store.ts";
import { LIBSQL_QUEUE_SCHEMA } from "../../pkgs/fleet/hosted-worker/src/libsql-queue-store.ts";
import { executeQueueVerb, nativeQueueEnv } from "../../pkgs/fleet/hosted-worker/src/queue.ts";

const candidates = [28856, 28740, 28870];
const reason = "quarantined by claim path: packet failed validation (#5444): packet.priority: 15 is not on the design scale [10, 20, 30, 40, 50, 70, 90]";
const endpoint = "https://api.cloudflare.com/client/v4/accounts/234b866b99ce2b142d7963d8d139cbfa/d1/database/c17186b0-e27f-4b0b-9429-54c1ecf2f4fb/query";

function maintenanceClient(task, query, selected) {
  return {
    async execute({ sql, args }) {
      // Provisioning is outside this job. Refuse schema migrations and any
      // mutation except the guarded release and its normal audit event.
      if (LIBSQL_QUEUE_SCHEMA.includes(sql)) return { rows: [], affectedRowCount: 0 };
      const release = sql.startsWith("UPDATE tasks SET status = ?, last_error = ?, updated_at = ? WHERE id = ? AND ")
        && sql.includes("NOT EXISTS (SELECT 1 FROM leases")
        && sql.includes("MAX(id) FROM events")
        && args[0] === "queued" && args[1] === null && args[3] === task
        && args[4] === selected.eventId && args[5] === "blocked" && args[6] === reason;
      const audit = sql.startsWith("INSERT INTO events (")
        && args[0] === "quarantine-rechecker" && args[1] === task && args[2] === "unblocked";
      if (!sql.startsWith("SELECT ") && !release && !audit) {
        throw new Error("outside incident scope");
      }
      return query(sql, args);
    },
  };
}

export async function recover(query) {
  const env = nativeQueueEnv(() => Math.floor(Date.now() / 1000));
  for (const task of candidates) {
    const selected = { eventId: null };
    const store = new D1QueueStore(maintenanceClient(task, query, selected));
    const row = await store.getTask(task);
    if (row?.status !== "blocked" || row.priority !== 15 || row.last_error !== reason ||
        row.worker_id !== null || row.lease_until !== null || row.ready_condition?.kind === "external") {
      console.log(task, "outside incident scope");
      continue;
    }
    const last = (await store.eventsForTask(task)).at(-1);
    if (last?.kind !== "blocked" || !(Date.parse(last.created_at) < Date.parse("2026-12-24T00:00:00Z")) ||
         !["claim_payload_quarantine", "quarantine_recheck"].includes(last.detail?.via)) {
      console.log(task, "newer event or missing quarantine provenance");
      continue;
    }
    selected.eventId = last.id;
    const result = await executeQueueVerb(store, "quarantine-recheck", { task_id: task }, env);
    if (result.ok !== true || result.row?.outcome !== "released" || result.row.row?.priority !== 15) {
      throw new Error("release not confirmed");
    }
    const confirmed = (await store.eventsForTask(task)).some(event =>
      event.id > last.id && event.kind === "unblocked" && event.detail?.via === "quarantine_recheck");
    if (!confirmed) throw new Error("audit event not confirmed");
    console.log(task, "released at priority 15 and audit event confirmed");
  }
}

if (import.meta.main) {
  if (process.argv.length !== 2) {
    console.error("usage: queue_priority_recheck.mjs (no arguments)");
    process.exit(2);
  }
  const token = process.env.CLOUDFLARE_API_TOKEN;
  if (!token) throw new Error("missing Actions credential");
  try {
    await recover(async (sql, params) => {
      const response = await fetch(endpoint, {
        method: "POST", redirect: "error", signal: AbortSignal.timeout(30000),
        headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" },
        body: JSON.stringify({ sql, params }),
      });
      if (!response.ok) throw new Error("D1 request failed");
      const body = await response.json();
      const result = body.result?.[0];
      if (!body.success || !result?.success) throw new Error("D1 statement failed");
      return { rows: result.results, affectedRowCount: result.meta.changes,
               lastInsertRowId: result.meta.last_row_id };
    });
  } catch {
    console.error("Recheck stopped. Verify the incident rows and event history before retrying.");
    process.exitCode = 1;
  }
}
