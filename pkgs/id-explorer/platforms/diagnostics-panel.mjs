/**
 * Local privacy-safe VM diagnostics panel (#31724).
 *
 * Pure ES module with zero external dependencies and zero DOM globals required
 * at import time. Supports accessible line-mode text, HTML-escaped markup, and
 * DOM construction via `createElement` + `textContent`.
 *
 * Privacy & honesty invariants:
 * - Never emits ROM bytes, input transcripts, save payloads, usernames, tokens,
 *   secrets, credentials, or unconsented replay data.
 * - Unknown/missing/unmeasured optional and remote phase fields stay `null`
 *   internally and render literally as `"unknown"` — never `""` and never `0`.
 * - Prototype-pollution keys (`__proto__`, `constructor`, `prototype`) are
 *   always stripped without mutating the caller's input object.
 */

export const MAX_TELEMETRY_STRING_LEN = 256;

export const FORBIDDEN_TELEMETRY_KEYS = Object.freeze([
  "romBytes",
  "romContents",
  "inputTranscript",
  "savePayload",
  "privateSave",
  "apiKey",
  "accessToken",
  "token",
  "secret",
  "password",
  "username",
  "userId",
  "email",
  "replayData",
  "privateKey",
  "sessionToken",
  "authHeader",
  "__proto__",
  "constructor",
  "prototype",
]);

const FORBIDDEN_NORMALIZED = new Set(
  FORBIDDEN_TELEMETRY_KEYS.map((k) => normalizeKey(k)),
);

const OPTIONAL_STRING_FIELDS = new Set([
  "degradedReason",
  "workerMs",
  "doMs",
  "d1Ms",
  "queueMs",
  "networkMs",
]);

function normalizeKey(key) {
  return String(key).replaceAll(/[^a-zA-Z0-9]/g, "").toLowerCase();
}

function isForbiddenKey(key) {
  if (key === "__proto__" || key === "constructor" || key === "prototype") {
    return true;
  }
  return FORBIDDEN_NORMALIZED.has(normalizeKey(key));
}

const VALID_THERMAL_STATUSES = Object.freeze([
  "none",
  "light",
  "moderate",
  "severe",
  "critical",
  "emergency",
  "shutdown",
]);
const VALID_THERMAL_SET = new Set(VALID_THERMAL_STATUSES);

function finiteOrNull(value) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    return null;
  }
  return value;
}

function finiteTempOrNull(value) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < -40 || value > 150) {
    return null;
  }
  return value;
}

function normalizeThermalStatus(value) {
  if (typeof value === "number" && Number.isInteger(value) && value >= 0 && value < VALID_THERMAL_STATUSES.length) {
    return VALID_THERMAL_STATUSES[value];
  }
  if (typeof value === "string") {
    const lower = value.trim().toLowerCase();
    if (VALID_THERMAL_SET.has(lower)) return lower;
  }
  return null;
}

function nonEmptyStringOrNull(value) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (trimmed.length === 0) return null;
  return trimmed;
}

function formatMetric(value, unit = "") {
  if (value === null || value === undefined) return "unknown";
  if (typeof value === "boolean") return value ? "yes" : "no";
  if (typeof value === "number") {
    if (!Number.isFinite(value)) return "unknown";
    const formatted = Number.isInteger(value) ? String(value) : value.toFixed(3);
    return unit ? `${formatted} ${unit}` : formatted;
  }
  const text = String(value).trim();
  return text.length === 0 ? "unknown" : text;
}

const BUILT_SNAPSHOTS = new WeakSet();

/**
 * Recursively strips forbidden privacy and prototype-pollution keys from raw
 * telemetry without mutating the input object.
 */
export function sanitizeTelemetry(raw) {
  const strippedKeys = [];
  const ancestors = new WeakSet();

  function walk(node, keyHint = "") {
    if (node === null || node === undefined) return null;
    if (typeof node === "string") {
      if (OPTIONAL_STRING_FIELDS.has(keyHint) && node.trim().length === 0) {
        return null;
      }
      if (node.length > MAX_TELEMETRY_STRING_LEN) {
        strippedKeys.push(keyHint || "<oversized-string>");
        return null;
      }
      return node;
    }
    if (typeof node === "number") {
      return Number.isFinite(node) ? node : null;
    }
    if (typeof node === "boolean") {
      return node;
    }
    if (typeof node !== "object") {
      return null;
    }
    if (ancestors.has(node)) {
      return "[circular]";
    }
    ancestors.add(node);
    try {
      if (Array.isArray(node)) {
        return node.map((item) => walk(item, keyHint));
      }

      const out = {};
      for (const key of Object.getOwnPropertyNames(node)) {
        if (isForbiddenKey(key)) {
          strippedKeys.push(key);
          continue;
        }
        out[key] = walk(node[key], key);
      }
      return out;
    } finally {
      ancestors.delete(node);
    }
  }

  const clean = walk(raw ?? {}, "");
  return {
    clean: clean && typeof clean === "object" && !Array.isArray(clean) ? clean : {},
    strippedKeys,
    strippedCount: strippedKeys.length,
  };
}

/**
 * Builds an immutable, low-cardinality, privacy-safe diagnostics snapshot.
 */
export function buildDiagnosticSnapshot(input) {
  const { clean, strippedCount } = sanitizeTelemetry(input);
  const rawRemote = clean.remotePhases && typeof clean.remotePhases === "object" ? clean.remotePhases : {};
  const remoteState = rawRemote.state === "measured" ? "measured" : "unknown";
  const remotePhases = Object.freeze({
    state: remoteState,
    release: remoteState === "measured" && typeof rawRemote.release === "string" &&
      /^[a-f0-9]{40}$/i.test(rawRemote.release) ? rawRemote.release : null,
    workerMs: remoteState === "measured" ? finiteOrNull(rawRemote.workerMs) : null,
    doMs: remoteState === "measured" ? finiteOrNull(rawRemote.doMs) : null,
    d1Ms: remoteState === "measured" ? finiteOrNull(rawRemote.d1Ms) : null,
    queueMs: remoteState === "measured" ? finiteOrNull(rawRemote.queueMs) : null,
    networkMs: remoteState === "measured" ? finiteOrNull(rawRemote.networkMs) : null,
    wallEqualsCpuClaimed: false,
  });

  const rawSensors = clean.hostSensors && typeof clean.hostSensors === "object" ? clean.hostSensors : {};
  const hostSensors = Object.freeze({
    cpuTempC: finiteTempOrNull(rawSensors.cpuTempC),
    batteryDischargeW: finiteOrNull(rawSensors.batteryDischargeW),
    thermalStatus: normalizeThermalStatus(rawSensors.thermalStatus),
  });

  const supportMode = clean.supportMode === "degraded" ? "degraded" : "supported";
  const budgetClass =
    clean.budgetClass === "30hz" || clean.budgetClass === "turn" ? clean.budgetClass : "60hz";

  const snapshot = Object.freeze({
    buildId: nonEmptyStringOrNull(clean.buildId),
    runtimeId: nonEmptyStringOrNull(clean.runtimeId),
    runtimeVersion: nonEmptyStringOrNull(clean.runtimeVersion),
    systemId: nonEmptyStringOrNull(clean.systemId),
    profileId: nonEmptyStringOrNull(clean.profileId),
    guestHash: nonEmptyStringOrNull(clean.guestHash),
    fps: finiteOrNull(clean.fps),
    budgetClass,
    targetFrameMs: finiteOrNull(clean.targetFrameMs),
    frameMs: finiteOrNull(clean.frameMs),
    frameBudgetMisses: finiteOrNull(clean.frameBudgetMisses),
    guestMs: finiteOrNull(clean.guestMs),
    abiMs: finiteOrNull(clean.abiMs),
    renderMs: finiteOrNull(clean.renderMs),
    memBytes: finiteOrNull(clean.memBytes),
    memLimitBytes: finiteOrNull(clean.memLimitBytes),
    fuelUsed: finiteOrNull(clean.fuelUsed),
    fuelLimit: finiteOrNull(clean.fuelLimit),
    fuelRefused: typeof clean.fuelRefused === "boolean" ? clean.fuelRefused : null,
    audioUnderruns: finiteOrNull(clean.audioUnderruns),
    inputLatencyMs: finiteOrNull(clean.inputLatencyMs),
    schedulerBackpressure: finiteOrNull(clean.schedulerBackpressure),
    coldLaunchMs: finiteOrNull(clean.coldLaunchMs),
    saveMs: finiteOrNull(clean.saveMs),
    syncMs: finiteOrNull(clean.syncMs),
    cpuWallRatio: finiteOrNull(clean.cpuWallRatio),
    hostSensors,
    supportMode,
    degradedReason: nonEmptyStringOrNull(clean.degradedReason),
    remotePhases,
    privacy: Object.freeze({
      sanitized: true,
      strippedCount,
    }),
  });
  BUILT_SNAPSHOTS.add(snapshot);
  return snapshot;
}

function diagnosticRows(snapshot) {
  const s = BUILT_SNAPSHOTS.has(snapshot) ? snapshot : buildDiagnosticSnapshot(snapshot);
  return [
    ["Build ID", formatMetric(s.buildId)],
    ["Runtime", `${formatMetric(s.runtimeId)} (${formatMetric(s.runtimeVersion)})`],
    ["System / Profile", `${formatMetric(s.systemId)} / ${formatMetric(s.profileId)}`],
    ["Guest Hash", formatMetric(s.guestHash)],
    ["Support Mode", formatMetric(s.supportMode)],
    ["Degraded Reason", formatMetric(s.degradedReason)],
    ["Budget Class", formatMetric(s.budgetClass)],
    ["Target Frame", formatMetric(s.targetFrameMs, "ms")],
    ["FPS", formatMetric(s.fps)],
    ["Frame Time", formatMetric(s.frameMs, "ms")],
    ["Frame Budget Misses", formatMetric(s.frameBudgetMisses)],
    ["Guest Time", formatMetric(s.guestMs, "ms")],
    ["ABI Time", formatMetric(s.abiMs, "ms")],
    ["Render Time", formatMetric(s.renderMs, "ms")],
    ["Memory", `${formatMetric(s.memBytes, "B")} / ${formatMetric(s.memLimitBytes, "B")}`],
    ["Fuel", `${formatMetric(s.fuelUsed)} / ${formatMetric(s.fuelLimit)}`],
    ["Fuel Refused", formatMetric(s.fuelRefused)],
    ["Audio Underruns", formatMetric(s.audioUnderruns)],
    ["Input Latency", formatMetric(s.inputLatencyMs, "ms")],
    ["Scheduler Backpressure", formatMetric(s.schedulerBackpressure)],
    ["Cold Launch", formatMetric(s.coldLaunchMs, "ms")],
    ["Save Time", formatMetric(s.saveMs, "ms")],
    ["Sync Time", formatMetric(s.syncMs, "ms")],
    ["CPU / Wall Ratio", formatMetric(s.cpuWallRatio)],
    ["CPU Temperature", formatMetric(s.hostSensors.cpuTempC, "°C")],
    ["Battery Discharge", formatMetric(s.hostSensors.batteryDischargeW, "W")],
    ["Thermal Status", formatMetric(s.hostSensors.thermalStatus)],
    ["Remote Release", formatMetric(s.remotePhases.release)],
    ["Remote State", formatMetric(s.remotePhases.state)],
    ["Remote Worker", formatMetric(s.remotePhases.workerMs, "ms")],
    ["Remote DO", formatMetric(s.remotePhases.doMs, "ms")],
    ["Remote D1", formatMetric(s.remotePhases.d1Ms, "ms")],
    ["Remote Queue", formatMetric(s.remotePhases.queueMs, "ms")],
    ["Remote Network (estimated)", formatMetric(s.remotePhases.networkMs, "ms")],
    ["Privacy Sanitized", s.privacy.sanitized ? `yes (stripped ${s.privacy.strippedCount})` : "no"],
  ];
}

export function escapeHtml(value) {
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

/**
 * Accessible line-mode / plain-text representation for TUI, terminal, and screen readers.
 */
export function renderDiagnosticsText(snapshot) {
  const rows = diagnosticRows(snapshot);
  const lines = ["VM Performance Diagnostics"];
  for (const [label, value] of rows) {
    lines.push(`${label}: ${value}`);
  }
  return lines.join("\n");
}

/**
 * Safe HTML-escaped `<section role="region" aria-label="VM Performance Diagnostics">` markup.
 */
export function renderDiagnosticsHtml(snapshot) {
  const rows = diagnosticRows(snapshot);
  const items = rows
    .map(
      ([label, value]) =>
        `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`,
    )
    .join("");
  return `<section role="region" aria-label="VM Performance Diagnostics"><h2>VM Performance Diagnostics</h2><dl>${items}</dl></section>`;
}

/**
 * Safe DOM builder using `createElement` and `textContent` exclusively (no innerHTML).
 */
export function renderDiagnosticsDom(snapshot, doc) {
  if (!doc || typeof doc.createElement !== "function") {
    throw new TypeError("renderDiagnosticsDom requires a document with createElement");
  }
  const section = doc.createElement("section");
  section.setAttribute("role", "region");
  section.setAttribute("aria-label", "VM Performance Diagnostics");

  const heading = doc.createElement("h2");
  heading.textContent = "VM Performance Diagnostics";
  section.appendChild(heading);

  const list = doc.createElement("dl");
  for (const [label, value] of diagnosticRows(snapshot)) {
    const dt = doc.createElement("dt");
    dt.textContent = label;
    const dd = doc.createElement("dd");
    dd.textContent = value;
    list.appendChild(dt);
    list.appendChild(dd);
  }
  section.appendChild(list);
  return section;
}

// Local, bounded measurements for the real WebWasmApp. Keep a single
// observation, never arguments, return values, model state or input text.
// A frame ends at DOM commit. Browser composition and scanout are not timed.
export function createPlayerMeasurements(now = () => performance.now()) {
  const installed = new WeakSet();
  const started = now();
  let current = null;
  let previousTick = null;
  let firstPaint = null;
  let saveMs = null;
  let misses = 0;
  let last = null;
  let lastPublish = -Infinity;

  function instrument(app) {
    if (installed.has(app) || !app?.ex?.memory) return;
    installed.add(app);
    // WebAssembly exports are immutable. Use a private forwarding table
    // only on this app. Do not change the module or its shared prototype.
    const table = Object.create(null);
    for (const [key, value] of Object.entries(app.ex)) {
      table[key] = typeof value !== "function" ? value : function (...args) {
        if (!current) return value(...args);
        const frame = current;
        const start = now();
        try {
          return value(...args);
        } finally {
          frame.guest += now() - start;
        }
      };
    }
    app.ex = table;
    for (const key of ["update", "updateBytes", "sendHostEvent", "reset", "view", "layout",
      "records", "recordsRaw", "wants", "wantsRaw", "restore", "snapshot"]) {
      const method = app[key];
      if (typeof method !== "function") continue;
      app[key] = function (...args) {
        const frame = current;
        if ((!frame && key !== "snapshot") || frame?.inside) return method.apply(this, args);
        if (frame) frame.inside = true;
        const start = now();
        try {
          return method.apply(this, args);
        } finally {
          const elapsed = now() - start;
          if (key === "snapshot") saveMs = elapsed;
          if (frame) {
            frame.wrapper += elapsed;
            frame.inside = false;
          }
        }
      };
    }
  }

  function begin(kind) {
    if (current) return false;
    current = { kind, start: now(), guest: 0, wrapper: 0, inside: false };
    return true;
  }

  function finish(memory, intervals = []) {
    const end = now();
    const frame = current;
    current = null;
    if (!frame) return null;
    const step = Math.min(...intervals.filter((n) => Number.isFinite(n) && n > 0));
    const budgetClass = step <= 20 ? "60hz" : step <= 40 ? "30hz" : "turn";
    const targetFrameMs = budgetClass === "60hz" ? 16.7 : budgetClass === "30hz" ? 33.3 :
      frame.kind === "tick" && Number.isFinite(step) ? step : 250;
    firstPaint ??= end - started;
    const frameMs = end - frame.start;
    const timed = frame.kind === "tick";
    if (frameMs > targetFrameMs) misses++;
    const delta = timed && previousTick != null ? end - previousTick : null;
    previousTick = timed ? end : null;
    last = Object.freeze({
      budgetClass, targetFrameMs, frameMs, frameBudgetMisses: misses,
      coldLaunchMs: firstPaint, saveMs,
      memBytes: finiteOrNull(memory?.buffer?.byteLength),
      guestMs: frame.guest,
      abiMs: Math.max(0, frame.wrapper - frame.guest),
      renderMs: Math.max(0, frameMs - Math.max(frame.wrapper, frame.guest)),
      fps: delta > 0 ? 1000 / delta : null,
      inputLatencyMs: frame.kind === "input" ? frameMs : last?.inputLatencyMs ?? null,
    });
    // Never throttle simulation, only diagnostics DOM refreshes. Always
    // publish a terminal turn, input or manual step, even after a tick.
    if (timed && end - lastPublish < 250) return null;
    lastPublish = end;
    return last;
  }

  return Object.freeze({
    instrument, begin, finish,
    cancel() { current = null; },
    latest() { return last; },
  });
}

// Use the profile the guest actually selected, not the URL or cartridge title.
export function playerProfile(id, state) {
  if (id !== "chip8") return "default";
  return ["superchip", "xochip"].includes(state?.cart_profile) ? state.cart_profile : "chip8";
}

// Read one same-origin Resource Timing entry at a time. Never combine spans
// from different requests, retain URLs or report client timings to a server.
export function readHostedTiming(entry, origin) {
  if (!origin || !Array.isArray(entry?.serverTiming)) return null;
  let url;
  try { url = new URL(entry.name); } catch { return null; }
  // Only accept hosted HTTP(S) traffic. Two opaque file origins can
  // serialize identically even when they have no shared identity.
  if (url.protocol !== "https:" && url.protocol !== "http:") return null;
  if (url.origin !== origin || !url.pathname.startsWith("/try/")) return null;
  // A cached response or service worker can replay old Server-Timing fields.
  if (!(entry.transferSize > 0) || entry.workerStart > 0 || entry.responseStatus === 304) return null;
  const get = (name) => {
    const fields = entry.serverTiming.filter(item => item.name === name);
    return fields.length === 1 ? fields[0] : null;
  };
  const workerMs = finiteOrNull(get("compute")?.duration);
  if (workerMs === null) return null;
  const start = finiteOrNull(entry.requestStart);
  const firstByte = finiteOrNull(entry.responseStart);
  // This residual includes proxy/transport overhead, never a CPU sample.
  const networkMs = start !== null && firstByte !== null && start > 0
    ? finiteOrNull(firstByte - start - workerMs) : null;
  const release = get("id-release")?.description;
  return Object.freeze({
    state: "measured", workerMs,
    doMs: finiteOrNull(get("id-do")?.duration),
    d1Ms: finiteOrNull(get("id-d1")?.duration),
    queueMs: finiteOrNull(get("id-queue")?.duration),
    networkMs,
    release: typeof release === "string" && /^[a-f0-9]{40}$/i.test(release) ? release : null,
  });
}

export function observeHostedTiming(root = globalThis) {
  let sample = null;
  const accept = (entry) => {
    const next = readHostedTiming(entry, root.location?.origin);
    if (next) sample = next;
  };
  try {
    const observer = new root.PerformanceObserver(list => {
      for (const entry of list.getEntries()) accept(entry);
    });
    observer.observe({ type: "resource", buffered: true });
    root.addEventListener?.("pagehide", event => {
      if (!event.persisted) observer.disconnect();
    });
  } catch {
    // File editions, webviews without Resource Timing and test hosts may
    // lack an observer. They still have all local player measurements.
  }
  return () => sample;
}
