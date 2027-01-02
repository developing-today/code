// Schema-driven fallback tool-form descriptors for `default_surface = "semantic"`
// apps that do not yet have bespoke entries in `tools.mjs`, plus safe descriptor
// normalization so malformed or empty schemas never crash or render a blank surface.
//
// Each entry uses the exact command grammar supported by its Roc app and the same
// line format consumed by `readJob()` in `tools.mjs`.
import { readJob, safeText, tools } from "./tools.mjs";

/**
 * Verified command-line fallback descriptors for the 49 `default_surface = "semantic"`
 * apps not listed in `tools.mjs`. Apps with rich custom UIs keep concise command
 * forms so `createToolForm(id, send)` never returns null for a semantic app.
 */
export const semanticFallbackTools = {
  "aurora-reach": [
    "Move: {Direction|=w:North s:South a:West d:East}",
    "Sail: sail {X, 0-4095|100} {Y, 0-4095|100}",
    "Voyage: {Action|=rescue reset}",
  ],
  "awg-wire-drop": [
    "Wire & run: wire {Gauge|12}¶run {One-way run, m or ft|15}¶current {Amps|10}¶volts {Volts|12}",
    "Wire size: wire {Gauge|12} {Metal|=copper aluminum}",
  ],
  battleship: [
    "Fire: fire {Square|A1}",
    "Auto place: auto {Seed|1}",
    "Place ship: place {Ship|=carrier battleship cruiser submarine destroyer} {Square|A1} {Direction|=h:Across v:Down}",
  ],
  "cal-shared": [
    "Add event: add {Event id|ev1} {Date|2026-12-15} {Time|09:00} {Minutes|30} {Title|Sync}",
    "Move event: move {Event id|ev1} {UTC date|2026-12-15} {UTC time|09:00} {Minutes|30}",
    "Repeat event: repeat {Event id|ev1} {Frequency|=daily weekly} {Occurrences|3} {Interval|1}",
    "Repeat in zone: repeat-wall {Event id|ev1} {Time zone|America/New_York} {Frequency|=daily weekly} {Occurrences|3} {Interval|1}",
    "Stop repeating: repeat {Event id|ev1} off",
    "Cancel instance: cancel-instance {Event id|ev1} {Original UTC date|2026-12-15} {Original UTC time|09:00}",
    "Clear instance change: clear-instance {Event id|ev1} {Original UTC date|2026-12-15} {Original UTC time|09:00}",
    "Move instance: move-instance {Event id|ev1} {Original UTC date|2026-12-15} {Original UTC time|09:00} {New UTC date|2026-12-16} {New UTC time|10:00} {Minutes|30}",
    "Window: range {From UTC date|2026-12-15} {Days|7}",
    "Write as: as {Writer|alice}",
    "View as: viewer {Viewer|alice}",
    "Access: grant {Viewer|bob} {Level|=freebusy details edit none}",
    "Sync replica: sync {From|alice} {To|bob}",
    "Commands: {Action|=syncall freebusy conflicts help}",
  ],
  checklist: [
    "Add item: add {Id|item1} {Text|Review checklist}",
    "Open list: list {Name|default}",
    "Check item: check {Id|item1}",
  ],
  "core-graph": [
    "Add object: object {Id|note1} {Body|Hello graph}",
    "Set parent: parent {Child|note1} {Parent|root}",
    "Commands: {Action|=help}",
  ],
  cribbage: [
    "Play card: play {Card|5H}",
    "Discard: discard {First card|7C} {Second card|8D}",
    "New game: new {Seed|1}",
  ],
  "default-view": [
    "Page: page {Page|1}",
    "Breakpoint: bp {Size|=xl lg md sm}",
    "Resize: resize {Width px|1440}",
    "Actions: {Action|=drawer step quit}",
  ],
  "fifteen-puzzle": [
    "Move: {Direction|=up down left right}",
    "Slide tile: move {Tile|15}",
    "New game: new {Seed|1}",
  ],
  freecell: [
    "Move: move {From pile|1} {To pile|2} {Count?|}",
    "Actions: {Action|=auto help}",
  ],
  futoshiki: [
    "Set digit: set {Row|1} {Col|1} {Digit|1}",
    "Clear cell: clear {Row|1} {Col|1}",
    "Actions: {Action|=hint check help}",
  ],
  "gin-rummy": [
    "Turn: {Action|=draw take pass help}",
    "Discard: discard {Card|5H}",
    "Knock: knock {Card|5H}",
  ],
  "graph-explorer": [
    "Zoom: zoom {Level|=2:2x 1:1x 3:3x 4:4x}",
    "Actions: {Action|=render back help}",
  ],
  hanabi: [
    "Give hint: hint {Seat|p2} {Clue|=red yellow green blue white 1 2 3 4 5}",
    "Seats: seats {Players|=2 3 4 5}",
  ],
  hearts: [
    // Card actions require the current viewer projection (hearts.mjs).
    "New game: new {Seed|1}",
  ],
  holdem: [
    "Turn: {Action|=check call fold allin help}",
    "Bet: bet {Amount|20}",
    "Raise: raise {Total|40}",
  ],
  "image-viewer": [
    "Zoom: zoom {Mode|=+:Zoom_in -:Zoom_out reset:Reset_100%}",
  ],
  instagram: [
    "Caption: caption {Text|Sunset photo}",
    "Album: album {Title|Travel}",
    "Actions: {Action|=list help}",
  ],
  irc: [
    "Join channel: /join {Channel|#general}",
    "Say: /say {Message|Hello everyone}",
    "Nickname: /nick {Name|guest}",
  ],
  kakuro: [
    "Set digit: set {Row|1} {Col|1} {Digit|1}",
    "Clear cell: clear {Row|1} {Col|1}",
    "Actions: {Action|=hint check help}",
  ],
  "koi-koi": [
    "Play card: play {Card|1a} {Field card?|}",
    "Decision: {Action|=koikoi stop help}",
  ],
  launchpad: [
    "Workspace: {Action|=catalog presets history compare undo redo}",
  ],
  layout: [
    "Inspect: {Action|=presets sessions step}",
    "Page: page {Page index|0}",
  ],
  lending: [
    "Checkout: checkout {Item|DRILL-01} {Borrower|BORROWER-ALICE}",
    "Return: return {Item|DRILL-01} {Borrower|BORROWER-ALICE}",
    "Desk: {Action|=list reset}",
  ],
  "liars-dice": [
    "Bid: bid {Quantity|2} {Face|=4 1 2 3 5 6}",
    "Actions: {Action|=liar reset help}",
  ],
  mastermind: [
    "Guess: guess {Four colours (R O Y G B P)|R O Y G}",
    "New game: new {Seed|1}",
  ],
  masyu: [
    "Link edge: link {Row|1} {Col|1} {Direction|=right left up down}",
    "Actions: {Action|=check hint next reset help}",
  ],
  "media-viewer": [
    "Playback: {Action|=play pause mute unmute}",
    "Open stream: stream_open {Ceiling bytes?|}",
  ],
  "mexican-train": [
    "View table as: as {Seat|=p1 p2 p3 p4 spectator}",
  ],
  "mini-crossword": [
    "Across: across {Clue number|1} {Word|CODE}",
    "Down: down {Clue number|1} {Word|CAT}",
    "Actions: {Action|=hint reset}",
  ],
  notebook: [
    "Add note cell: add_md {Id|cell1} {Markdown*|# Notes}",
    "Add code cell: add_code {Id|cell2} {Code*|1 + 2}",
    "Actions: {Action|=run help}",
  ],
  notion: [
    "Open page: open {Page id|home}",
    "Add block: block {Page id|home} {Kind|=text heading todo} {Text|Hello}",
    "Commands: {Action|=help}",
  ],
  obsidian: [
    "New note: note {Name|welcome} {Body*|Hello vault}",
    "Open note: get {Name|welcome}",
    "Backlinks: backlinks {Target|welcome}",
  ],
  "oh-hell": [
    "Bid: bid {Tricks|2}",
    "Play card: play {Card|AS}",
    "Seats: seats {Players|=3 4 5}",
  ],
  "pentomino-tiling": [
    "Show piece: show {Piece|=F I L P N T U V W X Y Z}",
    "Place piece: place {Piece|=F I L P N T U V W X Y Z} {Orientation|0} {Row|0} {Col|0}",
    "Actions: {Action|=hint help}",
  ],
  phpbb: [
    "New topic: topic {Board|general} {Title|Hello}",
    "Reply: reply {Topic id|1} {Message*|Thanks!}",
    "Commands: {Action|=help}",
  ],
  pinochle: [
    "Bid: bid {Points|250}",
    "Trump: trump {Suit|=spades hearts diamonds clubs}",
    "Play card: play {Card|AS}",
  ],
  recommendations: [
    "Search: search {Query|notes}",
    "Recommend: add_rec {Object id|item1} {Reason|Useful}",
    "Actions: {Action|=feed policy help}",
  ],
  "rummy-500": [
    "Turn: {Action|=draw help}",
    "Take discard: take {Card|7H}",
    "Meld: meld {Cards|7H 7D 7C}",
  ],
  "set-daily": [
    "Find set: set {Three cards (A-L)|A B C}",
    "Actions: {Action|=hint new restart help}",
  ],
  sheets: [
    "Set cell: SET {Cell|A1} {Value or formula|42}",
    "Get cell: GET {Cell|A1}",
    "Sheet: {Action|=LIST EVAL CLEAR}",
  ],
  skat: [
    "Bid: bid {Value|18}",
    "Turn: {Action|=hold pass pickup help}",
    "Discard: discard {First card|7C} {Second card|8C}",
  ],
  "sky-courier": [
    "Action: {Do|=buy sell pet fly} {Slot|=0 1 2}",
    "Turn: {Action|=next reset}",
  ],
  spades: [
    "Bid: bid {Tricks|=3 1 2 4 5 6 7 8 9 10 11 12 13 nil}",
    "Play card: play {Card|2C}",
    "New game: new {Seed|1}",
  ],
  "spider-solitaire": [
    "Move: move {From pile|1} {To pile|2} {Count?|}",
    "Actions: {Action|=deal restart help}",
  ],
  "ssh-viewer": [
    "Connect: connect {Host|example.com} {Fingerprint|SHA256:demo}",
    "Commands: {Action|=help}",
  ],
  study: [
    "Add card: add {Front|What is 2+2?} | {Back|4}",
    "Review: {Action|=next show remember miss deck progress}",
  ],
  "telnet-viewer": [
    "Connect: connect {Host|example.com} {Port?|23}",
    "Commands: {Action|=help}",
  ],
  twitter: [
    "Post: post {Text*|Hello world}",
    "Reply: reply {Id|1} {Text|Nice post!}",
    "Commands: {Action|=help}",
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
