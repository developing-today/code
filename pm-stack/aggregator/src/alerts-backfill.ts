/** One agg_alerts_incidents row: one Incident record under its id
 * (migration 20261129_0003). The export carries the store's own row
 * shape (aggregator/src/alerts.ts Incident), timestamps normalized
 * to ISO-8601 UTC so a row never round-trips to a different record
 * than the live store would hold. */
export interface AlertIncidentRow {
  id: string;
  source: string;
  incident_key: string;
  severity: "critical" | "warning" | "info";
  title: string;
  body: string | null;
  status: "open" | "acked" | "closed";
  first_seen_at: string;
  last_seen_at: string;
  delivered_at: string | null;
  escalated_at: string | null;
  acked_at: string | null;
  closed_at: string | null;
  occurrences: number;
}

/** One agg_alerts_incident_events row: one IncidentEvent under its
 * numeric id. The reader's mirror fields (source / incident_key /
 * title) are read-time joins, not stored columns, so the export does
 * not carry them. */
export interface AlertIncidentEventRow {
  id: number;
  incident_id: string;
  at: string;
  kind: "opened" | "duplicate_suppressed" | "delivered" | "escalated" | "acked" | "closed" | "reopened";
  detail: Record<string, unknown> | null;
}

/** One agg_alerts_notification_sends row: one notification send
 * under its numeric id. The live reader shape (NotificationSendRow)
 * declares no id — the agg table keys on the live row's id, so the
 * export carries it explicitly. Timestamps are the resolved values:
 * sent_at is the row's explicit sent_at when present, else the live
 * table's defaulted send-time column (`at`); created_at is the
 * row's explicit created_at when present, else the resolved
 * sent_at. The importer states this normalization here (the #14419
 * legacy shape) — it never invents a timestamp, and a send with no
 * timestamp at all is refused. */
export interface AlertNotificationSendRow {
  id: number;
  class: string;
  object_ref: string;
  incident_id: string | null;
  outcome: string;
  sent_at: string | null;
  created_at: string;
  acted_on_at: string | null;
}

/** The alerts export envelope: the three alerts stores in their own
 * row shapes, ids preserved (0137-D successor-wake shape). */
export interface AlertsExport {
  incidents: AlertIncidentRow[];
  incident_events: AlertIncidentEventRow[];
  notification_sends: AlertNotificationSendRow[];
}

/** Backfill and the later live writer share this narrow remote contract. */
export interface AlertsRemote {
  loadAll(): Promise<AlertsExport>;
  insertIncidents(rows: readonly AlertIncidentRow[]): Promise<void>;
  insertIncidentEvents(rows: readonly AlertIncidentEventRow[]): Promise<void>;
  insertNotificationSends(rows: readonly AlertNotificationSendRow[]): Promise<void>;
}

export interface AlertsBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  alreadyPresent: number;
  imported: number;
  conflictingKeys: string[];
  verified: boolean;
}

const SEVERITIES: ReadonlySet<string> = new Set(["critical", "warning", "info"]);
const INCIDENT_STATUSES: ReadonlySet<string> = new Set(["open", "acked", "closed"]);
const EVENT_KINDS: ReadonlySet<string> = new Set([
  "opened",
  "duplicate_suppressed",
  "delivered",
  "escalated",
  "acked",
  "closed",
  "reopened",
]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function requiredString(row: Record<string, unknown>, field: string, what: string): string {
  const value = row[field];
  if (typeof value !== "string") throw new Error(`invalid ${what}: ${field} must be a string`);
  if (value.trim() === "") throw new Error(`invalid ${what}: ${field} must be non-empty`);
  return value;
}

function optionalString(row: Record<string, unknown>, field: string, what: string): string | null {
  const value = row[field];
  if (value === undefined || value === null) return null;
  if (typeof value !== "string") throw new Error(`invalid ${what}: ${field} must be a string or null`);
  return value;
}

function requiredInstant(row: Record<string, unknown>, field: string, what: string): string {
  const value = row[field];
  if (typeof value !== "string") throw new Error(`invalid ${what}: ${field} must be a timestamp string`);
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error(`invalid ${what}: ${field} is not parseable`);
  return new Date(epoch).toISOString();
}

function optionalInstant(row: Record<string, unknown>, field: string, what: string): string | null {
  const value = row[field];
  if (value === undefined || value === null) return null;
  if (typeof value !== "string") throw new Error(`invalid ${what}: ${field} must be a timestamp string or null`);
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error(`invalid ${what}: ${field} is not parseable`);
  return new Date(epoch).toISOString();
}

/** A timestamp the row may carry under any of several legacy field
 * names, resolved in the order the envelope decision states. */
function resolvedInstant(row: Record<string, unknown>, fields: readonly string[], what: string): string | null {
  for (const field of fields) {
    const resolved = optionalInstant(row, field, what);
    if (resolved !== null) return resolved;
  }
  return null;
}

function requiredId(row: Record<string, unknown>, what: string): number {
  const value = row.id;
  if (typeof value !== "number" || !Number.isInteger(value)) {
    throw new Error(`invalid ${what}: id must be an integer`);
  }
  return value;
}

function parseIncident(value: unknown, index: number): AlertIncidentRow {
  const what = `alert incident at row ${index}`;
  if (!isRecord(value)) throw new Error(`invalid ${what}: expected an object`);
  const severity = requiredString(value, "severity", what);
  if (!SEVERITIES.has(severity)) throw new Error(`invalid ${what}: unknown severity ${JSON.stringify(severity)}`);
  const status = requiredString(value, "status", what);
  if (!INCIDENT_STATUSES.has(status)) throw new Error(`invalid ${what}: unknown status ${JSON.stringify(status)}`);
  const occurrences = value.occurrences;
  if (typeof occurrences !== "number" || !Number.isInteger(occurrences) || occurrences < 1) {
    throw new Error(`invalid ${what}: occurrences must be a positive integer`);
  }
  return {
    id: requiredString(value, "id", what),
    source: requiredString(value, "source", what),
    incident_key: requiredString(value, "incident_key", what),
    severity: severity as AlertIncidentRow["severity"],
    title: requiredString(value, "title", what),
    body: optionalString(value, "body", what),
    status: status as AlertIncidentRow["status"],
    first_seen_at: requiredInstant(value, "first_seen_at", what),
    last_seen_at: requiredInstant(value, "last_seen_at", what),
    delivered_at: optionalInstant(value, "delivered_at", what),
    escalated_at: optionalInstant(value, "escalated_at", what),
    acked_at: optionalInstant(value, "acked_at", what),
    closed_at: optionalInstant(value, "closed_at", what),
    occurrences,
  };
}

function parseIncidentEvent(value: unknown, index: number): AlertIncidentEventRow {
  const what = `alert incident event at row ${index}`;
  if (!isRecord(value)) throw new Error(`invalid ${what}: expected an object`);
  const kind = requiredString(value, "kind", what);
  if (!EVENT_KINDS.has(kind)) throw new Error(`invalid ${what}: unknown kind ${JSON.stringify(kind)}`);
  let detail: Record<string, unknown> | null = null;
  if (value.detail !== undefined && value.detail !== null) {
    if (!isRecord(value.detail)) throw new Error(`invalid ${what}: detail must be an object or null`);
    detail = value.detail;
  }
  return {
    id: requiredId(value, what),
    incident_id: requiredString(value, "incident_id", what),
    at: requiredInstant(value, "at", what),
    kind: kind as AlertIncidentEventRow["kind"],
    detail,
  };
}

function parseNotificationSend(value: unknown, index: number): AlertNotificationSendRow {
  const what = `alert notification send at row ${index}`;
  if (!isRecord(value)) throw new Error(`invalid ${what}: expected an object`);
  // Envelope decision (stated on the claiming lane's note and the
  // PR): sent_at resolves explicit sent_at, else the legacy `at`;
  // created_at resolves explicit created_at, else the resolved
  // sent_at. A send carrying no timestamp at all cannot be placed
  // in the ledger without inventing one, so it is refused.
  const sent_at = resolvedInstant(value, ["sent_at", "at"], what);
  const created_at = resolvedInstant(value, ["created_at"], what) ?? sent_at;
  if (created_at === null) throw new Error(`invalid ${what}: no sent_at, at or created_at timestamp to resolve`);
  return {
    id: requiredId(value, what),
    class: requiredString(value, "class", what),
    object_ref: requiredString(value, "object_ref", what),
    incident_id: optionalString(value, "incident_id", what),
    outcome: requiredString(value, "outcome", what),
    sent_at,
    created_at,
    acted_on_at: optionalInstant(value, "acted_on_at", what),
  };
}

function parseTable<T>(value: unknown, name: string, parse: (candidate: unknown, index: number) => T): T[] {
  if (!Array.isArray(value)) throw new Error(`alerts export ${name} must be an array`);
  return value.map((candidate, index) => parse(candidate, index));
}

function rejectDuplicateKeys<T>(rows: readonly T[], key: (row: T) => string, what: string): void {
  const seen = new Set<string>();
  for (const row of rows) {
    const k = key(row);
    if (seen.has(k)) throw new Error(`duplicate ${what} key ${JSON.stringify(k)}`);
    seen.add(k);
  }
}

/** Parse without the alerts loader's filter-and-degrade recovery
 * behavior: a backfill either imports the whole export faithfully
 * or refuses it. Referential shape is part of the parse — an event
 * or send naming an incident the export does not carry would fail
 * the agg tables' foreign keys at insert time, so it is refused
 * here, before any write. */
export function parseAlertsBackfillFile(value: unknown): AlertsExport {
  if (!isRecord(value))
    throw new Error("alerts export must be an object with incidents, incident_events and notification_sends");
  const parsed: AlertsExport = {
    incidents: parseTable(value.incidents, "incidents", parseIncident),
    incident_events: parseTable(value.incident_events, "incident_events", parseIncidentEvent),
    notification_sends: parseTable(value.notification_sends, "notification_sends", parseNotificationSend),
  };
  rejectDuplicateKeys(parsed.incidents, incidentKey, "alert incident");
  rejectDuplicateKeys(parsed.incident_events, incidentEventKey, "alert incident event");
  rejectDuplicateKeys(parsed.notification_sends, notificationSendKey, "alert notification send");
  const incidentIds = new Set(parsed.incidents.map((row) => row.id));
  for (const event of parsed.incident_events) {
    if (!incidentIds.has(event.incident_id)) {
      throw new Error(`alert incident event ${event.id} names unknown incident ${JSON.stringify(event.incident_id)}`);
    }
  }
  for (const send of parsed.notification_sends) {
    if (send.incident_id !== null && !incidentIds.has(send.incident_id)) {
      throw new Error(`alert notification send ${send.id} names unknown incident ${JSON.stringify(send.incident_id)}`);
    }
  }
  return parsed;
}

export function incidentKey(row: AlertIncidentRow): string {
  return `incident:${row.id}`;
}

export function incidentEventKey(row: AlertIncidentEventRow): string {
  return `event:${row.id}`;
}

export function notificationSendKey(row: AlertNotificationSendRow): string {
  return `send:${row.id}`;
}

/** Key-sorted JSON so a detail object read back through the Turso
 * bridge compares equal to the export's own spelling of it. */
function stableStringify(value: unknown): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value) ?? "null";
  if (Array.isArray(value)) return `[${value.map((entry) => stableStringify(entry)).join(",")}]`;
  const entries = Object.entries(value as Record<string, unknown>)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([k, v]) => `${JSON.stringify(k)}:${stableStringify(v)}`);
  return `{${entries.join(",")}}`;
}

function instant(value: string): string {
  return new Date(value).toISOString();
}

function canonicalIncident(row: AlertIncidentRow): string {
  return JSON.stringify({
    id: row.id,
    source: row.source,
    incident_key: row.incident_key,
    severity: row.severity,
    title: row.title,
    body: row.body,
    status: row.status,
    first_seen_at: instant(row.first_seen_at),
    last_seen_at: instant(row.last_seen_at),
    delivered_at: row.delivered_at === null ? null : instant(row.delivered_at),
    escalated_at: row.escalated_at === null ? null : instant(row.escalated_at),
    acked_at: row.acked_at === null ? null : instant(row.acked_at),
    closed_at: row.closed_at === null ? null : instant(row.closed_at),
    occurrences: row.occurrences,
  });
}

function canonicalIncidentEvent(row: AlertIncidentEventRow): string {
  return JSON.stringify({
    id: row.id,
    incident_id: row.incident_id,
    at: instant(row.at),
    kind: row.kind,
    detail: row.detail === null ? null : stableStringify(row.detail),
  });
}

function canonicalNotificationSend(row: AlertNotificationSendRow): string {
  return JSON.stringify({
    id: row.id,
    class: row.class,
    object_ref: row.object_ref,
    incident_id: row.incident_id,
    outcome: row.outcome,
    sent_at: row.sent_at === null ? null : instant(row.sent_at),
    created_at: instant(row.created_at),
    acted_on_at: row.acted_on_at === null ? null : instant(row.acted_on_at),
  });
}

export interface AlertsBackfillPlan {
  imports: AlertsExport;
  alreadyPresent: number;
  conflictingKeys: string[];
}

function planTable<T>(
  source: readonly T[],
  existing: readonly T[],
  key: (row: T) => string,
  canonical: (row: T) => string,
  what: string,
): { imports: T[]; alreadyPresent: number; conflictingKeys: string[] } {
  const byKey = new Map<string, T>();
  for (const row of existing) {
    if (byKey.has(key(row))) throw new Error(`duplicate remote ${what} key ${JSON.stringify(key(row))}`);
    byKey.set(key(row), row);
  }
  const imports: T[] = [];
  const conflictingKeys: string[] = [];
  let alreadyPresent = 0;
  for (const row of source) {
    const current = byKey.get(key(row));
    if (!current) imports.push(row);
    else if (canonical(current) === canonical(row)) alreadyPresent++;
    else conflictingKeys.push(key(row));
  }
  return { imports, alreadyPresent, conflictingKeys };
}

/** Id-keyed merge oracle, per table: identical rows stay, absent
 * rows append, and different content under one key is an
 * all-or-nothing conflict. Incidents mutate in place in the live
 * store, so a backfill never overwrites a row a live update may
 * already have advanced. The plan also refuses an event or send
 * whose incident is in neither the source nor the remote — the agg
 * foreign keys would refuse it at insert time, after the incidents
 * had already landed. */
export function planAlertsBackfill(source: AlertsExport, existing: AlertsExport): AlertsBackfillPlan {
  const incidents = planTable(source.incidents, existing.incidents, incidentKey, canonicalIncident, "alert incident");
  const events = planTable(
    source.incident_events,
    existing.incident_events,
    incidentEventKey,
    canonicalIncidentEvent,
    "alert incident event",
  );
  const sends = planTable(
    source.notification_sends,
    existing.notification_sends,
    notificationSendKey,
    canonicalNotificationSend,
    "alert notification send",
  );
  const knownIncidents = new Set<string>([
    ...existing.incidents.map((row) => row.id),
    ...source.incidents.map((row) => row.id),
  ]);
  for (const event of events.imports) {
    if (!knownIncidents.has(event.incident_id)) {
      throw new Error(`alert incident event ${event.id} names unknown incident ${JSON.stringify(event.incident_id)}`);
    }
  }
  for (const send of sends.imports) {
    if (send.incident_id !== null && !knownIncidents.has(send.incident_id)) {
      throw new Error(`alert notification send ${send.id} names unknown incident ${JSON.stringify(send.incident_id)}`);
    }
  }
  return {
    imports: {
      incidents: incidents.imports,
      incident_events: events.imports,
      notification_sends: sends.imports,
    },
    alreadyPresent: incidents.alreadyPresent + events.alreadyPresent + sends.alreadyPresent,
    conflictingKeys: [...incidents.conflictingKeys, ...events.conflictingKeys, ...sends.conflictingKeys],
  };
}

function rowCount(export_: AlertsExport): number {
  return export_.incidents.length + export_.incident_events.length + export_.notification_sends.length;
}

export async function backfillAlertsToRemote(
  source: AlertsExport,
  remote: AlertsRemote,
  apply: boolean,
): Promise<AlertsBackfillReport> {
  const initial = planAlertsBackfill(source, await remote.loadAll());
  const hasConflicts = initial.conflictingKeys.length > 0;
  const imported = rowCount(initial.imports);
  const report: AlertsBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: rowCount(source),
    alreadyPresent: initial.alreadyPresent,
    imported: hasConflicts ? 0 : imported,
    conflictingKeys: initial.conflictingKeys,
    verified: false,
  };
  if (hasConflicts || !apply) return report;

  // Incidents land before their events and sends: the agg tables'
  // foreign keys reference agg_alerts_incidents(id).
  if (initial.imports.incidents.length > 0) await remote.insertIncidents(initial.imports.incidents);
  if (initial.imports.incident_events.length > 0) await remote.insertIncidentEvents(initial.imports.incident_events);
  if (initial.imports.notification_sends.length > 0) {
    await remote.insertNotificationSends(initial.imports.notification_sends);
  }

  const verified = planAlertsBackfill(source, await remote.loadAll());
  if (verified.conflictingKeys.length > 0 || verified.alreadyPresent !== report.sourceCount) {
    throw new Error(
      `agg_alerts_* readback mismatch (missing ${report.sourceCount - verified.alreadyPresent}, ` +
        `conflicts ${verified.conflictingKeys.length})`,
    );
  }
  report.verified = true;
  return report;
}
