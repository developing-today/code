// Live wiring for an operator-selected migration window. No public request
// selects a principal, a phase, a cursor, a limit, or a database.
import { backfillLegacyPrimary, backfillPrimaryNamespaces, checkPrimaryPage } from "./namespace-backfill.mjs";
import { readPrimaryHome } from "./namespace-registry.mjs";

export const primaryMaintenancePath = "/internal/namespace/primary-backfill";
const origin = "https://catalog.internal";
const enabled = env => env.PRIMARY_NAMESPACE_MIGRATION === "primary-v1";
const empty = status => new Response(null, { status, headers: { "cache-control": "no-store" } });

// Scheduled delivery can be repeated or out of order. Only a successfully
// committed page advances the clock. A lost reply reuses the same cursor.
export async function scheduledPrimary(controller, env) {
  if (!enabled(env) || controller.cron !== "*/5 * * * *") return;
  const at = controller.scheduledTime;
  if (!Number.isSafeInteger(at) || at <= 0) throw Error("Invalid maintenance time");
  const catalog = env.STORE.get(env.STORE.idFromName("catalog"));
  const response = await catalog.fetch(new Request(origin + primaryMaintenancePath, {
    method: "POST", headers: { "x-primary-scheduled-at": String(at) },
  }));
  if (response.status !== 202 && response.status !== 204) throw Error("Namespace maintenance paused");
  console.log(JSON.stringify({ task: "primary-v1", done: response.status === 204 }));
}

// Construct once per catalog instance. Do not block unrelated requests
// during D1 or signing awaits, or take the shared save/run/package alarm.
export function primaryMaintenance(state, env, accounts) {
  let busy = false;
  return async request => {
    if (!enabled(env) || request.url !== origin + primaryMaintenancePath ||
      request.method !== "POST" || request.body !== null ||
      !state.id.equals(env.STORE.idFromName("catalog"))) return empty(404);
    const raw = request.headers.get("x-primary-scheduled-at");
    const at = Number(raw);
    if (!Number.isSafeInteger(at) || at <= 0 || String(at) !== raw) return empty(400);
    if (busy) return empty(409);
    busy = true;
    try {
      const { sql } = accounts;
      sql("CREATE TABLE IF NOT EXISTS primary_migration(slot INTEGER PRIMARY KEY, phase TEXT NOT NULL, at INTEGER NOT NULL)");
      const row = sql("SELECT phase,at FROM primary_migration WHERE slot=1")[0];
      if (row?.phase === "done") return empty(204);
      if (row && at <= row.at) return empty(202);
      if (!sql("SELECT 1 FROM namespace_signer WHERE slot=1").length) return empty(503);
      let phase, checkpoint;
      if (!row || row.phase === "accounts") {
        phase = (await backfillPrimaryNamespaces(accounts)).done ? "names" : "accounts";
      } else if (row.phase === "names") {
        phase = (await backfillLegacyPrimary(accounts, env)).done ? "verify" : "names";
        if (phase === "verify") {
          sql("CREATE TABLE IF NOT EXISTS primary_verification(slot INTEGER PRIMARY KEY, data TEXT NOT NULL)");
          checkpoint = await checkPrimaryPage(accounts);
        }
      } else if (row.phase === "verify") {
        const previous = JSON.parse(sql("SELECT data FROM primary_verification WHERE slot=1")[0].data);
        checkpoint = await checkPrimaryPage(accounts, previous);
        phase = "verify";
      } else return empty(503);
      if (checkpoint && !checkpoint.pages.length) phase = "done";
      state.storage.transactionSync(() => {
        if (checkpoint && checkpoint.home !== readPrimaryHome(sql)) throw Error("Namespace home changed");
        if (checkpoint) sql("INSERT OR REPLACE INTO primary_verification VALUES(1,?)", JSON.stringify(checkpoint));
        sql("INSERT OR REPLACE INTO primary_migration VALUES(1,?,?)", phase, at);
      });
      return empty(phase === "done" ? 204 : 202);
    } catch {
      // No private actor, spelling or database diagnostic in a cron log.
      return empty(503);
    } finally {
      busy = false;
    }
  };
}
