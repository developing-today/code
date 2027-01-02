/**
 * Bridge metadata & helper descriptors for the 2 non-Roc local-service apps:
 *   - `atlas-notes` (34 CLI commands, HTTP `/atlas-notes`, graph/hint/cite)
 *   - `meeting-planner` (8 CLI commands, HTTP `/meeting-planner`, JSON date-selection handoff)
 *
 * Mirrors `pkgs/id/apps/atlas-notes/app.toml` and
 * `pkgs/id/apps/meeting-planner/app.toml` without modifying their Python source.
 */

export const ATLAS_NOTES_CLI_COMMANDS = Object.freeze([
  "reader",
  "publish",
  "grant",
  "revoke",
  "search",
  "inspect",
  "open",
  "date",
  "save-date",
  "cancel-date",
  "export",
  "graph",
  "cite",
  "resolve",
  "card",
  "review",
  "confirm",
  "cancel",
  "cards",
  "reveal",
  "deck",
  "copy-answer",
  "forget",
  "remember",
  "miss",
  "day",
  "progress",
  "challenge",
  "answer",
  "hint",
  "next",
  "restart",
  "challenge-snapshot",
  "challenge-restore",
]);

export const MEETING_PLANNER_CLI_COMMANDS = Object.freeze([
  "plan",
  "calendar",
  "draft",
  "portable",
  "review",
  "prune-expired",
  "serve",
  "arcade",
]);

export const DATE_SELECTION_ENVELOPE_VERSION = "json-date-selection/v1";

function isValidIsoDate(dateStr) {
  if (typeof dateStr !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(dateStr)) {
    return false;
  }
  const [y, m, d] = dateStr.split("-").map(Number);
  if (m < 1 || m > 12 || d < 1 || d > 31) return false;
  const dt = new Date(Date.UTC(y, m - 1, d));
  return (
    dt.getUTCFullYear() === y &&
    dt.getUTCMonth() === m - 1 &&
    dt.getUTCDate() === d
  );
}

/**
 * Build a validated JSON date-selection handoff envelope for `meeting-planner`.
 */
export function buildDateSelectionEnvelope({
  selectedDate,
  timeZone = "UTC",
  windowStart = "09:00",
  windowEnd = "17:00",
  participants = [],
  sourceApp = "meeting-planner",
  noteRef = "",
} = {}) {
  const dateStr = String(selectedDate || "").trim();
  if (!isValidIsoDate(dateStr)) {
    throw new Error("selectedDate must be a valid YYYY-MM-DD calendar date");
  }
  return {
    v: DATE_SELECTION_ENVELOPE_VERSION,
    source_app: String(sourceApp || "meeting-planner"),
    selected_date: dateStr,
    time_zone: String(timeZone || "UTC"),
    window: {
      start: String(windowStart || "09:00"),
      end: String(windowEnd || "17:00"),
    },
    participants: Array.isArray(participants)
      ? participants.map((p) => String(p)).filter(Boolean)
      : [],
    note_ref: noteRef ? String(noteRef) : "",
  };
}

/**
 * Parse and validate a JSON date-selection handoff envelope.
 */
export function parseDateSelectionEnvelope(raw) {
  let data;
  try {
    data = typeof raw === "string" ? JSON.parse(raw) : raw;
  } catch {
    return { ok: false, error: "Invalid JSON envelope" };
  }
  if (!data || typeof data !== "object") {
    return { ok: false, error: "Envelope must be an object" };
  }
  if (data.v !== DATE_SELECTION_ENVELOPE_VERSION) {
    return { ok: false, error: `Unsupported envelope version: ${String(data.v || "")}` };
  }
  if (typeof data.selected_date !== "string" || !isValidIsoDate(data.selected_date)) {
    return { ok: false, error: "Missing or invalid selected_date" };
  }
  return {
    ok: true,
    envelope: {
      v: DATE_SELECTION_ENVELOPE_VERSION,
      source_app: String(data.source_app || "meeting-planner"),
      selected_date: data.selected_date,
      time_zone: String(data.time_zone || "UTC"),
      window: {
        start: String(data.window?.start || "09:00"),
        end: String(data.window?.end || "17:00"),
      },
      participants: Array.isArray(data.participants)
        ? data.participants.map((p) => String(p)).filter(Boolean)
        : [],
      note_ref: data.note_ref ? String(data.note_ref) : "",
    },
  };
}

export const ATLAS_NOTES_BRIDGE = Object.freeze({
  id: "atlas-notes",
  name: "Atlas Notes",
  kind: "local-service",
  source: "serve.py",
  httpRoute: "/atlas-notes",
  cliCommands: ATLAS_NOTES_CLI_COMMANDS,
  cliCommandCount: ATLAS_NOTES_CLI_COMMANDS.length,
  integrations: Object.freeze({
    graph: true,
    hints: true,
    cite: true,
    resolve: true,
    dateHandoff: true,
  }),
  refPrefix: "atlas-note:",
  hasCommand(cmd) {
    return ATLAS_NOTES_CLI_COMMANDS.includes(String(cmd || "").trim());
  },
  buildUrl(path = "", params = {}) {
    const cleanPath = path ? `/${String(path).replace(/^\/+/, "")}` : "";
    const qs = new URLSearchParams();
    for (const [k, v] of Object.entries(params || {})) {
      if (v !== undefined && v !== null && String(v) !== "") {
        qs.set(k, String(v));
      }
    }
    const query = qs.toString();
    return `${this.httpRoute}${cleanPath}${query ? `?${query}` : ""}`;
  },
  toHint(entry) {
    const id = String(entry?.id || entry?.ref || "").trim();
    return {
      ref: id.startsWith("atlas-note:") ? id : `atlas-note:${id}`,
      label: String(entry?.title || entry?.label || id),
      source: "atlas",
      detail: String(entry?.snippet || "atlas-notes"),
    };
  },
  toCitation(entry) {
    const raw = String(entry?.id || entry?.ref || "").trim();
    const normalized = raw.startsWith("atlas-note:") ? raw : `atlas-note:${raw}`;
    const escaped = normalized.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
    return `@ref(target="${escaped}", source="atlas-notes")`;
  },
});

export const MEETING_PLANNER_BRIDGE = Object.freeze({
  id: "meeting-planner",
  name: "Meeting Planner",
  kind: "local-service",
  source: "planner.py",
  httpRoute: "/meeting-planner",
  httpRoutePattern: "/meeting-planner/*",
  cliCommands: MEETING_PLANNER_CLI_COMMANDS,
  cliCommandCount: MEETING_PLANNER_CLI_COMMANDS.length,
  handoffFormat: DATE_SELECTION_ENVELOPE_VERSION,
  integrations: Object.freeze({
    graph: false,
    hints: true,
    dateHandoff: true,
  }),
  refPrefix: "meeting:",
  hasCommand(cmd) {
    return MEETING_PLANNER_CLI_COMMANDS.includes(String(cmd || "").trim());
  },
  buildUrl(path = "", params = {}) {
    const cleanPath = path ? `/${String(path).replace(/^\/+/, "")}` : "";
    const qs = new URLSearchParams();
    for (const [k, v] of Object.entries(params || {})) {
      if (v !== undefined && v !== null && String(v) !== "") {
        qs.set(k, String(v));
      }
    }
    const query = qs.toString();
    return `${this.httpRoute}${cleanPath}${query ? `?${query}` : ""}`;
  },
  buildDateSelectionEnvelope,
  parseDateSelectionEnvelope,
});

export const NON_ROC_APPS = Object.freeze([
  ATLAS_NOTES_BRIDGE,
  MEETING_PLANNER_BRIDGE,
]);

/**
 * Look up a non-Roc bridge descriptor by app ID.
 */
export function getNonRocBridge(appId) {
  const id = String(appId || "").trim();
  return NON_ROC_APPS.find((app) => app.id === id) || null;
}
