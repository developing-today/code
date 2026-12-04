import { describe, expect, test } from "bun:test";
import {
  backfillAlertsToRemote,
  parseAlertsBackfillFile,
  type AlertIncidentRow,
  type AlertsExport,
  type AlertsRemote,
} from "../src/alerts-backfill.ts";

function incident(overrides: Record<string, unknown> = {}) {
  return {
    id: "inc_1",
    source: "ci-watch",
    incident_key: "main-ci",
    severity: "critical",
    title: "main CI failure",
    body: null,
    status: "open",
    first_seen_at: "2026-11-29T10:00:00Z",
    last_seen_at: "2026-11-29T11:00:00Z",
    delivered_at: null,
    escalated_at: null,
    acked_at: null,
    closed_at: null,
    occurrences: 2,
    ...overrides,
  };
}

function event(overrides: Record<string, unknown> = {}) {
  return {
    id: 1,
    incident_id: "inc_1",
    at: "2026-11-29T10:00:00Z",
    kind: "opened",
    detail: { run: 123 },
    ...overrides,
  };
}

function send(overrides: Record<string, unknown> = {}) {
  return {
    id: 7,
    class: "incident",
    object_ref: "inc_1",
    incident_id: "inc_1",
    outcome: "delivered",
    sent_at: "2026-11-29T10:00:05Z",
    created_at: "2026-11-29T10:00:05Z",
    acted_on_at: null,
    ...overrides,
  };
}

function envelope(overrides: Partial<Record<string, unknown>> = {}) {
  return {
    incidents: [incident()],
    incident_events: [event()],
    notification_sends: [send()],
    ...overrides,
  };
}

function remoteWith(initial: AlertsExport, calls: string[] = []): AlertsRemote {
  const state: AlertsExport = {
    incidents: initial.incidents.map((row) => ({ ...row })),
    incident_events: initial.incident_events.map((row) => ({ ...row, detail: row.detail ? { ...row.detail } : null })),
    notification_sends: initial.notification_sends.map((row) => ({ ...row })),
  };
  const copy = (source: AlertsExport): AlertsExport => ({
    incidents: source.incidents.map((row) => ({ ...row })),
    incident_events: source.incident_events.map((row) => ({
      ...row,
      detail: row.detail ? { ...row.detail } : null,
    })),
    notification_sends: source.notification_sends.map((row) => ({ ...row })),
  });
  return {
    async loadAll() {
      return copy(state);
    },
    async insertIncidents(rows: readonly AlertIncidentRow[]) {
      calls.push("incidents");
      state.incidents.push(...rows.map((row) => ({ ...row })));
    },
    async insertIncidentEvents(rows) {
      calls.push("events");
      state.incident_events.push(
        ...rows.map((row) => ({ ...row, detail: row.detail ? { ...row.detail } : null })),
      );
    },
    async insertNotificationSends(rows) {
      calls.push("sends");
      state.notification_sends.push(...rows.map((row) => ({ ...row })));
    },
  };
}

const empty: AlertsExport = { incidents: [], incident_events: [], notification_sends: [] };

describe("agg_alerts_* backfill", () => {
  test("dry-run plans the id-keyed union and preserves remote-only rows", async () => {
    const remote = remoteWith(parseAlertsBackfillFile(envelope()));
    const bigger = parseAlertsBackfillFile(
      envelope({
        incidents: [incident(), incident({ id: "inc_2", incident_key: "backup-watch" })],
        incident_events: [event(), event({ id: 2, incident_id: "inc_2", kind: "opened" })],
      }),
    );
    const result = await backfillAlertsToRemote(bigger, remote, false);

    expect(result).toMatchObject({ mode: "dry-run", sourceCount: 5, alreadyPresent: 3, imported: 2, verified: false });
    expect(result.conflictingKeys).toEqual([]);
    expect((await remote.loadAll()).incidents).toHaveLength(1);
  });

  test("apply inserts incidents before events and sends, and verifies the full source on readback", async () => {
    const calls: string[] = [];
    const remote = remoteWith(empty, calls);
    const source = parseAlertsBackfillFile(envelope());
    const result = await backfillAlertsToRemote(source, remote, true);

    expect(result).toMatchObject({ mode: "apply", sourceCount: 3, imported: 3, verified: true });
    expect(calls).toEqual(["incidents", "events", "sends"]);
    expect((await remote.loadAll()).notification_sends).toHaveLength(1);
  });

  test("different content under the same id is a conflict and writes nothing", async () => {
    const calls: string[] = [];
    const remote = remoteWith(parseAlertsBackfillFile(envelope()), calls);
    const changed = parseAlertsBackfillFile(envelope({ incidents: [incident({ occurrences: 3 })] }));
    const result = await backfillAlertsToRemote(changed, remote, true);

    expect(result.conflictingKeys).toEqual(["incident:inc_1"]);
    expect(result.imported).toBe(0);
    expect(result.verified).toBe(false);
    expect(calls).toEqual([]);
  });

  test("a legacy send carrying only `at` resolves sent_at and created_at from it", async () => {
    const { sent_at: _s, created_at: _c, ...legacy } = send();
    const rows = parseAlertsBackfillFile(envelope({ notification_sends: [{ ...legacy, at: "2026-11-29T10:00:05Z" }] }));
    expect(rows.notification_sends[0]!.sent_at).toBe("2026-11-29T10:00:05.000Z");
    expect(rows.notification_sends[0]!.created_at).toBe("2026-11-29T10:00:05.000Z");
  });

  test("an explicit sent_at wins over the legacy `at`, and explicit created_at wins over both", async () => {
    const rows = parseAlertsBackfillFile(
      envelope({
        notification_sends: [send({ at: "2026-11-29T09:59:00Z", created_at: "2026-11-29T10:00:06Z" })],
      }),
    );
    expect(rows.notification_sends[0]!.sent_at).toBe("2026-11-29T10:00:05.000Z");
    expect(rows.notification_sends[0]!.created_at).toBe("2026-11-29T10:00:06.000Z");
  });

  test("rejects a non-object envelope, a missing table and a duplicate id", () => {
    expect(() => parseAlertsBackfillFile([incident()])).toThrow(/must be an object/);
    expect(() => parseAlertsBackfillFile({ incidents: [] })).toThrow(/incident_events must be an array/);
    expect(() => parseAlertsBackfillFile(envelope({ incidents: [incident(), incident()] }))).toThrow(
      /duplicate alert incident key/,
    );
  });

  test("rejects an unknown severity, status and event kind", () => {
    expect(() => parseAlertsBackfillFile(envelope({ incidents: [incident({ severity: "urgent" })] }))).toThrow(
      /unknown severity/,
    );
    expect(() => parseAlertsBackfillFile(envelope({ incidents: [incident({ status: "pending" })] }))).toThrow(
      /unknown status/,
    );
    expect(() => parseAlertsBackfillFile(envelope({ incident_events: [event({ kind: "noted" })] }))).toThrow(
      /unknown kind/,
    );
  });

  test("rejects an event or send naming an incident the export does not carry", () => {
    expect(() => parseAlertsBackfillFile(envelope({ incident_events: [event({ incident_id: "inc_nope" })] }))).toThrow(
      /names unknown incident/,
    );
    expect(() => parseAlertsBackfillFile(envelope({ notification_sends: [send({ incident_id: "inc_nope" })] }))).toThrow(
      /names unknown incident/,
    );
  });

  test("rejects a send with no timestamp to resolve and a non-integer id", () => {
    const { sent_at: _s, created_at: _c, ...bare } = send();
    expect(() => parseAlertsBackfillFile(envelope({ notification_sends: [bare] }))).toThrow(/no sent_at, at or created_at/);
    expect(() => parseAlertsBackfillFile(envelope({ incident_events: [event({ id: 1.5 })] }))).toThrow(
      /id must be an integer/,
    );
    expect(() => parseAlertsBackfillFile(envelope({ notification_sends: [send({ id: "7" })] }))).toThrow(
      /id must be an integer/,
    );
  });

  test("rejects a non-object event detail and a zero occurrence count", () => {
    expect(() => parseAlertsBackfillFile(envelope({ incident_events: [event({ detail: "run 123" })] }))).toThrow(
      /detail must be an object or null/,
    );
    expect(() => parseAlertsBackfillFile(envelope({ incidents: [incident({ occurrences: 0 })] }))).toThrow(
      /occurrences must be a positive integer/,
    );
  });
});
