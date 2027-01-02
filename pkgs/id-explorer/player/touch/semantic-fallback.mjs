// Schema-driven fallback tool-form descriptors for `default_surface = "semantic"`
// apps that do not yet have bespoke entries in `tools.mjs`, plus safe descriptor
// normalization so malformed or empty schemas never crash or render a blank surface.
//
// Each entry uses the exact command grammar supported by its Roc app and the same
// line format consumed by `readJob()` in `tools.mjs`.
import { readJob, safeText, tools } from "./tools.mjs";

/**
 * Remaining fallback descriptors for `default_surface = "semantic"` game apps
 * not listed in `tools.mjs` (all 42 utilities were promoted to `tools.mjs` in M10).
 * Both entries below also have dedicated game touch screens in `puzzles.mjs` / `arcade.mjs`.
 */
export const semanticFallbackTools = {
  "mini-crossword": [
    "Across: across {Clue number|1} {Word?|}",
    "Down: down {Clue number|1} {Word?|}",
    "Actions: {Action|=undo turn erase check hint reveal restart next}",
  ],
  "sky-courier": [
    "Action: {Do|=buy sell pet fly} {Slot|=0 1 2}",
    "Turn: {Action|=next reset}",
  ],
};

export const ALL_SEMANTIC_FALLBACK_IDS = Object.freeze(Object.keys(semanticFallbackTools).sort());

export const DEFAULT_SEMANTIC_HELP_JOBS = Object.freeze([
  "Run command: {Command|help}",
]);

/** Whether `id` is covered by the semantic fallback table. */
export const isSemanticFallbackApp = id => typeof id === "string" && Object.hasOwn(semanticFallbackTools, id);

const safeString = safeText;

function safeLabel(value, fallback = "Value") {
  try {
    const s = typeof value === "string" ? value.trim() : "";
    return s || fallback;
  } catch {
    return fallback;
  }
}

function normalizeOptions(raw) {
  if (!Array.isArray(raw)) return null;
  const out = [];
  for (const item of raw) {
    try {
      if (typeof item === "string") {
        const text = item.trim();
        if (text) out.push({ value: text, name: text });
      } else if (item && typeof item === "object") {
        let value = "";
        if (item.value !== undefined && item.value !== null) {
          const bad = Symbol("bad");
          const coerced = safeString(item.value, bad);
          if (coerced === bad) continue;
          value = coerced;
        }
        const name = safeLabel(item.name ?? item.label, value || "Option");
        out.push({ value, name });
      }
    } catch {
      // Skip malformed option items with throwing getters or coercions.
    }
  }
  return out.length ? out : null;
}

/**
 * Normalize a single field descriptor from an arbitrary schema object.
 * Never throws; coerces invalid or missing fields into safe defaults.
 */
function normalizeSchemaField(raw, index) {
  const fallbackField = {
    label: `Field ${index + 1}`,
    name: `field_${index + 1}`,
    start: "",
    options: null,
    optional: true,
    colour: false,
    large: false,
    lines: false,
    placeholder: "",
    hint: "",
  };
  if (!raw || typeof raw !== "object") return fallbackField;
  try {
    const type = typeof raw.type === "string" ? raw.type.toLowerCase() : "";
    const options = normalizeOptions(raw.options);
    const rawStart = raw.start ?? raw.default ?? raw.value ?? "";
    const startText = safeString(rawStart);
    const start = options
      ? (options.some(o => o.value === startText) ? startText : options[0].value)
      : startText;
    const optional = raw.optional === true || (raw.required === false);
    const large = raw.large === true || type === "textarea" || type === "multiline";
    const colour = raw.colour === true || raw.color === true || type === "color" || type === "colour";
    const lines = raw.lines === true;
    const label = safeLabel(raw.label ?? raw.title ?? raw.name, `Field ${index + 1}`);
    const name = safeLabel(raw.name, `field_${index + 1}`).replaceAll(/[^A-Za-z0-9_-]/g, "_");
    const placeholder = typeof raw.placeholder === "string" ? raw.placeholder : "";
    const hint = typeof raw.hint === "string" ? raw.hint : (typeof raw.description === "string" ? raw.description : "");
    return { label, name, start, options, optional, colour, large, lines, placeholder, hint };
  } catch {
    return fallbackField;
  }
}

/**
 * Normalize a single job descriptor (either a `tools.mjs` string line or a
 * structured `{ name, fields, commands }` object). Returns `null` if unusable.
 */
export function normalizeJobDescriptor(entry) {
  if (typeof entry === "string") {
    const trimmed = entry.trim();
    if (!trimmed) return null;
    try {
      const parsed = readJob(trimmed);
      if (!parsed || !Array.isArray(parsed.fields) || !parsed.fields.length) return null;
      return {
        name: safeLabel(parsed.name, "Run"),
        commands: parsed.commands,
        fields: parsed.fields.map((field, i) => ({
          ...field,
          label: safeLabel(field.label, `Field ${i + 1}`),
          name: `field_${i + 1}`,
          start: safeString(field.start),
          placeholder: "",
          hint: "",
        })),
      };
    } catch {
      return null;
    }
  }
  if (!entry || typeof entry !== "object") return null;
  try {
    const name = safeLabel(entry.name ?? entry.title ?? entry.label, "Run");
    const rawFields = Array.isArray(entry.fields) ? entry.fields : [];
    if (!rawFields.length) return null;
    const fields = rawFields.map((f, i) => normalizeSchemaField(f, i));
    let commands;
    if (Array.isArray(entry.commands) && entry.commands.length) {
      commands = [];
      for (const part of entry.commands) {
        if (!Array.isArray(part)) {
          if (typeof part === "string" && part.trim().length) commands.push([part]);
          continue;
        }
        let valid = true;
        const cleanPart = [];
        for (const piece of part) {
          if (typeof piece === "number") {
            if (!Number.isInteger(piece) || piece < 0 || piece >= fields.length) {
              valid = false;
              break;
            }
            cleanPart.push(piece);
          } else if (typeof piece === "string") {
            cleanPart.push(piece);
          } else {
            valid = false;
            break;
          }
        }
        if (valid && cleanPart.length && cleanPart.some(p => typeof p === "number" || p.trim().length > 0)) {
          commands.push(cleanPart);
        }
      }
      if (!commands.length) return null;
    } else {
      const verb = typeof entry.command === "string" ? entry.command.trim() : "";
      const pieces = verb ? [verb] : [];
      fields.forEach((_, i) => {
        if (pieces.length) pieces.push(" ");
        pieces.push(i);
      });
      commands = [pieces];
    }
    return { name, commands, fields };
  } catch {
    return null;
  }
}

/**
 * Convert an arbitrary, empty, or malformed schema into a safe array of
 * normalized job descriptors. Always returns at least one usable job when
 * `allowDefault` is true (default).
 */
export function schemaToJobs(schema, { allowDefault = true } = {}) {
  const candidates = [];
  try {
    if (Array.isArray(schema)) {
      candidates.push(...schema);
    } else if (schema && typeof schema === "object") {
      if (Array.isArray(schema.jobs)) {
        candidates.push(...schema.jobs);
      } else if (Array.isArray(schema.fields) && schema.fields.length) {
        candidates.push({
          name: schema.name ?? schema.title ?? "Run",
          command: schema.command,
          commands: schema.commands,
          fields: schema.fields,
        });
      } else if (Array.isArray(schema.actions) && schema.actions.length) {
        const options = [];
        for (const a of schema.actions) {
          try {
            const opt = typeof a === "string" ? a.trim() : safeLabel(a?.command ?? a?.value ?? a?.name, "");
            if (opt) options.push(opt);
          } catch {
            // Skip throwing action item.
          }
        }
        if (options.length) {
          candidates.push({
            name: schema.name ?? schema.title ?? "Action",
            fields: [{ label: "Action", options, start: options[0] }],
          });
        }
      }
    }
  } catch {
    // Fall through to safe default below.
  }
  const normalized = candidates.map(normalizeJobDescriptor).filter(Boolean);
  if (normalized.length) return normalized;
  return allowDefault ? DEFAULT_SEMANTIC_HELP_JOBS.map(normalizeJobDescriptor).filter(Boolean) : [];
}

/**
 * Resolve the form descriptor for `id`.
 * Resolution order:
 *   1. Bespoke entry in `tools.mjs`
 *   2. Explicit `schema` passed by caller (validated/normalized safely)
 *   3. Verified fallback entry in `semanticFallbackTools`
 *   4. `null` when unknown (preserving `createToolForm("chess") === null`)
 */
export function resolveToolDescriptor(id, { schema } = {}) {
  if (typeof id === "string" && Object.hasOwn(tools, id)) {
    const jobs = tools[id].map(normalizeJobDescriptor).filter(Boolean);
    if (jobs.length) return { id, source: "tools", fallback: false, jobs };
  }
  if (schema !== undefined && schema !== null) {
    const jobs = schemaToJobs(schema, { allowDefault: true });
    if (jobs.length) return { id: typeof id === "string" ? id : "custom", source: "schema", fallback: false, jobs };
  }
  if (isSemanticFallbackApp(id)) {
    const jobs = semanticFallbackTools[id].map(normalizeJobDescriptor).filter(Boolean);
    if (jobs.length) return { id, source: "fallback", fallback: true, jobs };
  }
  return null;
}
