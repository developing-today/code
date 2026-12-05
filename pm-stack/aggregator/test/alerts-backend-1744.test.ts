import { describe, expect, test } from "bun:test";
import { AlertsStore, createAlertsStoreGetter, type Incident } from "../src/alerts.ts";
import type { SqlClient } from "../src/sql-client.ts";

class RecordingSql implements SqlClient {
  readonly ref = "alerts-backend-1744-test";
  readonly statements: string[] = [];
  failWhen: ((statement: string) => boolean) | null = null;

  async query<T = Record<string, unknown>>(statement: string): Promise<T[]> {
    this.statements.push(statement);
    if (this.failWhen?.(statement)) throw new Error("fake shared alert ledger failure");

    if (/insert into (?:alerts\.incidents|public\.agg_alerts_incidents)/i.test(statement)) {
      const row: Incident = {
        id: "incident-1",
        source: "test",
        incident_key: "one",
        severity: "warning",
        title: "test incident",
        body: null,
        status: "open",
        first_seen_at: "2026-12-05T00:00:00.000Z",
        last_seen_at: "2026-12-05T00:00:00.000Z",
        delivered_at: null,
        escalated_at: null,
        acked_at: null,
        closed_at: null,
        occurrences: 1,
      };
      return [row as unknown as T];
    }
    if (/insert into push_sends/i.test(statement)) return [{ id: 7 } as unknown as T];
    return [];
  }
}

async function makeStore(alertsBackend?: string) {
  const ledger = new RecordingSql();
  const pushRegistry = new RecordingSql();
  const getStore = createAlertsStoreGetter(
    async () => ledger,
    async () => pushRegistry,
    {
      PM_AGG_ALERTS_BACKEND: alertsBackend,
      PM_PUSH_REGISTRY_BACKEND: "d1",
    } as NodeJS.ProcessEnv,
  );
  const store = await getStore();
  if (!store) throw new Error("fake alert-ledger client was not available");
  return { store, ledger, pushRegistry };
}

describe("alerts ledger backend selection (#1744 slice 3)", () => {
  test("default keeps incident, event, and send history on the existing alerts tables", async () => {
    const { store, ledger } = await makeStore();
    await store.listIncidents();
    await store.recentEvents();
    await store.listSends();

    expect(ledger.statements.some((sql) => /from alerts\.incidents/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /from alerts\.incident_events/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /from alerts\.notification_sends/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /public\.agg_alerts_/i.test(sql))).toBe(false);
  });

  test("shared mode routes incident, event, and notification-send reads and writes to agg_alerts only", async () => {
    const { store, ledger, pushRegistry } = await makeStore("shared");
    await store.listIncidents();
    await store.recentEvents();
    await store.listSends();
    await store.postIncident({ source: "test", key: "one", severity: "warning", title: "test incident" });
    await store.logSend({ class: "incident", objectRef: "incident-1", incidentId: "incident-1", outcome: "sent" });

    expect(ledger.statements.some((sql) => /from public\.agg_alerts_incidents/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /from public\.agg_alerts_incident_events/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /from public\.agg_alerts_notification_sends/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /insert into public\.agg_alerts_incidents/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /insert into public\.agg_alerts_incident_events/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /insert into public\.agg_alerts_notification_sends/i.test(sql))).toBe(true);
    expect(ledger.statements.some((sql) => /alerts\.(incidents|incident_events|notification_sends)/i.test(sql))).toBe(false);
    expect(ledger.statements.some((sql) => /push_(endpoints|preferences|sends)|p256dh|auth/i.test(sql))).toBe(false);
    expect(pushRegistry.statements.some((sql) => /push_sends/i.test(sql))).toBe(true);
  });

  test("shared-mode ledger failure rejects without falling back to legacy alerts tables", async () => {
    const { store, ledger } = await makeStore("shared");
    ledger.failWhen = (sql) => /public\.agg_alerts_incidents/i.test(sql);

    await expect(store.listIncidents()).rejects.toThrow("fake shared alert ledger failure");
    expect(ledger.statements.some((sql) => /from alerts\.incidents/i.test(sql))).toBe(false);
  });

  test("unknown backend is rejected before constructing a store", async () => {
    const ledger = new RecordingSql();
    const getStore = createAlertsStoreGetter(
      async () => ledger,
      async () => new RecordingSql(),
      { PM_AGG_ALERTS_BACKEND: "typo" } as NodeJS.ProcessEnv,
    );

    await expect(getStore()).rejects.toThrow("PM_AGG_ALERTS_BACKEND");
    expect(ledger.statements).toEqual([]);
  });
});
