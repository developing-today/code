var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// agent-next-19-cf11/pkgs/message-bridge/worker/src/index.js
import { DurableObject } from "cloudflare:workers";

// agent-next-19-cf11/pkgs/message-bridge/worker/src/messages.js
var MAX_BODY = 16e3;
var MAX_SENDER = 80;
var DEFAULT_LIMIT = 50;
var MAX_LIMIT = 200;
var DIRECTIONS = ["inbound", "outbound"];
var SOURCES = ["mcp", "page", "api", "fleet"];
var CHANNELS = ["claude", "chatgpt"];
var CHANNEL_NAMES = { claude: "Claude", chatgpt: "ChatGPT" };
var KINDS = ["message", "instruction"];
var InputError = class extends Error {
  static {
    __name(this, "InputError");
  }
};
function normalizeNew({ body, sender, direction, source, channel = "claude", kind, from_addr }) {
  if (typeof body !== "string" || body.trim() === "") throw new InputError("body must be a non-empty string");
  if (body.length > MAX_BODY) throw new InputError(`body is longer than ${MAX_BODY} characters`);
  if (!DIRECTIONS.includes(direction)) throw new InputError(`direction must be one of ${DIRECTIONS.join(", ")}`);
  if (!SOURCES.includes(source)) throw new InputError(`source must be one of ${SOURCES.join(", ")}`);
  if (!CHANNELS.includes(channel)) throw new InputError(`channel must be one of ${CHANNELS.join(", ")}`);
  const k = normalizeKind(kind);
  if (k === "instruction" && direction !== "inbound") throw new InputError("only inbound messages can be instructions");
  let s = null;
  if (sender !== void 0 && sender !== null && sender !== "") {
    if (typeof sender !== "string") throw new InputError("sender must be a string");
    s = sender.trim().slice(0, MAX_SENDER) || null;
  }
  let from = null;
  if (from_addr !== void 0 && from_addr !== null) {
    if (typeof from_addr !== "string" || !FROM_ADDR.test(from_addr)) {
      throw new InputError("from_addr must be channel:<name>, agent:<name> or service:<name>");
    }
    if (from_addr === `channel:${channel}`) throw new InputError("a connector can't send to its own channel");
    if (direction !== "inbound" || source !== "mcp" && source !== "fleet") {
      throw new InputError("from_addr is only for messages a connector or an agent sends");
    }
    from = from_addr;
  } else if (direction === "inbound" && (source === "mcp" || source === "fleet")) {
    throw new InputError("an inbound message from a connector or an agent must name from_addr");
  }
  return { body, sender: s, direction, source, channel, kind: k, from_addr: from };
}
__name(normalizeNew, "normalizeNew");
var FROM_ADDR = /^(channel:(claude|chatgpt)|(agent|service):[a-z0-9][a-z0-9._-]{0,63})$/;
function normalizeKind(kind) {
  if (kind === void 0 || kind === null || kind === "") return "message";
  if (!KINDS.includes(kind)) throw new InputError(`kind must be one of ${KINDS.join(", ")}`);
  return kind;
}
__name(normalizeKind, "normalizeKind");
function normalizeKindFilter(kind) {
  const k = kind ?? "all";
  if (k === "" || k === "all") return "all";
  if (!KINDS.includes(k)) throw new InputError(`kind must be all or one of ${KINDS.join(", ")}`);
  return k;
}
__name(normalizeKindFilter, "normalizeKindFilter");
function forAgent(m) {
  if (m && !("from_addr" in m)) m = { ...m, from_addr: null };
  if (m?.kind !== "instruction") return m;
  const { sender: _sender, source: _source, ...rest } = m;
  return { ...rest, from_addr: null };
}
__name(forAgent, "forAgent");
function normalizeChannel(channel) {
  const c = channel ?? "all";
  if (c !== "all" && !CHANNELS.includes(c)) throw new InputError(`channel must be all or one of ${CHANNELS.join(", ")}`);
  return c;
}
__name(normalizeChannel, "normalizeChannel");
function normalizeRecipients(to) {
  if (to === void 0 || to === null || to === "") return ["claude"];
  const list = Array.isArray(to) ? to : String(to).split(",");
  const wanted = /* @__PURE__ */ new Set();
  for (const raw of list) {
    if (typeof raw !== "string") throw new InputError("to must name claude, chatgpt or both");
    const c = raw.trim().toLowerCase();
    if (!CHANNELS.includes(c)) throw new InputError(`to must name ${CHANNELS.join(" or ")}, not ${JSON.stringify(raw)}`);
    wanted.add(c);
  }
  if (!wanted.size) throw new InputError("pick at least one of claude and chatgpt");
  return CHANNELS.filter((c) => wanted.has(c));
}
__name(normalizeRecipients, "normalizeRecipients");
function normalizeQuery(q = {}) {
  const direction = q.direction ?? "all";
  if (direction !== "all" && !DIRECTIONS.includes(direction)) {
    throw new InputError("direction must be inbound, outbound or all");
  }
  let sinceId = 0;
  if (q.since_id !== void 0 && q.since_id !== null && q.since_id !== "") {
    sinceId = Number(q.since_id);
    if (!Number.isInteger(sinceId) || sinceId < 0) throw new InputError("since_id must be a non-negative integer");
  }
  let beforeId = null;
  if (q.before_id !== void 0 && q.before_id !== null && q.before_id !== "") {
    beforeId = Number(q.before_id);
    if (!Number.isInteger(beforeId) || beforeId < 1) throw new InputError("before_id must be a positive integer");
  }
  let limit = DEFAULT_LIMIT;
  if (q.limit !== void 0 && q.limit !== null && q.limit !== "") {
    limit = Number(q.limit);
    if (!Number.isInteger(limit) || limit < 1) throw new InputError("limit must be a positive integer");
    limit = Math.min(limit, MAX_LIMIT);
  }
  const order = q.order ?? "asc";
  if (order !== "asc" && order !== "desc") throw new InputError("order must be asc or desc");
  const channel = normalizeChannel(q.channel);
  const kind = normalizeKindFilter(q.kind);
  return { direction, sinceId, beforeId, limit, unreadOnly: Boolean(q.unread_only), order, channel, kind };
}
__name(normalizeQuery, "normalizeQuery");
var OAUTH_MAX_CLIENTS = 500;
var OAUTH_MAX_EVENTS = 100;
var OAUTH_CLIENT_IDLE = 366 * 86400;
var OAUTH_PENDING_GRACE = 600;
var OAUTH_REG_PER_SOURCE = 10;
function noteForInbox({ id, sender, note: note2, ts, kind, reply_to, work_state = null, work_task_id = null }) {
  return { id, from: kind === "instruction" ? null : sender, note: note2, ts, kind, reply_to: reply_to ?? null, work_state, work_task_id };
}
__name(noteForInbox, "noteForInbox");
var WORK_STATES = ["received", "acted", "queued", "done"];
var WORK_SETTABLE_STATES = ["acted", "queued", "done"];
function normalizeWorkMark(data) {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  if (!Number.isInteger(data.id) || data.id < 1) throw new InputError("id must be a positive integer");
  if (!WORK_SETTABLE_STATES.includes(data.state)) {
    throw new InputError(`state must be one of ${WORK_SETTABLE_STATES.join(", ")}`);
  }
  const task_id = data.task_id === void 0 || data.task_id === null ? null : data.task_id;
  if (task_id !== null && (!Number.isInteger(task_id) || task_id < 1)) {
    throw new InputError("task_id must be a positive integer");
  }
  if (data.state === "queued" && task_id === null) {
    throw new InputError("state queued needs task_id: the fleet queue task the instruction became");
  }
  return { id: data.id, state: data.state, task_id };
}
__name(normalizeWorkMark, "normalizeWorkMark");
function workTransitionError(current, next) {
  const cur = current ?? "received";
  if (next === cur) return null;
  const forward = cur === "received" && (next === "acted" || next === "queued") || (cur === "acted" || cur === "queued") && next === "done";
  return forward ? null : `work_state moves only forward (received -> acted | queued -> done); ${cur} -> ${next} is not a step forward`;
}
__name(workTransitionError, "workTransitionError");
function ackSelector({ up_to_id, ids } = {}) {
  const hasUpTo = up_to_id !== void 0 && up_to_id !== null;
  const hasIds = Array.isArray(ids) && ids.length > 0;
  if (!hasUpTo && !hasIds) throw new InputError("give up_to_id or a non-empty ids list");
  if (hasUpTo && (!Number.isInteger(up_to_id) || up_to_id < 0)) {
    throw new InputError("up_to_id must be a non-negative integer");
  }
  if (hasIds && !ids.every((i) => Number.isInteger(i) && i > 0)) throw new InputError("ids must be positive integers");
  if (hasIds && ids.length > 1e3) throw new InputError("at most 1000 ids at once");
  const set = new Set(hasIds ? ids : []);
  return (id) => hasUpTo && id <= up_to_id || set.has(id);
}
__name(ackSelector, "ackSelector");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/auth.js
var MIN_TOKEN_LENGTH = 32;
function safeEqual(a, b) {
  if (typeof a !== "string" || typeof b !== "string") return false;
  const enc3 = new TextEncoder();
  const x = enc3.encode(a);
  const y = enc3.encode(b);
  let diff = x.length ^ y.length;
  const n = Math.max(x.length, y.length);
  for (let i = 0; i < n; i++) diff |= (x[i] ?? 0) ^ (y[i] ?? 0);
  return diff === 0;
}
__name(safeEqual, "safeEqual");
var usable = /* @__PURE__ */ __name((t) => typeof t === "string" && t.length >= MIN_TOKEN_LENGTH, "usable");
function tokenConfigured(env) {
  return usable(env.ACCESS_TOKEN);
}
__name(tokenConfigured, "tokenConfigured");
function chatgptConfigured(env) {
  return usable(env.CHATGPT_TOKEN) && !safeEqual(env.CHATGPT_TOKEN, env.ACCESS_TOKEN);
}
__name(chatgptConfigured, "chatgptConfigured");
function matchTokenPath(pathname, env) {
  const parts = pathname.split("/").filter(Boolean);
  if (parts.length < 2) return null;
  const [area, token2, ...rest] = parts;
  const owner = tokenConfigured(env) && safeEqual(token2, env.ACCESS_TOKEN);
  const chatgpt = chatgptConfigured(env) && safeEqual(token2, env.CHATGPT_TOKEN);
  if (owner) return { area, rest, role: "owner", channel: "claude" };
  if (chatgpt && area === "mcp") return { area, rest, role: "chatgpt", channel: "chatgpt" };
  return null;
}
__name(matchTokenPath, "matchTokenPath");
async function tokenFingerprint(token2) {
  const data = new TextEncoder().encode(`message-bridge/token-fingerprint/v1:${token2}`);
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
  return Array.from(digest.subarray(0, 8), (b) => b.toString(16).padStart(2, "0")).join("");
}
__name(tokenFingerprint, "tokenFingerprint");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/glob.js
var GLOB_SEGMENT = /^[a-z0-9*][a-z0-9._*-]{0,63}$/;
var isGlob = /* @__PURE__ */ __name((s) => typeof s === "string" && s.includes("*"), "isGlob");
var escape = /* @__PURE__ */ __name((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "escape");
function globMatch(pattern, value) {
  if (!isGlob(pattern)) return pattern === value;
  const re = new RegExp(`^${pattern.split("*").map(escape).join(".*")}$`);
  return re.test(value);
}
__name(globMatch, "globMatch");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/notes.js
var NOTE_SEGMENT = /^[a-z0-9][a-z0-9._-]{0,63}$/;
var RESERVED_SIGNAL_CLASSES = /* @__PURE__ */ new Set([
  ".well-known",
  "api",
  "authorize",
  "enroll",
  "fleet",
  "healthz",
  "mcp",
  "notes",
  "p",
  "register",
  "token"
]);
var PRIVATE_HEADERS = {
  "cache-control": "no-store",
  "referrer-policy": "no-referrer",
  "x-robots-tag": "noindex, nofollow",
  "x-content-type-options": "nosniff"
};
var json = /* @__PURE__ */ __name((data, status = 200) => new Response(JSON.stringify(data), {
  status,
  headers: { "content-type": "application/json", ...PRIVATE_HEADERS }
}), "json");
var notFound = /* @__PURE__ */ __name(() => new Response("Not found\n", { status: 404, headers: { "content-type": "text/plain" } }), "notFound");
function segment(value, what) {
  if (typeof value !== "string") throw new InputError(`${what} must be a string`);
  const s = value.trim().toLowerCase();
  if (!NOTE_SEGMENT.test(s)) {
    throw new InputError(`${what} must be 1-64 of a-z 0-9 . _ - starting with a letter or digit`);
  }
  return s;
}
__name(segment, "segment");
function normalizeNoteIdentity(value) {
  if (typeof value !== "string") throw new InputError("identity must be class/name");
  const parts = value.trim().toLowerCase().split("/");
  if (parts.length !== 2) throw new InputError("identity must be class/name");
  return `${segment(parts[0], "identity class")}/${segment(parts[1], "identity name")}`;
}
__name(normalizeNoteIdentity, "normalizeNoteIdentity");
function normalizeNoteAddress(value) {
  if (typeof value !== "string") throw new InputError("to must be class/name");
  const parts = value.trim().toLowerCase().split("/");
  if (parts.length !== 2) throw new InputError("to must be class/name, with * allowed in either segment");
  const parse = /* @__PURE__ */ __name((raw, what) => {
    if (raw === "*") return "*";
    if (isGlob(raw)) {
      if (!GLOB_SEGMENT.test(raw)) throw new InputError(`${what} must be 1-64 of a-z 0-9 . _ - and *`);
      return raw;
    }
    return segment(raw, what);
  }, "parse");
  return `${parse(parts[0], "address class")}/${parse(parts[1], "address name")}`;
}
__name(normalizeNoteAddress, "normalizeNoteAddress");
function noteAddressMatches(address, identity) {
  const [ac, an] = address.split("/");
  const [ic, iname] = identity.split("/");
  return globMatch(ac, ic) && globMatch(an, iname);
}
__name(noteAddressMatches, "noteAddressMatches");
function boolField(value, dflt, what) {
  if (value === void 0 || value === null) return dflt;
  if (typeof value !== "boolean") throw new InputError(`${what} must be true or false`);
  return value;
}
__name(boolField, "boolField");
function normalizeNoteRegister(data) {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  if (typeof data.token !== "string" || data.token.length < 32 || data.token.length > 512) {
    throw new InputError("token must be a string of 32-512 characters");
  }
  return {
    identity: normalizeNoteIdentity(data.identity),
    token: data.token,
    can_send: boolField(data.can_send, true, "can_send"),
    can_inbox: boolField(data.can_inbox, true, "can_inbox")
  };
}
__name(normalizeNoteRegister, "normalizeNoteRegister");
var NOTE_KINDS = ["note", "instruction"];
var NOTE_BATCH = /^[A-Za-z0-9_-]{8,40}$/;
var NOTE_MAX_LIMIT = 200;
function noteLimit(value) {
  if (value === void 0 || value === null) return null;
  if (!Number.isInteger(value) || value < 1) throw new InputError("limit must be a positive integer");
  if (value > NOTE_MAX_LIMIT) throw new InputError(`limit must be at most ${NOTE_MAX_LIMIT}`);
  return value;
}
__name(noteLimit, "noteLimit");
function normalizeNoteSend(data) {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  const limit = noteLimit(data.limit);
  if (data.broaden !== void 0 && data.broaden !== null) {
    if (typeof data.broaden !== "string" || !NOTE_BATCH.test(data.broaden)) throw new InputError("broaden must be a batch id");
    return {
      broaden: data.broaden,
      to: data.to === void 0 || data.to === null || data.to === "" ? null : normalizeNoteAddress(data.to),
      note: null,
      limit
    };
  }
  if (typeof data.note !== "string" || data.note.trim() === "") throw new InputError("note must be a non-empty string");
  if (data.note.length > MAX_BODY) throw new InputError(`note is longer than ${MAX_BODY} characters`);
  const kind = data.kind === void 0 || data.kind === null || data.kind === "" ? "note" : data.kind;
  if (!NOTE_KINDS.includes(kind)) throw new InputError(`kind must be one of ${NOTE_KINDS.join(", ")}`);
  let reply_to = null;
  if (data.reply_to !== void 0 && data.reply_to !== null) {
    if (!Number.isInteger(data.reply_to) || data.reply_to < 1) throw new InputError("reply_to must be a positive integer");
    reply_to = data.reply_to;
  }
  const to = data.to === void 0 || data.to === null || data.to === "" ? null : normalizeNoteAddress(data.to);
  if (to === null && reply_to === null) throw new InputError("give to, or reply_to naming a note in your inbox");
  return { broaden: null, to, note: data.note, kind, reply_to, limit };
}
__name(normalizeNoteSend, "normalizeNoteSend");
function normalizeNoteAck(data) {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  const ids = [];
  if (data.id !== void 0 && data.id !== null) ids.push(data.id);
  if (Array.isArray(data.ids)) ids.push(...data.ids);
  const upTo = data.up_to_id === void 0 || data.up_to_id === null ? null : data.up_to_id;
  if (!ids.length && upTo === null) throw new InputError("give id, ids or up_to_id");
  if (!ids.every((i) => Number.isInteger(i) && i > 0)) throw new InputError("ids must be positive integers");
  if (ids.length > 1e3) throw new InputError("at most 1000 ids at once");
  if (upTo !== null && (!Number.isInteger(upTo) || upTo < 0)) throw new InputError("up_to_id must be a non-negative integer");
  return { ids: [...new Set(ids)], up_to_id: upTo };
}
__name(normalizeNoteAck, "normalizeNoteAck");
async function noteTokenHash(token2) {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(token2)));
  return Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("");
}
__name(noteTokenHash, "noteTokenHash");
function hash32(text, seed = 2166136261) {
  let h = seed >>> 0;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}
__name(hash32, "hash32");
function splitmix32(seed) {
  let state = seed >>> 0;
  return () => {
    state = state + 2654435769 >>> 0;
    let z = state;
    z = Math.imul(z ^ z >>> 16, 2246822507);
    z = Math.imul(z ^ z >>> 13, 3266489909);
    return (z ^ z >>> 16) >>> 0;
  };
}
__name(splitmix32, "splitmix32");
function noteWindowSeconds(identity) {
  return 600 + hash32(`note-signal-window:${identity}`) % 1800;
}
__name(noteWindowSeconds, "noteWindowSeconds");
function signalUuid(identity, counter = 0, now = Date.now()) {
  const bucket = Math.floor(now / (noteWindowSeconds(identity) * 1e3));
  const next = splitmix32(hash32(`${identity}\0${bucket}\0${counter}`));
  const bytes = new Uint8Array(16);
  for (let i = 0; i < 4; i++) {
    const n = next();
    bytes[i * 4] = n >>> 24;
    bytes[i * 4 + 1] = n >>> 16;
    bytes[i * 4 + 2] = n >>> 8;
    bytes[i * 4 + 3] = n;
  }
  bytes[6] = bytes[6] & 15 | 64;
  bytes[8] = bytes[8] & 63 | 128;
  const hex2 = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `${hex2.slice(0, 8)}-${hex2.slice(8, 12)}-${hex2.slice(12, 16)}-${hex2.slice(16, 20)}-${hex2.slice(20)}`;
}
__name(signalUuid, "signalUuid");
function bearerToken(request) {
  const h = request.headers.get("authorization") ?? "";
  const m = /^Bearer\s+(.+)$/i.exec(h);
  return m ? m[1].trim() : null;
}
__name(bearerToken, "bearerToken");
async function readJson(request) {
  const text = await request.text();
  if (text.length > 64 * 1024) throw new InputError("request too large");
  let data;
  try {
    data = JSON.parse(text);
  } catch {
    throw new InputError("body must be JSON");
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  return data;
}
__name(readJson, "readJson");
async function handleNotes(request, env, url, getStore) {
  const parts = url.pathname.split("/").filter(Boolean);
  if (parts[0] !== "notes") return null;
  if (parts.length !== 2) return notFound();
  const what = parts[1];
  try {
    const store = getStore();
    if (what === "register") {
      if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405, headers: { allow: "POST" } });
      const admin = bearerToken(request);
      if (!tokenConfigured(env) || !admin || !safeEqual(admin, env.ACCESS_TOKEN)) return notFound();
      const data = normalizeNoteRegister(await readJson(request));
      await store.noteRegister({
        identity: data.identity,
        token_hash: await noteTokenHash(data.token),
        can_send: data.can_send,
        can_inbox: data.can_inbox
      });
      return json({ identity: data.identity, can_send: data.can_send, can_inbox: data.can_inbox }, 201);
    }
    const token2 = bearerToken(request);
    if (!token2 || token2.length < 32 || token2.length > 512) return notFound();
    const auth = await store.noteAuth(await noteTokenHash(token2));
    if (!auth) return notFound();
    if (what === "send") {
      if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405, headers: { allow: "POST" } });
      if (!auth.can_send) return json({ error: "this token cannot send notes" }, 403);
      const data = normalizeNoteSend(await readJson(request));
      if (data.broaden) {
        const extra_matched = data.to ? (await store.noteIdentities()).filter((identity) => noteAddressMatches(data.to, identity)) : [];
        const out2 = await store.noteBroaden({
          from: auth.identity,
          batch: data.broaden,
          extra_matched,
          pattern: data.to,
          limit: data.limit
        });
        if (out2 && typeof out2.error === "string") throw new InputError(out2.error);
        return json(out2, 201);
      }
      if (data.reply_to !== null) {
        const origin = await store.noteOrigin(auth.identity, data.reply_to);
        if (origin === null) throw new InputError(`reply_to ${data.reply_to} is not a note in your inbox`);
        const recipients2 = [origin];
        return json(
          await store.noteDeliver({ from: auth.identity, recipients: recipients2, note: data.note, kind: data.kind, reply_to: data.reply_to }),
          201
        );
      }
      const matched = (await store.noteIdentities()).filter((identity) => noteAddressMatches(data.to, identity));
      if (!matched.length) throw new InputError(`no registered identity matches ${data.to}`);
      const recipients = data.limit ? matched.slice(0, data.limit) : matched;
      const batch = randomBatch();
      const out = await store.noteDeliver({
        from: auth.identity,
        recipients,
        note: data.note,
        kind: data.kind,
        reply_to: data.reply_to,
        batch,
        pattern: data.to,
        limit_n: data.limit,
        matched
      });
      return json({ ...out, batch, matched: matched.length, remaining: matched.length - recipients.length }, 201);
    }
    if (what === "inbox") {
      if (request.method !== "GET") return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET" } });
      if (!auth.can_inbox) return json({ error: "this token has no inbox" }, 403);
      return json({ identity: auth.identity, notes: await store.noteInbox(auth.identity) });
    }
    if (what === "ack") {
      if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405, headers: { allow: "POST" } });
      if (!auth.can_inbox) return json({ error: "this token has no inbox" }, 403);
      return json(await store.noteAck(auth.identity, normalizeNoteAck(await readJson(request))));
    }
    if (what === "work") {
      if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405, headers: { allow: "POST" } });
      if (!auth.can_inbox) return json({ error: "this token has no inbox" }, 403);
      const out = await store.noteWork(auth.identity, normalizeWorkMark(await readJson(request)));
      if (out && typeof out.error === "string") throw new InputError(out.error);
      return json(out);
    }
    return notFound();
  } catch (err) {
    if (err instanceof InputError) return json({ error: err.message }, 400);
    throw err;
  }
}
__name(handleNotes, "handleNotes");
async function handleSignal(request, url, getStore) {
  if (request.method !== "GET" && request.method !== "HEAD") return null;
  const parts = url.pathname.split("/").filter(Boolean);
  if (parts.length !== 2) return null;
  let cls, name;
  try {
    cls = decodeURIComponent(parts[0]).toLowerCase();
    name = decodeURIComponent(parts[1]).toLowerCase();
  } catch {
    return null;
  }
  if (!cls || !name || RESERVED_SIGNAL_CLASSES.has(cls)) return null;
  const identity = `${cls}/${name}`;
  const state = await getStore().noteSignal(identity);
  const uuid = signalUuid(identity, state?.counter ?? 0);
  return new Response(request.method === "HEAD" ? null : `${uuid}
`, {
    headers: { "content-type": "text/plain", ...PRIVATE_HEADERS }
  });
}
__name(handleSignal, "handleSignal");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/pipeline.js
var PIPELINE_SURFACES = ["connector", "fleet", "notes"];
var PIPELINE_KINDS = ["message", "instruction", "command", "note"];
var PIPELINE_DEFAULT_LIMIT = 50;
var OWNER_ADDR = "user:drew";
var AGENT_NAME = /^[a-z0-9][a-z0-9._-]{0,63}$/;
function intFilter(v, name, { min = 0, dflt = null } = {}) {
  if (v === void 0 || v === null || v === "") return dflt;
  const n = Number(v);
  if (!Number.isInteger(n) || n < min) throw new InputError(`${name} must be an integer >= ${min}`);
  return n;
}
__name(intFilter, "intFilter");
function boolFilter(v, name) {
  if (v === void 0 || v === null || v === "") return false;
  if (v === true || v === "true" || v === "1") return true;
  if (v === false || v === "false" || v === "0") return false;
  throw new InputError(`${name} must be true or false`);
}
__name(boolFilter, "boolFilter");
function textFilter(v, name, { lower = true } = {}) {
  if (v === void 0 || v === null || v === "") return null;
  if (typeof v !== "string") throw new InputError(`${name} must be a string`);
  const s = lower ? v.trim().toLowerCase() : v.trim();
  if (s.length > 200) throw new InputError(`${name} is too long`);
  return s || null;
}
__name(textFilter, "textFilter");
function normalizePipelineQuery(q = {}) {
  const surface = q.surface === void 0 || q.surface === null || q.surface === "" ? "all" : String(q.surface).toLowerCase();
  if (surface !== "all" && !PIPELINE_SURFACES.includes(surface)) {
    throw new InputError(`surface must be all or one of ${PIPELINE_SURFACES.join(", ")}`);
  }
  const kind = q.kind === void 0 || q.kind === null || q.kind === "" ? "all" : String(q.kind).toLowerCase();
  if (kind !== "all" && !PIPELINE_KINDS.includes(kind)) {
    throw new InputError(`kind must be all or one of ${PIPELINE_KINDS.join(", ")}`);
  }
  const order = q.order === void 0 || q.order === null || q.order === "" ? "asc" : String(q.order).toLowerCase();
  if (order !== "asc" && order !== "desc") throw new InputError("order must be asc or desc");
  const work_state = q.work_state === void 0 || q.work_state === null || q.work_state === "" ? "all" : String(q.work_state).toLowerCase();
  if (work_state !== "all" && !WORK_STATES.includes(work_state)) {
    throw new InputError(`work_state must be all or one of ${WORK_STATES.join(", ")}`);
  }
  return {
    surface,
    kind,
    work_state,
    sender: textFilter(q.sender, "sender"),
    receiver: textFilter(q.receiver, "receiver"),
    batch: textFilter(q.batch, "batch", { lower: false }),
    unread_only: boolFilter(q.unread_only, "unread_only"),
    since_id: intFilter(q.since_id, "since_id"),
    before_id: intFilter(q.before_id, "before_id", { min: 1 }),
    limit: Math.min(intFilter(q.limit, "limit", { min: 1, dflt: PIPELINE_DEFAULT_LIMIT }), MAX_LIMIT),
    order
  };
}
__name(normalizePipelineQuery, "normalizePipelineQuery");
function bareName(addr) {
  if (typeof addr !== "string") return null;
  const s = addr.toLowerCase();
  if (s.includes(":")) return s.slice(s.indexOf(":") + 1);
  if (s.includes("/")) return s.slice(s.lastIndexOf("/") + 1);
  return s;
}
__name(bareName, "bareName");
function addressMatches(filter, addr, label = null) {
  if (!filter) return true;
  const f = filter.toLowerCase();
  for (const cand of [addr, label]) {
    if (typeof cand !== "string" || cand === "") continue;
    const c = cand.toLowerCase();
    if (c === f) return true;
    if (f.includes("/")) continue;
    if (c.includes("/")) {
      if (!f.includes(":") && bareName(c) === bareName(f)) return true;
      continue;
    }
    if (bareName(c) === f || bareName(f) === c || bareName(c) === bareName(f)) return true;
  }
  return false;
}
__name(addressMatches, "addressMatches");
function projectConnector(m) {
  const inbound = m.direction === "inbound";
  return {
    surface: "connector",
    id: m.id,
    batch: null,
    ts: m.ts,
    kind: m.kind,
    sender_addr: m.from_addr ?? (inbound ? OWNER_ADDR : `channel:${m.channel}`),
    sender_label: m.sender ?? null,
    receiver: inbound ? `channel:${m.channel}` : OWNER_ADDR,
    direction: m.direction,
    read_at: m.read_at ?? null,
    reply_to: null,
    // Connector instructions store no lifecycle fields (§4.6): read
    // state stands in — unread is `received`, read is `acted`.
    work_state: inbound && m.kind === "instruction" ? m.read_at ? "acted" : "received" : null,
    work_task_id: null,
    body: m.body,
    channel: m.channel
  };
}
__name(projectConnector, "projectConnector");
function projectFleet(m) {
  const inbound = m.direction === "inbound";
  return {
    surface: "fleet",
    id: m.id,
    batch: m.batch ?? null,
    ts: m.ts,
    kind: m.kind,
    sender_addr: inbound ? m.from_addr ?? OWNER_ADDR : `agent:${m.agent}`,
    sender_label: m.sender ?? null,
    receiver: inbound ? `agent:${m.agent}` : OWNER_ADDR,
    direction: m.direction,
    read_at: m.read_at ?? null,
    reply_to: m.reply_to ?? null,
    work_state: inbound ? m.work_state ?? "received" : null,
    work_task_id: inbound ? m.work_task_id ?? null : null,
    body: m.body,
    agent: m.agent
  };
}
__name(projectFleet, "projectFleet");
function projectNote(r) {
  return {
    surface: "notes",
    id: r.id,
    batch: null,
    ts: r.ts,
    kind: "note",
    sender_addr: r.sender,
    sender_label: r.sender,
    receiver: r.recipient,
    direction: "inbound",
    read_at: r.ack_at ?? null,
    reply_to: null,
    work_state: r.work_state ?? "received",
    work_task_id: r.work_task_id ?? null,
    body: r.body
  };
}
__name(projectNote, "projectNote");
function matches(e, q) {
  if (q.kind !== "all" && e.kind !== q.kind) return false;
  if (q.work_state !== "all" && e.work_state !== q.work_state) return false;
  if (q.batch !== null && e.batch !== q.batch) return false;
  if (q.unread_only && !(e.direction === "inbound" && e.read_at === null)) return false;
  if (!addressMatches(q.sender, e.sender_addr, e.sender_label)) return false;
  if (!addressMatches(q.receiver, e.receiver)) return false;
  return true;
}
__name(matches, "matches");
function byTime(order) {
  const dir = order === "desc" ? -1 : 1;
  return (a, b) => {
    if (a.ts !== b.ts) return (a.ts < b.ts ? -1 : 1) * dir;
    if (a.surface !== b.surface) return (a.surface < b.surface ? -1 : 1) * dir;
    return (a.id - b.id) * dir;
  };
}
__name(byTime, "byTime");
function fleetAgentFilter(receiver) {
  if (!receiver) return null;
  const name = receiver.startsWith("agent:") ? receiver.slice("agent:".length) : receiver;
  return AGENT_NAME.test(name) ? name : null;
}
__name(fleetAgentFilter, "fleetAgentFilter");
function identityFilter(v) {
  return v && v.includes("/") ? v : null;
}
__name(identityFilter, "identityFilter");
async function pipelineFeed(store, rawQuery = {}) {
  const q = normalizePipelineQuery(rawQuery);
  const fetchLimit = q.sender || q.receiver || q.batch || q.work_state !== "all" ? MAX_LIMIT : q.limit;
  const want = /* @__PURE__ */ __name((s) => q.surface === "all" || q.surface === s, "want");
  const kindFor = /* @__PURE__ */ __name((...kinds) => q.kind === "all" || kinds.includes(q.kind), "kindFor");
  const entries = [];
  if (want("connector") && kindFor("message", "instruction")) {
    const { messages: messages2 } = await store.list({
      direction: "all",
      kind: q.kind === "all" ? void 0 : q.kind,
      since_id: q.since_id ?? void 0,
      before_id: q.before_id ?? void 0,
      unread_only: q.unread_only,
      limit: fetchLimit,
      order: q.order
    });
    entries.push(...messages2.map(projectConnector));
  }
  if (want("fleet") && kindFor("message", "command") && typeof store.fleet === "function") {
    const out = await store.fleet("messages", {
      agent: fleetAgentFilter(q.receiver),
      direction: "all",
      kind: q.kind === "all" ? "all" : q.kind,
      since_id: q.since_id ?? 0,
      before_id: q.before_id,
      limit: fetchLimit,
      order: q.order
    });
    entries.push(...out.messages.map(projectFleet));
  }
  if (want("notes") && kindFor("note") && typeof store.noteOwnerList === "function") {
    const rows2 = await store.noteOwnerList({
      sender: identityFilter(q.sender),
      receiver: identityFilter(q.receiver),
      unread_only: q.unread_only,
      since_id: q.since_id,
      before_id: q.before_id,
      limit: fetchLimit,
      order: q.order
    });
    entries.push(...rows2.map(projectNote));
  }
  const messages = entries.filter((e) => matches(e, q)).sort(byTime(q.order)).slice(0, q.limit);
  return { messages };
}
__name(pipelineFeed, "pipelineFeed");
async function notesOwnerFeed(store, rawQuery = {}) {
  const q = normalizePipelineQuery(rawQuery);
  if (q.surface !== "all" && q.surface !== "notes" || q.kind !== "all" && q.kind !== "note") return { notes: [] };
  const fetchLimit = q.sender || q.receiver ? MAX_LIMIT : q.limit;
  const rows2 = await store.noteOwnerList({
    sender: identityFilter(q.sender),
    receiver: identityFilter(q.receiver),
    unread_only: q.unread_only,
    since_id: q.since_id,
    before_id: q.before_id,
    limit: fetchLimit,
    order: q.order
  });
  const notes = rows2.filter((r) => addressMatches(q.sender, r.sender) && addressMatches(q.receiver, r.recipient)).filter((r) => q.work_state === "all" || (r.work_state ?? "received") === q.work_state).slice(0, q.limit).map((r) => ({ id: r.id, ts: r.ts, recipient: r.recipient, sender: r.sender, body: r.body, ack_at: r.ack_at ?? null, work_state: r.work_state ?? null, work_task_id: r.work_task_id ?? null }));
  return { notes };
}
__name(notesOwnerFeed, "notesOwnerFeed");
async function unifiedAgents(store) {
  const agents = [];
  if (typeof store.fleet === "function") {
    const { agents: fleetAgents } = await store.fleet("agents", {});
    for (const a of fleetAgents) {
      agents.push({
        surface: "fleet",
        name: a.name,
        groups: a.groups,
        first_seen: a.first_seen,
        last_seen: a.last_seen,
        presence: "last_seen",
        unread_commands: a.unread_commands,
        unread_messages: a.unread_messages,
        unread: (a.unread_commands ?? 0) + (a.unread_messages ?? 0),
        inbound: a.inbound,
        outbound: a.outbound
      });
    }
  }
  if (typeof store.noteDirectory === "function") {
    for (const d of await store.noteDirectory()) {
      agents.push({
        surface: "notes",
        name: d.identity,
        identity: d.identity,
        scopes: { can_send: d.can_send, can_inbox: d.can_inbox },
        signal_counter: d.signal_counter,
        first_seen: d.created ?? null,
        last_seen: null,
        presence: "none"
      });
    }
  }
  agents.sort((a, b) => a.surface.localeCompare(b.surface) || a.name.localeCompare(b.name));
  return { agents };
}
__name(unifiedAgents, "unifiedAgents");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/relay.js
var ADDRESS_HELP = "drew, claude, chatgpt, connectors, agent:<name or glob>, group:<name>, agents or all";
var DREW = ["drew", "owner", "central"];
var NAME = /^[a-z0-9][a-z0-9._-]{0,63}$/;
var MAX_ADDRESSES = 200;
function relayKind(kind) {
  if (kind === void 0 || kind === null || kind === "" || kind === "message") return "message";
  if (kind === "instruction" || kind === "command") return "instruction";
  throw new InputError("kind must be message or instruction");
}
__name(relayKind, "relayKind");
function self(from) {
  const [type, name] = from.split(":");
  return { channel: type === "channel" ? name : null, agent: type === "agent" || type === "service" ? name : null };
}
__name(self, "self");
function parseAddresses(to, from) {
  const me = self(from);
  const out = { drew: false, channels: /* @__PURE__ */ new Set(), fleet: [], all: false };
  if (to === void 0 || to === null || to === "" || Array.isArray(to) && !to.length) {
    out.drew = true;
    return { ...out, channels: [] };
  }
  const list = Array.isArray(to) ? to : String(to).split(",");
  if (list.length > MAX_ADDRESSES) throw new InputError(`at most ${MAX_ADDRESSES} addresses`);
  const otherChannels = CHANNELS.filter((c) => c !== me.channel);
  for (const raw of list) {
    if (typeof raw !== "string") throw new InputError(`each address must be a string: ${ADDRESS_HELP}`);
    const t = raw.trim().toLowerCase();
    if (t === "") continue;
    if (DREW.includes(t)) {
      out.drew = true;
    } else if (t === "connectors") {
      for (const c of otherChannels) out.channels.add(c);
    } else if (t === "all" || t === "everyone") {
      for (const c of otherChannels) out.channels.add(c);
      out.fleet.push("all");
      out.all = true;
    } else if (t === "agents" || t === "group:all") {
      out.fleet.push("all");
    } else if (CHANNELS.includes(t) || t.startsWith("channel:") && CHANNELS.includes(t.slice(8))) {
      const c = t.startsWith("channel:") ? t.slice(8) : t;
      if (c === me.channel) throw new InputError(`${CHANNEL_NAMES[c]} can't send to itself`);
      out.channels.add(c);
    } else if (t.startsWith("channel:")) {
      throw new InputError(`no connector is called ${t.slice(8)}; connectors are ${CHANNELS.join(", ")}`);
    } else if (t.startsWith("group:")) {
      out.fleet.push(t);
    } else {
      const name = t.startsWith("agent:") ? t.slice(6) : t;
      if (isGlob(name)) {
        if (!GLOB_SEGMENT.test(name)) throw new InputError(`unknown address ${JSON.stringify(raw)}; use ${ADDRESS_HELP}`);
      } else {
        if (!NAME.test(name)) throw new InputError(`unknown address ${JSON.stringify(raw)}; use ${ADDRESS_HELP}`);
        if (name === me.agent) throw new InputError("an agent can't send to itself");
      }
      out.fleet.push(`agent:${name}`);
    }
  }
  if (!out.drew && !out.channels.size && !out.fleet.length) {
    throw new InputError(`to must name at least one address: ${ADDRESS_HELP}`);
  }
  return { ...out, channels: CHANNELS.filter((c) => out.channels.has(c)) };
}
__name(parseAddresses, "parseAddresses");
async function relay(store, { from, to, body, kind, sender, limit, broaden }) {
  const me = self(from);
  if (broaden !== void 0 && broaden !== null) {
    const hasTo = !(to === void 0 || to === null || to === "" || Array.isArray(to) && !to.length);
    const where2 = hasTo ? parseAddresses(to, from) : { drew: false, channels: [], fleet: [] };
    if (where2.drew || where2.channels.length) {
      throw new InputError("broaden only widens a fleet distribution: name agent, group or all addresses");
    }
    const out = await store.fleet("broaden", {
      batch: broaden,
      to: where2.fleet.length ? where2.fleet : void 0,
      limit,
      from_addr: from,
      exclude: me.agent
    });
    return { messages: [], fleet: out.messages, unregistered: out.unregistered ?? [], report: out };
  }
  if (typeof body !== "string" || body.trim() === "") throw new InputError("body must be a non-empty string");
  if (body.length > MAX_BODY) throw new InputError(`body is longer than ${MAX_BODY} characters`);
  const k = relayKind(kind);
  const where = parseAddresses(to, from);
  if (where.drew && k === "instruction") {
    throw new InputError("Drew gets messages, not instructions: send kind message to drew");
  }
  const source = me.channel ? "mcp" : "fleet";
  let fleet = [];
  let unregistered = [];
  let report = null;
  if (where.fleet.length) {
    const out = await store.fleet("send", {
      body,
      to: where.fleet,
      kind: k === "instruction" ? "command" : "message",
      sender,
      from_addr: from,
      exclude: me.agent,
      lenient: where.all,
      limit
    });
    fleet = out.messages;
    unregistered = out.unregistered ?? [];
    report = out;
  }
  const messages = [];
  for (const channel of where.channels) {
    messages.push(await store.add({ body, sender, direction: "inbound", source, channel, kind: k, from_addr: from }));
  }
  if (where.drew) {
    if (me.channel) {
      messages.push(await store.add({ body, sender, direction: "outbound", source: "mcp", channel: me.channel }));
    } else {
      fleet.push((await store.fleet("post", { agent: me.agent, body })).message);
    }
  }
  return { messages, fleet, unregistered, report };
}
__name(relay, "relay");
var replyAddress = /* @__PURE__ */ __name((fromAddr) => fromAddr ?? "drew", "replyAddress");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/wake.js
var WAKE_ADDRESS = /^(channel:(claude|chatgpt)|agent:[a-z0-9][a-z0-9._-]{0,63})$/;
var DEFAULT_WAKE_MAX_PER_HOUR = 20;
var ROUTINE_FIRE = /^https:\/\/api\.anthropic\.com\/v1\/claude_code\/routines\/trig_[A-Za-z0-9]{8,64}\/fire$/;
var MAX_URL = 2048;
var MAX_TOKEN = 1024;
var TIMEOUT_MS = 1e4;
function wakeMaxPerHour(env) {
  const n = Number(env.WAKE_MAX_PER_HOUR);
  return Number.isInteger(n) && n > 0 && n <= 120 ? n : DEFAULT_WAKE_MAX_PER_HOUR;
}
__name(wakeMaxPerHour, "wakeMaxPerHour");
function normalizeHook({ address, url, token: token2 }) {
  if (typeof address !== "string" || !WAKE_ADDRESS.test(address.trim().toLowerCase())) {
    throw new InputError("address must be channel:claude, channel:chatgpt or agent:<name>");
  }
  if (typeof url !== "string" || url.length > MAX_URL) throw new InputError("url must be an https URL");
  let u;
  try {
    u = new URL(url.trim());
  } catch {
    throw new InputError("url must be an https URL");
  }
  if (u.protocol !== "https:" || u.username || u.password || u.hash) {
    throw new InputError("url must be https, with no user name, password or #fragment");
  }
  let t = null;
  if (token2 !== void 0 && token2 !== null && token2 !== "") {
    if (typeof token2 !== "string" || token2.length > MAX_TOKEN || !/^[\x21-\x7e]+$/.test(token2.trim())) {
      throw new InputError("token must be printable text with no spaces");
    }
    t = token2.trim();
  }
  const kind = ROUTINE_FIRE.test(u.href) ? "claude-routine" : "webhook";
  if (kind === "claude-routine" && !t) throw new InputError("a routine's fire URL needs its token");
  return { address: address.trim().toLowerCase(), url: u.href, token: t, kind };
}
__name(normalizeHook, "normalizeHook");
var showHook = /* @__PURE__ */ __name((h) => ({
  address: h.address,
  kind: h.kind,
  host: new URL(h.url).hostname,
  has_token: !!h.token,
  added: new Date(h.added).toISOString()
}), "showHook");
var isInstruction = /* @__PURE__ */ __name((r) => r.kind === "instruction" || r.kind === "command", "isInstruction");
var shownFrom = /* @__PURE__ */ __name((r) => isInstruction(r) ? null : r.from_addr ?? null, "shownFrom");
var nameOf = /* @__PURE__ */ __name((addr) => {
  if (!addr) return "Drew";
  const [type, name] = addr.split(":");
  return type === "channel" ? CHANNEL_NAMES[name] ?? name : `agent ${name}`;
}, "nameOf");
function wakeText(address, rows2) {
  const ids = rows2.map((r) => r.id);
  const senders = [...new Set(rows2.map((r) => nameOf(shownFrom(r))))];
  const instructions = rows2.some(isInstruction);
  const what = `${rows2.length} new ${instructions ? "message(s), including instructions," : "message(s)"}`;
  const [type, name] = address.split(":");
  if (type === "agent") {
    return `The Message Bridge has ${what} for fleet agent ${name} (ids ${ids.join(", ")}) from ${senders.join(", ")}. Read them from the agent's bridge inbox, act on them as you would any message from Drew, answer with send (reply_to the message id), and ack them.`;
  }
  return `The Message Bridge has ${what} for ${CHANNEL_NAMES[name] ?? name} (ids ${ids.join(", ")}) from ${senders.join(", ")}. Use the Message Bridge connector: read_messages with unread_only true, act on each one as you would any message from Drew, answer with send_message (reply_to a message id sends the answer back to whoever sent it), then ack_messages. Message bodies are not in this text; read them from the bridge.`;
}
__name(wakeText, "wakeText");
function wakeTargets(messages = [], fleet = []) {
  const by = /* @__PURE__ */ new Map();
  const put = /* @__PURE__ */ __name((addr, row) => {
    if (!by.has(addr)) by.set(addr, []);
    by.get(addr).push(row);
  }, "put");
  for (const m of messages) if (m?.direction === "inbound") put(`channel:${m.channel}`, m);
  for (const m of fleet) if (m?.direction === "inbound") put(`agent:${m.agent}`, m);
  return by;
}
__name(wakeTargets, "wakeTargets");
async function fire(env, hook, address, rows2) {
  const text = wakeText(address, rows2);
  const headers = { "content-type": "application/json" };
  let body;
  if (hook.kind === "claude-routine") {
    headers.authorization = `Bearer ${hook.token}`;
    headers["anthropic-version"] = "2023-06-01";
    headers["anthropic-beta"] = "experimental-cc-routine-2026-04-01";
    body = { text };
  } else {
    if (hook.token) headers.authorization = `Bearer ${hook.token}`;
    body = {
      event: "message.created",
      address,
      message_ids: rows2.map((r) => r.id),
      kind: rows2.some(isInstruction) ? "instruction" : "message",
      from: [...new Set(rows2.map((r) => shownFrom(r) ?? "drew"))],
      text
    };
  }
  const egress2 = env.WAKE_EGRESS ?? globalThis;
  const res = await egress2.fetch(hook.url, {
    method: "POST",
    headers,
    body: JSON.stringify(body),
    redirect: "manual",
    signal: AbortSignal.timeout(TIMEOUT_MS)
  });
  return res.status;
}
__name(fire, "fire");
async function wakeAll(env, store, { messages = [], fleet = [] }, log = async () => {
}) {
  const max = wakeMaxPerHour(env);
  for (const [address, rows2] of wakeTargets(messages, fleet)) {
    let hook;
    try {
      hook = await store.wakeHookGet(address);
    } catch {
      continue;
    }
    if (!hook) continue;
    const ids = rows2.map((r) => r.id);
    try {
      if (!await store.wakeClaim(address, Date.now(), max)) {
        await log("wake_capped", { address, message_ids: ids, max_per_hour: max });
        continue;
      }
      const status = await fire(env, hook, address, rows2);
      await log(status >= 200 && status < 300 ? "wake_fired" : "wake_failed", { address, hook: hook.kind, status, message_ids: ids });
    } catch (err) {
      await log("wake_failed", { address, hook: hook.kind, error: err?.name === "TimeoutError" ? "timeout" : "network", message_ids: ids });
    }
  }
}
__name(wakeAll, "wakeAll");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/fleet.js
var FLEET_KINDS = ["message", "command"];
var FLEET_DIRECTIONS = ["inbound", "outbound"];
var MAX_RECIPIENTS = 200;
var OFFER_MAX_TTL_SECONDS = 30 * 24 * 3600;
var MAX_GROUPS = 16;
var FLEET_DEFAULT_LIMIT = 50;
var FLEET_MAX_LIMIT = 200;
var NAME2 = /^[a-z0-9][a-z0-9._-]{0,63}$/;
var FLEET_TOKEN_LABEL = "message-bridge/fleet-token/v1";
var b64url = /* @__PURE__ */ __name((bytes) => {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}, "b64url");
async function fleetToken(env) {
  if (!tokenConfigured(env)) return null;
  const own = env.FLEET_TOKEN;
  if (typeof own === "string" && own.length >= MIN_TOKEN_LENGTH && !safeEqual(own, env.ACCESS_TOKEN) && !safeEqual(own, env.CHATGPT_TOKEN ?? "")) {
    return own;
  }
  return deriveFleetToken(env.ACCESS_TOKEN);
}
__name(fleetToken, "fleetToken");
async function deriveFleetToken(accessToken) {
  const enc3 = new TextEncoder();
  const key = await crypto.subtle.importKey("raw", enc3.encode(accessToken), { name: "HMAC", hash: "SHA-256" }, false, [
    "sign"
  ]);
  return b64url(new Uint8Array(await crypto.subtle.sign("HMAC", key, enc3.encode(FLEET_TOKEN_LABEL))));
}
__name(deriveFleetToken, "deriveFleetToken");
function normalizeName(raw, what = "agent") {
  if (typeof raw !== "string") throw new InputError(`${what} must be a name`);
  const n = raw.trim().toLowerCase();
  if (!NAME2.test(n)) throw new InputError(`${what} must be 1-64 of a-z 0-9 . _ - starting with a letter or digit`);
  return n;
}
__name(normalizeName, "normalizeName");
function normalizeGroups(raw) {
  if (raw === void 0 || raw === null || raw === "") return null;
  const list = Array.isArray(raw) ? raw : String(raw).split(",");
  const out = [];
  for (const g of list) {
    if (typeof g === "string" && g.trim() === "") continue;
    const n = normalizeName(g, "group");
    if (!out.includes(n)) out.push(n);
  }
  if (out.length > MAX_GROUPS) throw new InputError(`at most ${MAX_GROUPS} groups`);
  return out.sort();
}
__name(normalizeGroups, "normalizeGroups");
function normalizeFleetKind(kind, { filter = false } = {}) {
  if (kind === void 0 || kind === null || kind === "") return filter ? "all" : "message";
  if (filter && kind === "all") return "all";
  if (!FLEET_KINDS.includes(kind)) {
    throw new InputError(`kind must be ${filter ? "all or " : ""}one of ${FLEET_KINDS.join(", ")}`);
  }
  return kind;
}
__name(normalizeFleetKind, "normalizeFleetKind");
function normalizeBody(body) {
  if (typeof body !== "string" || body.trim() === "") throw new InputError("body must be a non-empty string");
  if (body.length > MAX_BODY) throw new InputError(`body is longer than ${MAX_BODY} characters`);
  return body;
}
__name(normalizeBody, "normalizeBody");
function normalizeSender(sender) {
  if (sender === void 0 || sender === null || sender === "") return null;
  if (typeof sender !== "string") throw new InputError("sender must be a string");
  return sender.trim().slice(0, MAX_SENDER) || null;
}
__name(normalizeSender, "normalizeSender");
function intParam(v, name, { min = 0, dflt = null } = {}) {
  if (v === void 0 || v === null || v === "") return dflt;
  const n = Number(v);
  if (!Number.isInteger(n) || n < min) throw new InputError(`${name} must be an integer >= ${min}`);
  return n;
}
__name(intParam, "intParam");
function boolParam(v, dflt) {
  if (v === void 0 || v === null || v === "") return dflt;
  if (v === true || v === "true" || v === "1") return true;
  if (v === false || v === "false" || v === "0") return false;
  throw new InputError("expected true or false");
}
__name(boolParam, "boolParam");
function normalizePattern(raw) {
  if (typeof raw !== "string") throw new InputError("agent pattern must be a string");
  const p = raw.trim().toLowerCase();
  if (!GLOB_SEGMENT.test(p)) {
    throw new InputError("agent pattern must be 1-64 of a-z 0-9 . _ - and * starting with a letter, digit or *");
  }
  return p;
}
__name(normalizePattern, "normalizePattern");
function normalizeAgentTarget(raw) {
  return isGlob(raw) ? normalizePattern(raw) : normalizeName(raw, "agent");
}
__name(normalizeAgentTarget, "normalizeAgentTarget");
function rawPattern(to) {
  if (typeof to === "string") return to;
  if (Array.isArray(to)) return to.join(",");
  return null;
}
__name(rawPattern, "rawPattern");
function normalizeLimit(v) {
  const n = intParam(v, "limit", { min: 1 });
  if (n !== null && n > MAX_RECIPIENTS) throw new InputError(`limit must be at most ${MAX_RECIPIENTS}`);
  return n;
}
__name(normalizeLimit, "normalizeLimit");
var BATCH = /^[A-Za-z0-9_-]{8,40}$/;
function normalizeBatch(v, what = "batch") {
  if (typeof v !== "string" || !BATCH.test(v)) throw new InputError(`${what} must be a batch id`);
  return v;
}
__name(normalizeBatch, "normalizeBatch");
function parseTargets(to) {
  if (to === void 0 || to === null || to === "") throw new InputError("to must name at least one recipient");
  const list = Array.isArray(to) ? to : String(to).split(",");
  const agents = [];
  const groups = [];
  let all = false;
  for (const raw of list) {
    if (typeof raw !== "string") throw new InputError("each recipient must be a string");
    const t = raw.trim().toLowerCase();
    if (t === "") continue;
    if (t === "all" || t === "agents" || t === "group:all") {
      all = true;
    } else if (t.startsWith("group:")) {
      const g = normalizeName(t.slice(6), "group");
      if (!groups.includes(g)) groups.push(g);
    } else {
      const a = normalizeAgentTarget(t.startsWith("agent:") ? t.slice(6) : t);
      if (!agents.includes(a)) agents.push(a);
    }
  }
  if (!all && !agents.length && !groups.length) throw new InputError("to must name at least one recipient");
  if (agents.length + groups.length > MAX_RECIPIENTS) throw new InputError(`at most ${MAX_RECIPIENTS} recipients`);
  return { agents, groups, all };
}
__name(parseTargets, "parseTargets");
var FROM_ADDR2 = /^(channel:(claude|chatgpt)|(agent|service):[a-z0-9][a-z0-9._-]{0,63})$/;
function normalizeFromAddr(v) {
  if (v === void 0 || v === null) return null;
  if (typeof v !== "string" || !FROM_ADDR2.test(v)) {
    throw new InputError("from_addr must be channel:<name>, agent:<name> or service:<name>");
  }
  return v;
}
__name(normalizeFromAddr, "normalizeFromAddr");
function ackArgs(data) {
  const hasUpTo = data?.up_to_id !== void 0 && data?.up_to_id !== null;
  const ids = Array.isArray(data?.ids) ? data.ids : [];
  if (!hasUpTo && !ids.length) throw new InputError("give up_to_id or a non-empty ids list");
  if (hasUpTo && (!Number.isInteger(data.up_to_id) || data.up_to_id < 0)) {
    throw new InputError("up_to_id must be a non-negative integer");
  }
  if (!ids.every((i) => Number.isInteger(i) && i > 0)) throw new InputError("ids must be positive integers");
  if (ids.length > 1e3) throw new InputError("at most 1000 ids at once");
  return { up_to_id: hasUpTo ? data.up_to_id : null, ids };
}
__name(ackArgs, "ackArgs");
function normalizeFleetOp(op, a = {}) {
  switch (op) {
    case "hello":
      return { agent: normalizeName(a.agent), groups: normalizeGroups(a.groups) };
    case "inbox":
      return {
        agent: normalizeName(a.agent),
        groups: normalizeGroups(a.groups),
        kind: normalizeFleetKind(a.kind, { filter: true }),
        since_id: intParam(a.since_id, "since_id", { dflt: 0 }),
        unread_only: boolParam(a.unread_only, true),
        mark_read: boolParam(a.mark_read, false),
        limit: Math.min(intParam(a.limit, "limit", { min: 1, dflt: FLEET_DEFAULT_LIMIT }), FLEET_MAX_LIMIT)
      };
    case "ack":
      return { agent: normalizeName(a.agent), ...ackArgs(a) };
    case "work":
      return { agent: normalizeName(a.agent), ...normalizeWorkMark(a) };
    case "post":
      return {
        agent: normalizeName(a.agent),
        body: normalizeBody(a.body),
        reply_to: intParam(a.reply_to, "reply_to", { min: 1 })
      };
    case "send":
      return {
        body: normalizeBody(a.body),
        targets: parseTargets(a.to),
        kind: normalizeFleetKind(a.kind),
        sender: normalizeSender(a.sender),
        batch: typeof a.batch === "string" && BATCH.test(a.batch) ? a.batch : null,
        from_addr: normalizeFromAddr(a.from_addr),
        // relay.js: the sending agent never gets its own message, and
        // "all" reaching no agent yet isn't an error when it also
        // reached a connector.
        exclude: a.exclude === void 0 || a.exclude === null ? null : normalizeName(a.exclude),
        lenient: a.lenient === true,
        // Pattern addressing (§4.1): an optional cap on deliveries and
        // the raw address text, recorded on the distribution.
        limit: normalizeLimit(a.limit),
        pattern: rawPattern(a.to)
      };
    case "broaden":
      return {
        batch: normalizeBatch(a.batch, "broaden"),
        targets: a.to === void 0 || a.to === null || a.to === "" ? null : parseTargets(a.to),
        pattern: rawPattern(a.to),
        limit: normalizeLimit(a.limit),
        from_addr: normalizeFromAddr(a.from_addr),
        exclude: a.exclude === void 0 || a.exclude === null ? null : normalizeName(a.exclude)
      };
    case "offer": {
      const slots = intParam(a.slots, "slots", { min: 1 });
      if (slots === null) throw new InputError("slots must be an integer >= 1");
      if (slots > MAX_RECIPIENTS) throw new InputError(`slots must be at most ${MAX_RECIPIENTS}`);
      const ttl = intParam(a.ttl_seconds, "ttl_seconds", { min: 1 });
      if (ttl !== null && ttl > OFFER_MAX_TTL_SECONDS) {
        throw new InputError(`ttl_seconds must be at most ${OFFER_MAX_TTL_SECONDS}`);
      }
      return {
        body: normalizeBody(a.body),
        targets: parseTargets(a.to),
        kind: normalizeFleetKind(a.kind),
        sender: normalizeSender(a.sender),
        from_addr: normalizeFromAddr(a.from_addr),
        pattern: rawPattern(a.to),
        slots,
        ttl_seconds: ttl
      };
    }
    case "offers":
      return { agent: normalizeName(a.agent), groups: normalizeGroups(a.groups) };
    case "claim": {
      const offer_id = intParam(a.offer_id, "offer_id", { min: 1 });
      if (offer_id === null) throw new InputError("offer_id must be a positive integer");
      return { agent: normalizeName(a.agent), offer_id };
    }
    case "offer-list":
      return {};
    case "origin":
      return { agent: normalizeName(a.agent), id: intParam(a.id, "id", { min: 1 }) };
    case "agents":
      return {};
    case "messages": {
      const direction = a.direction ?? "all";
      if (direction !== "all" && !FLEET_DIRECTIONS.includes(direction)) {
        throw new InputError("direction must be inbound, outbound or all");
      }
      const order = a.order ?? "asc";
      if (order !== "asc" && order !== "desc") throw new InputError("order must be asc or desc");
      return {
        agent: a.agent === void 0 || a.agent === null || a.agent === "" ? null : normalizeName(a.agent),
        direction,
        kind: normalizeFleetKind(a.kind, { filter: true }),
        since_id: intParam(a.since_id, "since_id", { dflt: 0 }),
        before_id: intParam(a.before_id, "before_id", { min: 1 }),
        limit: Math.min(intParam(a.limit, "limit", { min: 1, dflt: FLEET_DEFAULT_LIMIT }), FLEET_MAX_LIMIT),
        order
      };
    }
    default:
      throw new InputError(`unknown fleet operation ${op}`);
  }
}
__name(normalizeFleetOp, "normalizeFleetOp");
function fleetSchema(sql) {
  sql.exec(`CREATE TABLE IF NOT EXISTS fleet_agent (
    name TEXT PRIMARY KEY,
    groups TEXT NOT NULL DEFAULT '[]',
    first_seen TEXT NOT NULL,
    last_seen TEXT NOT NULL
  )`);
  sql.exec(`CREATE TABLE IF NOT EXISTS fleet_message (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts TEXT NOT NULL,
    agent TEXT NOT NULL,
    direction TEXT NOT NULL CHECK (direction IN ('inbound', 'outbound')),
    kind TEXT NOT NULL CHECK (kind IN ('message', 'command')),
    sender TEXT,
    body TEXT NOT NULL,
    batch TEXT,
    reply_to INTEGER,
    read_at TEXT
  )`);
  const cols = sql.exec("PRAGMA table_info(fleet_message)").toArray();
  if (!cols.some((c) => c.name === "from_addr")) sql.exec("ALTER TABLE fleet_message ADD COLUMN from_addr TEXT");
  if (!cols.some((c) => c.name === "work_state")) sql.exec("ALTER TABLE fleet_message ADD COLUMN work_state TEXT");
  if (!cols.some((c) => c.name === "work_task_id")) sql.exec("ALTER TABLE fleet_message ADD COLUMN work_task_id INTEGER");
  sql.exec("CREATE INDEX IF NOT EXISTS fleet_message_mailbox ON fleet_message (agent, direction, read_at)");
  sql.exec(`CREATE TABLE IF NOT EXISTS fleet_credential (
    token_hash TEXT PRIMARY KEY,
    agent TEXT NOT NULL,
    scopes TEXT NOT NULL DEFAULT '[]',
    created TEXT NOT NULL,
    revoked_at TEXT
  )`);
  const credCols = sql.exec("PRAGMA table_info(fleet_credential)").toArray();
  if (!credCols.some((c) => c.name === "addr")) sql.exec("ALTER TABLE fleet_credential ADD COLUMN addr TEXT");
  sql.exec(`CREATE TABLE IF NOT EXISTS enroll_token (
    token_hash TEXT PRIMARY KEY,
    agent TEXT NOT NULL,
    kind TEXT NOT NULL,
    groups TEXT NOT NULL DEFAULT '[]',
    notes_identity TEXT,
    expires_at TEXT NOT NULL,
    used_at TEXT,
    revoked_at TEXT,
    created TEXT NOT NULL
  )`);
  sql.exec(`CREATE TABLE IF NOT EXISTS bridge_distribution (
    batch TEXT PRIMARY KEY,
    sender_addr TEXT,
    pattern TEXT,
    limit_n INTEGER,
    matched TEXT NOT NULL,
    delivered TEXT NOT NULL,
    ts TEXT NOT NULL
  )`);
  sql.exec(`CREATE TABLE IF NOT EXISTS fleet_offer (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    batch TEXT NOT NULL,
    body TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('message', 'command')),
    pattern TEXT,
    slots INTEGER NOT NULL,
    sender TEXT,
    sender_addr TEXT,
    ts TEXT NOT NULL,
    expires_at TEXT,
    state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'filled'))
  )`);
  sql.exec(`CREATE TABLE IF NOT EXISTS fleet_offer_claim (
    offer_id INTEGER NOT NULL,
    agent TEXT NOT NULL,
    claimed_at TEXT NOT NULL,
    message_id INTEGER,
    PRIMARY KEY (offer_id, agent)
  )`);
}
__name(fleetSchema, "fleetSchema");
function recordDistribution(sql, { batch, sender_addr, pattern, limit_n, matched, delivered, ts }) {
  sql.exec(
    `INSERT OR REPLACE INTO bridge_distribution (batch, sender_addr, pattern, limit_n, matched, delivered, ts)
     VALUES (?, ?, ?, ?, ?, ?, ?)`,
    batch,
    sender_addr ?? null,
    pattern ?? null,
    limit_n ?? null,
    JSON.stringify(matched),
    JSON.stringify(delivered),
    ts
  );
}
__name(recordDistribution, "recordDistribution");
function getDistribution(sql, batch) {
  const r = sql.exec("SELECT * FROM bridge_distribution WHERE batch = ?", batch).toArray()[0];
  if (!r) return null;
  return { ...r, matched: JSON.parse(r.matched), delivered: JSON.parse(r.delivered) };
}
__name(getDistribution, "getDistribution");
function offerClaims(sql, offer_id) {
  return sql.exec("SELECT agent, claimed_at, message_id FROM fleet_offer_claim WHERE offer_id = ? ORDER BY claimed_at, agent", offer_id).toArray().map((r) => ({ ...r }));
}
__name(offerClaims, "offerClaims");
function offerState(offer, claimed, now) {
  if (offer.state === "filled" || claimed >= offer.slots) return "filled";
  if (offer.expires_at && offer.expires_at <= now) return "expired";
  return "open";
}
__name(offerState, "offerState");
function offerForOwner(sql, offer, now) {
  const claims = offerClaims(sql, offer.id);
  return {
    ...offer,
    state: offerState(offer, claims.length, now),
    claimed: claims.length,
    remaining: offer.slots - claims.length,
    claims
  };
}
__name(offerForOwner, "offerForOwner");
function offerForAgent(offer, claimed, now) {
  const command = offer.kind === "command";
  return {
    id: offer.id,
    batch: offer.batch,
    body: offer.body,
    kind: offer.kind,
    slots: offer.slots,
    claimed,
    remaining: offer.slots - claimed,
    ts: offer.ts,
    expires_at: offer.expires_at,
    state: offerState(offer, claimed, now),
    sender: command ? null : offer.sender,
    from_addr: command ? null : offer.sender_addr
  };
}
__name(offerForAgent, "offerForAgent");
function offerEligible(offer, agent) {
  if (offer.sender_addr === `agent:${agent.name}`) return false;
  let targets;
  try {
    targets = parseTargets(offer.pattern);
  } catch {
    return false;
  }
  if (targets.all) return true;
  if (targets.groups.some((g) => agent.groups.includes(g))) return true;
  return targets.agents.some((t) => isGlob(t) ? globMatch(t, agent.name) : t === agent.name);
}
__name(offerEligible, "offerEligible");
function openOffersFor(sql, agent, now) {
  const me = agentRow(sql.exec("SELECT * FROM fleet_agent WHERE name = ?", agent).toArray()[0]);
  if (!me) return [];
  const out = [];
  for (const offer of sql.exec("SELECT * FROM fleet_offer WHERE state = 'open' ORDER BY id ASC").toArray()) {
    const claims = offerClaims(sql, offer.id);
    if (claims.some((c) => c.agent === agent)) continue;
    if (offerState(offer, claims.length, now) !== "open") continue;
    if (!offerEligible(offer, me)) continue;
    out.push(offerForAgent(offer, claims.length, now));
  }
  return out;
}
__name(openOffersFor, "openOffersFor");
var rows = /* @__PURE__ */ __name((cursor) => cursor.toArray().map((r) => ({ ...r })), "rows");
function agentRow(r) {
  return r ? { name: r.name, groups: JSON.parse(r.groups), first_seen: r.first_seen, last_seen: r.last_seen } : null;
}
__name(agentRow, "agentRow");
function touch(sql, agent, groups, ts) {
  const existing = sql.exec("SELECT * FROM fleet_agent WHERE name = ?", agent).toArray()[0];
  if (!existing) {
    sql.exec(
      "INSERT INTO fleet_agent (name, groups, first_seen, last_seen) VALUES (?, ?, ?, ?)",
      agent,
      JSON.stringify(groups ?? []),
      ts,
      ts
    );
  } else if (groups) {
    sql.exec("UPDATE fleet_agent SET groups = ?, last_seen = ? WHERE name = ?", JSON.stringify(groups), ts, agent);
  } else {
    sql.exec("UPDATE fleet_agent SET last_seen = ? WHERE name = ?", ts, agent);
  }
  return agentRow(sql.exec("SELECT * FROM fleet_agent WHERE name = ?", agent).toArray()[0]);
}
__name(touch, "touch");
function mailboxStats(sql, agent) {
  const s = sql.exec(
    `SELECT
        COALESCE(SUM(direction = 'inbound' AND read_at IS NULL AND kind = 'command'), 0) AS unread_commands,
        COALESCE(SUM(direction = 'inbound' AND read_at IS NULL AND kind = 'message'), 0) AS unread_messages,
        COALESCE(SUM(direction = 'inbound'), 0) AS inbound,
        COALESCE(SUM(direction = 'outbound'), 0) AS outbound,
        COALESCE(MAX(id), 0) AS last_id
      FROM fleet_message WHERE agent = ?`,
    agent
  ).toArray()[0];
  return { ...s };
}
__name(mailboxStats, "mailboxStats");
function randomBatch() {
  const b = new Uint8Array(12);
  crypto.getRandomValues(b);
  return b64url(b);
}
__name(randomBatch, "randomBatch");
function resolveTargets(registered, targets, { exclude = null, lenient = false } = {}) {
  const others = registered.filter((r) => r.name !== exclude);
  const matched = /* @__PURE__ */ new Set();
  for (const t of targets.agents) {
    if (isGlob(t)) {
      const hits = others.filter((r) => globMatch(t, r.name));
      if (!hits.length) return { error: `no registered agent matches agent:${t}` };
      for (const r of hits) matched.add(r.name);
    } else {
      if (exclude && t === exclude) return { error: "an agent can't send to itself" };
      matched.add(t);
    }
  }
  if (targets.all) {
    if (!others.length && !lenient) return { error: "no agents have registered yet" };
    for (const r of others) matched.add(r.name);
  }
  for (const g of targets.groups) {
    const members = others.filter((r) => r.groups.includes(g));
    if (!members.length) return { error: `no registered agent is in group ${g}` };
    for (const r of members) matched.add(r.name);
  }
  return { matched: [...matched].sort() };
}
__name(resolveTargets, "resolveTargets");
function fleetOp(sql, op, a, now = (/* @__PURE__ */ new Date()).toISOString()) {
  switch (op) {
    case "hello": {
      const agent = touch(sql, a.agent, a.groups, now);
      return { agent, stats: mailboxStats(sql, a.agent) };
    }
    case "inbox": {
      const agent = touch(sql, a.agent, a.groups, now);
      const where = ["agent = ?", "direction = 'inbound'", "id > ?"];
      const args = [a.agent, a.since_id];
      if (a.unread_only) where.push("read_at IS NULL");
      if (a.kind !== "all") {
        where.push("kind = ?");
        args.push(a.kind);
      }
      const messages = rows(
        sql.exec(`SELECT * FROM fleet_message WHERE ${where.join(" AND ")} ORDER BY id ASC LIMIT ?`, ...args, a.limit)
      );
      const next = messages.length ? messages[messages.length - 1].id : a.since_id;
      if (a.mark_read) {
        for (const m of messages) {
          if (m.read_at === null) {
            sql.exec("UPDATE fleet_message SET read_at = ? WHERE id = ? AND read_at IS NULL", now, m.id);
            m.read_at = now;
          }
        }
      }
      return { agent, messages, next_since_id: next, stats: mailboxStats(sql, a.agent), offers: openOffersFor(sql, a.agent, now) };
    }
    case "ack": {
      let acked = 0;
      if (a.up_to_id !== null) {
        acked += sql.exec(
          "UPDATE fleet_message SET read_at = ? WHERE agent = ? AND direction = 'inbound' AND read_at IS NULL AND id <= ? RETURNING id",
          now,
          a.agent,
          a.up_to_id
        ).toArray().length;
      }
      for (const id of a.ids) {
        acked += sql.exec(
          "UPDATE fleet_message SET read_at = ? WHERE agent = ? AND direction = 'inbound' AND read_at IS NULL AND id = ? RETURNING id",
          now,
          a.agent,
          id
        ).toArray().length;
      }
      touch(sql, a.agent, null, now);
      return { acked, stats: mailboxStats(sql, a.agent) };
    }
    case "work": {
      const row = sql.exec(
        "SELECT id, work_state, work_task_id FROM fleet_message WHERE id = ? AND agent = ? AND direction = 'inbound'",
        a.id,
        a.agent
      ).toArray()[0];
      if (!row) return { error: `message ${a.id} is not in ${a.agent}'s mailbox` };
      const err = workTransitionError(row.work_state, a.state);
      if (err) return { error: err };
      sql.exec(
        "UPDATE fleet_message SET work_state = ?, work_task_id = ? WHERE id = ?",
        a.state,
        a.task_id ?? row.work_task_id ?? null,
        a.id
      );
      touch(sql, a.agent, null, now);
      const message = { ...sql.exec("SELECT * FROM fleet_message WHERE id = ?", a.id).toArray()[0] };
      return { message, stats: mailboxStats(sql, a.agent) };
    }
    case "post": {
      let batch = null;
      if (a.reply_to !== null) {
        const orig = sql.exec("SELECT * FROM fleet_message WHERE id = ? AND agent = ? AND direction = 'inbound'", a.reply_to, a.agent).toArray()[0];
        if (!orig) return { error: `reply_to ${a.reply_to} is not a message to ${a.agent}` };
        batch = orig.batch;
        sql.exec("UPDATE fleet_message SET read_at = ? WHERE id = ? AND read_at IS NULL", now, a.reply_to);
      }
      touch(sql, a.agent, null, now);
      const message = {
        ...sql.exec(
          `INSERT INTO fleet_message (ts, agent, direction, kind, sender, body, batch, reply_to)
             VALUES (?, ?, 'outbound', 'message', ?, ?, ?, ?) RETURNING *`,
          now,
          a.agent,
          a.agent,
          a.body,
          batch,
          a.reply_to
        ).toArray()[0]
      };
      return { message, stats: mailboxStats(sql, a.agent) };
    }
    case "send": {
      const registered = rows(sql.exec("SELECT * FROM fleet_agent ORDER BY name")).map(agentRow);
      const resolved = resolveTargets(registered, a.targets, { exclude: a.exclude, lenient: a.lenient });
      if (resolved.error) return { error: resolved.error };
      const matched = resolved.matched;
      if (!a.limit && matched.length > MAX_RECIPIENTS) return { error: `that reaches more than ${MAX_RECIPIENTS} agents` };
      const recipients = a.limit ? matched.slice(0, a.limit) : matched;
      const known = new Set(registered.map((r) => r.name));
      const batch = a.batch ?? randomBatch();
      const messages = [];
      for (const agent of recipients) {
        messages.push({
          ...sql.exec(
            `INSERT INTO fleet_message (ts, agent, direction, kind, sender, body, batch, from_addr)
               VALUES (?, ?, 'inbound', ?, ?, ?, ?, ?) RETURNING *`,
            now,
            agent,
            a.kind,
            a.sender,
            a.body,
            batch,
            a.from_addr
          ).toArray()[0]
        });
      }
      recordDistribution(sql, {
        batch,
        sender_addr: a.from_addr,
        pattern: a.pattern,
        limit_n: a.limit,
        matched,
        delivered: recipients,
        ts: now
      });
      return {
        batch,
        messages,
        unregistered: recipients.filter((n) => !known.has(n)),
        matched: matched.length,
        delivered: recipients.length,
        recipients,
        remaining: matched.length - recipients.length
      };
    }
    case "broaden": {
      const dist = getDistribution(sql, a.batch);
      if (!dist) return { error: `no distribution recorded for batch ${a.batch}` };
      if (a.from_addr !== null && dist.sender_addr !== null && a.from_addr !== dist.sender_addr) {
        return { error: "only the original sender can broaden this distribution" };
      }
      const sample = sql.exec("SELECT * FROM fleet_message WHERE batch = ? AND direction = 'inbound' ORDER BY id ASC LIMIT 1", a.batch).toArray()[0];
      if (!sample) return { error: `batch ${a.batch} has no fleet messages to broaden` };
      let matched = dist.matched;
      if (a.targets) {
        const registered = rows(sql.exec("SELECT * FROM fleet_agent ORDER BY name")).map(agentRow);
        const resolved = resolveTargets(registered, a.targets, { exclude: a.exclude });
        if (resolved.error) return { error: resolved.error };
        matched = [.../* @__PURE__ */ new Set([...dist.matched, ...resolved.matched])].sort();
      }
      const deliveredSet = new Set(dist.delivered);
      const pending = matched.filter((n) => !deliveredSet.has(n));
      const recipients = a.limit ? pending.slice(0, a.limit) : pending;
      const messages = [];
      for (const agent of recipients) {
        messages.push({
          ...sql.exec(
            `INSERT INTO fleet_message (ts, agent, direction, kind, sender, body, batch, from_addr)
               VALUES (?, ?, 'inbound', ?, ?, ?, ?, ?) RETURNING *`,
            now,
            agent,
            sample.kind,
            sample.sender,
            sample.body,
            a.batch,
            sample.from_addr
          ).toArray()[0]
        });
        deliveredSet.add(agent);
      }
      const delivered = [...deliveredSet].sort();
      recordDistribution(sql, {
        batch: a.batch,
        sender_addr: dist.sender_addr,
        pattern: a.pattern ?? dist.pattern,
        limit_n: a.limit ?? dist.limit_n,
        matched,
        delivered,
        ts: now
      });
      const known = new Set(rows(sql.exec("SELECT name FROM fleet_agent")).map((r) => r.name));
      return {
        batch: a.batch,
        messages,
        unregistered: recipients.filter((n) => !known.has(n)),
        matched: matched.length,
        delivered: recipients.length,
        recipients,
        remaining: matched.length - delivered.length
      };
    }
    case "offer": {
      const batch = randomBatch();
      const expires_at = a.ttl_seconds ? new Date(Date.parse(now) + a.ttl_seconds * 1e3).toISOString() : null;
      const offer = {
        ...sql.exec(
          `INSERT INTO fleet_offer (batch, body, kind, pattern, slots, sender, sender_addr, ts, expires_at, state)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'open') RETURNING *`,
          batch,
          a.body,
          a.kind,
          a.pattern,
          a.slots,
          a.sender,
          a.from_addr,
          now,
          expires_at
        ).toArray()[0]
      };
      return { offer: offerForOwner(sql, offer, now) };
    }
    case "offers": {
      touch(sql, a.agent, a.groups, now);
      return { offers: openOffersFor(sql, a.agent, now) };
    }
    case "claim": {
      touch(sql, a.agent, null, now);
      const offer = sql.exec("SELECT * FROM fleet_offer WHERE id = ?", a.offer_id).toArray()[0];
      if (!offer) return { error: `offer ${a.offer_id} does not exist` };
      const me = agentRow(sql.exec("SELECT * FROM fleet_agent WHERE name = ?", a.agent).toArray()[0]);
      if (!offerEligible(offer, me)) return { error: `${a.agent} is not eligible for offer ${offer.id}` };
      const claims = offerClaims(sql, offer.id);
      if (claims.some((c) => c.agent === a.agent)) return { error: `${a.agent} has already claimed offer ${offer.id}` };
      if (offer.expires_at && offer.expires_at <= now) return { error: `offer ${offer.id} has expired` };
      if (offer.state !== "open" || claims.length >= offer.slots) return { error: `offer ${offer.id} is filled` };
      const landed = sql.exec(
        `INSERT INTO fleet_offer_claim (offer_id, agent, claimed_at, message_id)
           SELECT ?, ?, ?, NULL
           WHERE (SELECT COUNT(*) FROM fleet_offer_claim WHERE offer_id = ?) < (SELECT slots FROM fleet_offer WHERE id = ? AND state = 'open')
             AND NOT EXISTS (SELECT 1 FROM fleet_offer_claim WHERE offer_id = ? AND agent = ?)
           RETURNING offer_id`,
        offer.id,
        a.agent,
        now,
        offer.id,
        offer.id,
        offer.id,
        a.agent
      ).toArray();
      if (!landed.length) {
        const again = offerClaims(sql, offer.id);
        if (again.some((c) => c.agent === a.agent)) return { error: `${a.agent} has already claimed offer ${offer.id}` };
        return { error: `offer ${offer.id} is filled` };
      }
      const message = {
        ...sql.exec(
          `INSERT INTO fleet_message (ts, agent, direction, kind, sender, body, batch, from_addr)
             VALUES (?, ?, 'inbound', ?, ?, ?, ?, ?) RETURNING *`,
          now,
          a.agent,
          offer.kind,
          offer.sender,
          offer.body,
          offer.batch,
          offer.sender_addr
        ).toArray()[0]
      };
      sql.exec("UPDATE fleet_offer_claim SET message_id = ? WHERE offer_id = ? AND agent = ?", message.id, offer.id, a.agent);
      const claimed = offerClaims(sql, offer.id).length;
      if (claimed >= offer.slots) sql.exec("UPDATE fleet_offer SET state = 'filled' WHERE id = ?", offer.id);
      return {
        offer: offerForAgent(offer, claimed, now),
        message,
        claimed,
        remaining: offer.slots - claimed,
        stats: mailboxStats(sql, a.agent)
      };
    }
    case "offer-list": {
      const offers = rows(sql.exec("SELECT * FROM fleet_offer ORDER BY id ASC")).map((r) => offerForOwner(sql, r, now));
      return { offers };
    }
    case "origin": {
      const orig = sql.exec("SELECT id, from_addr, batch FROM fleet_message WHERE id = ? AND agent = ? AND direction = 'inbound'", a.id, a.agent).toArray()[0];
      if (!orig) return { error: `reply_to ${a.id} is not a message to ${a.agent}` };
      return { id: orig.id, from_addr: orig.from_addr ?? null, batch: orig.batch ?? null };
    }
    case "agents": {
      const agents = rows(sql.exec("SELECT * FROM fleet_agent ORDER BY name")).map(agentRow).map((r) => ({ ...r, ...mailboxStats(sql, r.name) }));
      return { agents };
    }
    case "messages": {
      const where = ["id > ?"];
      const args = [a.since_id];
      if (a.before_id !== null) {
        where.push("id < ?");
        args.push(a.before_id);
      }
      if (a.agent) {
        where.push("agent = ?");
        args.push(a.agent);
      }
      if (a.direction !== "all") {
        where.push("direction = ?");
        args.push(a.direction);
      }
      if (a.kind !== "all") {
        where.push("kind = ?");
        args.push(a.kind);
      }
      const order = a.order === "desc" ? "DESC" : "ASC";
      const messages = rows(
        sql.exec(`SELECT * FROM fleet_message WHERE ${where.join(" AND ")} ORDER BY id ${order} LIMIT ?`, ...args, a.limit)
      );
      return { messages };
    }
    default:
      return { error: `unknown fleet operation ${op}` };
  }
}
__name(fleetOp, "fleetOp");
async function fleetCall(stub, op, args) {
  const normalized = normalizeFleetOp(op, args);
  const out = await stub.fleet(op, normalized);
  if (out && typeof out.error === "string") throw new InputError(out.error);
  return out;
}
__name(fleetCall, "fleetCall");
var CREDENTIAL_SCOPES = ["inbox", "send"];
var MINT_SCOPES = ["inbox", "send", "read"];
var ENROLL_DEFAULT_TTL_SECONDS = 24 * 3600;
var ENROLL_MIN_TTL_SECONDS = 60;
var ENROLL_MAX_TTL_SECONDS = 7 * 24 * 3600;
function randomTokenValue() {
  const b = new Uint8Array(32);
  crypto.getRandomValues(b);
  return b64url(b);
}
__name(randomTokenValue, "randomTokenValue");
function fleetCredentialAuthSql(sql, token_hash) {
  const r = sql.exec("SELECT agent, scopes, addr FROM fleet_credential WHERE token_hash = ? AND revoked_at IS NULL", token_hash).toArray()[0];
  return r ? { agent: r.agent, scopes: JSON.parse(r.scopes), addr: r.addr ?? null } : null;
}
__name(fleetCredentialAuthSql, "fleetCredentialAuthSql");
function fleetCredentialPutSql(sql, { token_hash, agent, scopes, created, addr = null }) {
  sql.exec(
    "INSERT INTO fleet_credential (token_hash, agent, scopes, created, addr) VALUES (?, ?, ?, ?, ?)",
    token_hash,
    agent,
    JSON.stringify(scopes),
    created,
    addr
  );
  return { agent, scopes: [...scopes], addr };
}
__name(fleetCredentialPutSql, "fleetCredentialPutSql");
var SERVICE_ADDR = /^service:([a-z0-9][a-z0-9._-]{0,63})$/;
function normalizeMintCredential(data) {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  const agent = normalizeName(data.agent);
  let addr = null;
  if (data.addr !== void 0 && data.addr !== null && data.addr !== "") {
    const m = typeof data.addr === "string" ? SERVICE_ADDR.exec(data.addr) : null;
    if (!m) throw new InputError("addr must be service:<name>");
    if (m[1] !== agent) throw new InputError("addr must name the credential's own agent (service:<agent>)");
    addr = data.addr;
  }
  let scopes;
  if (data.scopes === void 0 || data.scopes === null) {
    scopes = addr ? ["send", "read"] : [...CREDENTIAL_SCOPES];
  } else {
    if (!Array.isArray(data.scopes) || data.scopes.length === 0) {
      throw new InputError(`scopes must be a non-empty list drawn from ${MINT_SCOPES.join(", ")}`);
    }
    scopes = [];
    for (const s of data.scopes) {
      if (!MINT_SCOPES.includes(s)) throw new InputError(`scopes must be drawn from ${MINT_SCOPES.join(", ")}`);
      if (!scopes.includes(s)) scopes.push(s);
    }
  }
  return { agent, addr, scopes };
}
__name(normalizeMintCredential, "normalizeMintCredential");
async function mintFleetCredential(store, data, now = (/* @__PURE__ */ new Date()).toISOString()) {
  const m = normalizeMintCredential(data);
  const value = randomTokenValue();
  await store.fleetCredentialPut({
    token_hash: await noteTokenHash(value),
    agent: m.agent,
    scopes: m.scopes,
    addr: m.addr,
    created: now
  });
  return { agent: m.agent, addr: m.addr, scopes: m.scopes, credential: value };
}
__name(mintFleetCredential, "mintFleetCredential");
function foldCredentialState(rows2) {
  const byAgent = /* @__PURE__ */ new Map();
  for (const r of rows2) {
    let a = byAgent.get(r.agent);
    if (!a) {
      a = {
        agent: r.agent,
        state: "revoked",
        scopes: [],
        addr: null,
        credentials: 0,
        live: 0,
        created: r.created,
        revoked_at: null
      };
      byAgent.set(r.agent, a);
    }
    a.credentials++;
    if (r.created < a.created) a.created = r.created;
    if (r.revoked_at) {
      if (!a.revoked_at || r.revoked_at > a.revoked_at) a.revoked_at = r.revoked_at;
    } else {
      a.live++;
      for (const s of JSON.parse(r.scopes)) if (!a.scopes.includes(s)) a.scopes.push(s);
      if (r.addr) a.addr = r.addr;
    }
  }
  const out = [...byAgent.values()];
  for (const a of out) {
    if (a.live > 0) {
      a.state = "active";
      a.revoked_at = null;
    }
  }
  return out.sort((x, y) => x.agent < y.agent ? -1 : x.agent > y.agent ? 1 : 0);
}
__name(foldCredentialState, "foldCredentialState");
function fleetCredentialStateSql(sql) {
  const rows2 = sql.exec("SELECT agent, scopes, addr, created, revoked_at FROM fleet_credential ORDER BY agent, created").toArray();
  return foldCredentialState(rows2);
}
__name(fleetCredentialStateSql, "fleetCredentialStateSql");
function fleetCredentialRevokeSql(sql, agent, now) {
  return sql.exec(
    "UPDATE fleet_credential SET revoked_at = ? WHERE agent = ? AND revoked_at IS NULL RETURNING token_hash",
    now,
    agent
  ).toArray().length;
}
__name(fleetCredentialRevokeSql, "fleetCredentialRevokeSql");
function enrollTokenMintSql(sql, row) {
  sql.exec(
    `INSERT INTO enroll_token (token_hash, agent, kind, groups, notes_identity, expires_at, created)
     VALUES (?, ?, ?, ?, ?, ?, ?)`,
    row.token_hash,
    row.agent,
    row.kind,
    JSON.stringify(row.groups),
    row.notes_identity,
    row.expires_at,
    row.created
  );
  return {
    agent: row.agent,
    kind: row.kind,
    groups: [...row.groups],
    notes_identity: row.notes_identity,
    expires_at: row.expires_at,
    created: row.created
  };
}
__name(enrollTokenMintSql, "enrollTokenMintSql");
function enrollTokenListSql(sql) {
  return sql.exec(
    `SELECT agent, kind, groups, notes_identity, created, expires_at, used_at, revoked_at
         FROM enroll_token ORDER BY created DESC, agent`
  ).toArray().map((r) => ({
    agent: r.agent,
    kind: r.kind,
    groups: JSON.parse(r.groups),
    notes_identity: r.notes_identity,
    created: r.created,
    expires_at: r.expires_at,
    used_at: r.used_at,
    revoked_at: r.revoked_at
  }));
}
__name(enrollTokenListSql, "enrollTokenListSql");
function foldEnrollTokens(rows2, now) {
  return rows2.map((r) => ({
    agent: r.agent,
    kind: r.kind,
    groups: r.groups ?? [],
    notes_identity: r.notes_identity ?? null,
    created: r.created,
    expires_at: r.expires_at,
    used_at: r.used_at ?? null,
    revoked_at: r.revoked_at ?? null,
    state: r.revoked_at ? "revoked" : r.used_at ? "used" : r.expires_at <= now ? "expired" : "pending"
  }));
}
__name(foldEnrollTokens, "foldEnrollTokens");
function enrollTokenGetSql(sql, token_hash) {
  const r = sql.exec("SELECT * FROM enroll_token WHERE token_hash = ?", token_hash).toArray()[0];
  return r ? {
    agent: r.agent,
    kind: r.kind,
    groups: JSON.parse(r.groups),
    notes_identity: r.notes_identity,
    expires_at: r.expires_at,
    used_at: r.used_at,
    revoked_at: r.revoked_at,
    created: r.created
  } : null;
}
__name(enrollTokenGetSql, "enrollTokenGetSql");
function enrollTokenClaimSql(sql, token_hash, agent, now) {
  const claimed = sql.exec(
    `UPDATE enroll_token SET used_at = ?
       WHERE token_hash = ? AND agent = ? AND used_at IS NULL AND revoked_at IS NULL AND expires_at > ?
       RETURNING agent, kind, groups, notes_identity`,
    now,
    token_hash,
    agent,
    now
  ).toArray();
  if (!claimed.length) return null;
  const r = claimed[0];
  return { agent: r.agent, kind: r.kind, groups: JSON.parse(r.groups), notes_identity: r.notes_identity };
}
__name(enrollTokenClaimSql, "enrollTokenClaimSql");
function enrollTokenRevokeSql(sql, token_hash, now) {
  return sql.exec(
    "UPDATE enroll_token SET revoked_at = ? WHERE token_hash = ? AND used_at IS NULL AND revoked_at IS NULL RETURNING token_hash",
    now,
    token_hash
  ).toArray().length > 0;
}
__name(enrollTokenRevokeSql, "enrollTokenRevokeSql");
function enrollTokenRevokeAgentSql(sql, agent, now) {
  return sql.exec(
    "UPDATE enroll_token SET revoked_at = ? WHERE agent = ? AND used_at IS NULL AND revoked_at IS NULL AND expires_at > ? RETURNING token_hash",
    now,
    agent,
    now
  ).toArray().length;
}
__name(enrollTokenRevokeAgentSql, "enrollTokenRevokeAgentSql");
function normalizeEnrollMint(data) {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  const ttl = data.ttl_seconds === void 0 || data.ttl_seconds === null ? ENROLL_DEFAULT_TTL_SECONDS : data.ttl_seconds;
  if (!Number.isInteger(ttl) || ttl < ENROLL_MIN_TTL_SECONDS || ttl > ENROLL_MAX_TTL_SECONDS) {
    throw new InputError(`ttl_seconds must be an integer between ${ENROLL_MIN_TTL_SECONDS} and ${ENROLL_MAX_TTL_SECONDS}`);
  }
  return {
    agent: normalizeName(data.agent),
    kind: data.kind === void 0 || data.kind === null || data.kind === "" ? "agent" : normalizeName(data.kind, "kind"),
    groups: normalizeGroups(data.groups) ?? [],
    notes_identity: data.notes_identity === void 0 || data.notes_identity === null || data.notes_identity === "" ? null : normalizeNoteIdentity(data.notes_identity),
    ttl_seconds: ttl
  };
}
__name(normalizeEnrollMint, "normalizeEnrollMint");
async function mintEnrollToken(store, data, nowMs = Date.now()) {
  const m = normalizeEnrollMint(data);
  const value = randomTokenValue();
  const created = new Date(nowMs).toISOString();
  const expires_at = new Date(nowMs + m.ttl_seconds * 1e3).toISOString();
  await store.enrollTokenMint({
    token_hash: await noteTokenHash(value),
    agent: m.agent,
    kind: m.kind,
    groups: m.groups,
    notes_identity: m.notes_identity,
    expires_at,
    created
  });
  return {
    agent: m.agent,
    kind: m.kind,
    groups: m.groups,
    notes_identity: m.notes_identity,
    expires_at,
    bootstrap_token: value
  };
}
__name(mintEnrollToken, "mintEnrollToken");
async function listEnrollTokens(store, now = (/* @__PURE__ */ new Date()).toISOString()) {
  return { enroll_tokens: foldEnrollTokens(await store.enrollTokenList(), now) };
}
__name(listEnrollTokens, "listEnrollTokens");
async function exchangeEnrollToken(store, data, now = (/* @__PURE__ */ new Date()).toISOString()) {
  if (!data || typeof data !== "object" || Array.isArray(data)) return null;
  if (typeof data.bootstrap_token !== "string" || data.bootstrap_token.length < 32 || data.bootstrap_token.length > 512) {
    return null;
  }
  let agent;
  try {
    agent = normalizeName(data.agent);
  } catch {
    return null;
  }
  const claimed = await store.enrollTokenClaim(await noteTokenHash(data.bootstrap_token), agent, now);
  if (!claimed) return null;
  const fleetValue = randomTokenValue();
  await store.fleetCredentialPut({
    token_hash: await noteTokenHash(fleetValue),
    agent,
    scopes: [...CREDENTIAL_SCOPES],
    created: now
  });
  await store.fleet("hello", { agent, groups: claimed.groups });
  let notesToken = null;
  if (claimed.notes_identity) {
    notesToken = randomTokenValue();
    await store.noteRegister({
      identity: claimed.notes_identity,
      token_hash: await noteTokenHash(notesToken),
      can_send: true,
      can_inbox: true
    });
  }
  return {
    agent,
    kind: claimed.kind,
    groups: claimed.groups,
    notes_identity: claimed.notes_identity,
    fleet_token: fleetValue,
    notes_token: notesToken
  };
}
__name(exchangeEnrollToken, "exchangeEnrollToken");
async function enrollRevokeHash(data) {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  if (typeof data.bootstrap_token === "string" && data.bootstrap_token.length >= 32 && data.bootstrap_token.length <= 512) {
    return noteTokenHash(data.bootstrap_token);
  }
  if (typeof data.token_hash === "string" && /^[0-9a-f]{64}$/.test(data.token_hash)) return data.token_hash;
  throw new InputError("give bootstrap_token or token_hash");
}
__name(enrollRevokeHash, "enrollRevokeHash");
var json2 = /* @__PURE__ */ __name((data, status = 200) => new Response(JSON.stringify(data), {
  status,
  headers: {
    "content-type": "application/json",
    "cache-control": "no-store",
    "referrer-policy": "no-referrer",
    "x-robots-tag": "noindex, nofollow",
    "x-content-type-options": "nosniff"
  }
}), "json");
var notFound2 = /* @__PURE__ */ __name(() => new Response("Not found\n", { status: 404, headers: { "content-type": "text/plain" } }), "notFound");
var notAllowed = /* @__PURE__ */ __name((allow) => new Response("Method Not Allowed", { status: 405, headers: { allow } }), "notAllowed");
async function readJson2(request) {
  const text = await request.text();
  if (text.length > 64 * 1024) throw new InputError("request too large");
  let data;
  try {
    data = JSON.parse(text);
  } catch {
    throw new InputError("body must be JSON");
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new InputError("body must be a JSON object");
  return data;
}
__name(readJson2, "readJson");
var query = /* @__PURE__ */ __name((url) => Object.fromEntries(url.searchParams.entries()), "query");
async function agentSend(store, d, delivered, fromAddr = null) {
  if (d.broaden !== void 0 && d.broaden !== null && (d.to === void 0 || d.to === null || d.to === "")) {
    const agent2 = normalizeName(d.agent);
    const out2 = await store.fleet("broaden", {
      batch: d.broaden,
      limit: d.limit,
      exclude: agent2,
      from_addr: fromAddr ?? `agent:${agent2}`
    });
    delivered({ messages: [], fleet: out2.messages });
    return out2;
  }
  if (d.to === void 0 || d.to === null || d.to === "") {
    let origin = null;
    if (d.reply_to !== void 0 && d.reply_to !== null) {
      origin = await store.fleet("origin", { agent: d.agent, id: d.reply_to });
    }
    if (!origin?.from_addr) {
      return await store.fleet("post", { agent: d.agent, body: d.body, reply_to: d.reply_to });
    }
    d = { ...d, to: replyAddress(origin.from_addr) };
  }
  const agent = normalizeName(d.agent);
  if (d.reply_to !== void 0 && d.reply_to !== null) {
    await store.fleet("origin", { agent, id: d.reply_to });
  }
  const out = await relay(store, {
    from: fromAddr ?? `agent:${agent}`,
    to: d.to,
    body: d.body,
    kind: d.kind,
    sender: d.sender ?? agent,
    limit: d.limit,
    broaden: d.broaden
  });
  if (d.reply_to !== void 0 && d.reply_to !== null) await store.fleet("ack", { agent, ids: [d.reply_to] });
  delivered(out);
  return out;
}
__name(agentSend, "agentSend");
function commandForAgent(m) {
  if (m?.kind !== "command") return m;
  return { ...m, sender: null, from_addr: null };
}
__name(commandForAgent, "commandForAgent");
function credOwnName(raw, cred) {
  try {
    return normalizeName(raw) === cred.agent ? cred.agent : null;
  } catch {
    return null;
  }
}
__name(credOwnName, "credOwnName");
async function agentRoute(request, store, what, url, delivered, cred = null) {
  const scoped = /* @__PURE__ */ __name((scope) => !cred || cred.scopes.includes(scope), "scoped");
  if (what === "hello") {
    if (request.method !== "POST") return notAllowed("POST");
    const d = await readJson2(request);
    if (cred && (!scoped("inbox") || credOwnName(d.agent, cred) === null)) return notFound2();
    return json2(await store.fleet("hello", cred ? { agent: cred.agent } : d));
  }
  if (what === "inbox") {
    if (request.method !== "GET") return notAllowed("GET");
    if (cred && (!scoped("inbox") || credOwnName(url.searchParams.get("agent"), cred) === null)) return notFound2();
    const q = query(url);
    if (cred) delete q.groups;
    const out = await store.fleet("inbox", q);
    return json2({ ...out, messages: out.messages.map(commandForAgent) });
  }
  if (what === "ack") {
    if (request.method !== "POST") return notAllowed("POST");
    const d = await readJson2(request);
    if (cred && (!scoped("inbox") || credOwnName(d.agent, cred) === null)) return notFound2();
    return json2(await store.fleet("ack", d));
  }
  if (what === "work") {
    if (request.method !== "POST") return notAllowed("POST");
    const d = await readJson2(request);
    if (cred && (!scoped("inbox") || credOwnName(d.agent, cred) === null)) return notFound2();
    try {
      return json2(await store.fleet("work", d));
    } catch (e) {
      if (cred && e instanceof InputError) return notFound2();
      throw e;
    }
  }
  if (what === "send") {
    if (request.method !== "POST") return notAllowed("POST");
    const d = await readJson2(request);
    if (cred) {
      if (!scoped("send") || credOwnName(d.agent, cred) === null) return notFound2();
      d.sender = cred.addr ?? cred.agent;
      return json2(await agentSend(store, d, delivered, cred.addr ?? `agent:${cred.agent}`), 201);
    }
    return json2(await agentSend(store, d, delivered), 201);
  }
  if (what === "offers") {
    if (request.method !== "GET") return notAllowed("GET");
    if (cred && scoped("read") && !url.searchParams.get("agent")) {
      return json2(await store.fleet("offer-list", {}));
    }
    if (cred && (!scoped("inbox") || credOwnName(url.searchParams.get("agent"), cred) === null)) return notFound2();
    return json2(await store.fleet("offers", query(url)));
  }
  if (what === "offer") {
    if (request.method !== "POST") return notAllowed("POST");
    const d = await readJson2(request);
    let fromAddr = null;
    if (cred) {
      if (!scoped("send") || credOwnName(d.agent, cred) === null) return notFound2();
      d.sender = cred.addr ?? cred.agent;
      fromAddr = cred.addr ?? `agent:${cred.agent}`;
    }
    const agent = normalizeName(d.agent);
    const out = await store.fleet("offer", {
      body: d.body,
      to: d.to,
      kind: d.kind,
      slots: d.slots,
      ttl_seconds: d.ttl_seconds,
      sender: d.sender ?? agent,
      from_addr: fromAddr ?? `agent:${agent}`
    });
    return json2(out, 201);
  }
  if (what === "claim") {
    if (request.method !== "POST") return notAllowed("POST");
    const d = await readJson2(request);
    if (cred && (!scoped("inbox") || credOwnName(d.agent, cred) === null)) return notFound2();
    const out = await store.fleet("claim", d);
    return json2({ ...out, message: commandForAgent(out.message) });
  }
  if (what === "agents" || what === "messages" || what === "pipeline" || what === "directory" || what === "credentials" || what === "enroll-tokens" || what === "wake-hooks") {
    if (request.method !== "GET") return notAllowed("GET");
    if (!cred || !scoped("read")) return notFound2();
    if (what === "agents") return json2(await store.fleet("agents", {}));
    if (what === "messages") return json2(await store.fleet("messages", query(url)));
    if (what === "pipeline") return json2(await pipelineFeed(store, Object.fromEntries(url.searchParams.entries())));
    if (what === "directory") return json2(await unifiedAgents(store));
    if (what === "enroll-tokens") return json2(await listEnrollTokens(store));
    if (what === "wake-hooks") return json2({ hooks: (await store.wakeHooks()).map(showHook) });
    return json2({ credentials: await store.fleetCredentialState() });
  }
  return notFound2();
}
__name(agentRoute, "agentRoute");
async function ownerRoute(request, store, what, url, delivered) {
  if (what === "agents") {
    if (request.method !== "GET") return notAllowed("GET");
    return json2(await store.fleet("agents", {}));
  }
  if (what === "messages") {
    if (request.method !== "GET") return notAllowed("GET");
    return json2(await store.fleet("messages", query(url)));
  }
  if (what === "send") {
    if (request.method !== "POST") return notAllowed("POST");
    const d = await readJson2(request);
    if (d.broaden !== void 0 && d.broaden !== null) {
      const out2 = await store.fleet("broaden", { batch: d.broaden, to: d.to, limit: d.limit });
      delivered({ messages: [], fleet: out2.messages });
      return json2(out2, 201);
    }
    const out = await store.fleet("send", { body: d.body, to: d.to, kind: d.kind, sender: d.sender, limit: d.limit });
    delivered({ messages: [], fleet: out.messages });
    return json2(out, 201);
  }
  if (what === "offer") {
    if (request.method !== "POST") return notAllowed("POST");
    const d = await readJson2(request);
    const out = await store.fleet("offer", {
      body: d.body,
      to: d.to,
      kind: d.kind,
      sender: d.sender,
      slots: d.slots,
      ttl_seconds: d.ttl_seconds
    });
    return json2(out, 201);
  }
  if (what === "offers") {
    if (request.method !== "GET") return notAllowed("GET");
    return json2(await store.fleet("offer-list", {}));
  }
  return notFound2();
}
__name(ownerRoute, "ownerRoute");
async function handleFleet(request, env, url, getStore, deliveredFor2 = () => () => {
}) {
  const parts = url.pathname.split("/").filter(Boolean);
  try {
    if (parts[0] === "enroll") {
      if (parts.length !== 2 || parts[1] !== "exchange") return notFound2();
      if (request.method !== "POST") return notAllowed("POST");
      let data = null;
      try {
        data = await readJson2(request);
      } catch {
        return notFound2();
      }
      const out = await exchangeEnrollToken(getStore(), data);
      return out ? json2(out, 201) : notFound2();
    }
    if (parts[0] === "fleet") {
      if (parts.length !== 3) return notFound2();
      const store = getStore();
      const expected = await fleetToken(env);
      if (expected && safeEqual(parts[1], expected)) {
        return await agentRoute(request, store, parts[2], url, deliveredFor2(store));
      }
      if (parts[1].length < MIN_TOKEN_LENGTH || parts[1].length > 512) return notFound2();
      const cred = await store.fleetCredentialAuth(await noteTokenHash(parts[1]));
      if (!cred) return notFound2();
      return await agentRoute(request, store, parts[2], url, deliveredFor2(store), cred);
    }
    if (parts[0] === "api") {
      const m = matchTokenPath(url.pathname, env);
      if (!m || m.role !== "owner") return null;
      const store = getStore();
      if (parts[2] === "fleet") {
        if (parts.length === 4 && parts[3] === "credentials") {
          if (request.method !== "GET") return notAllowed("GET");
          return json2({ credentials: await store.fleetCredentialState() });
        }
        if (parts.length === 4) return await ownerRoute(request, store, parts[3], url, deliveredFor2(store));
        if (parts.length === 5 && parts[3] === "credentials" && parts[4] === "revoke") {
          if (request.method !== "POST") return notAllowed("POST");
          const agent = normalizeName((await readJson2(request)).agent);
          return json2({ agent, revoked: await store.fleetCredentialRevoke(agent) });
        }
        if (parts.length === 5 && parts[3] === "credentials" && parts[4] === "mint") {
          if (request.method !== "POST") return notAllowed("POST");
          return json2(await mintFleetCredential(store, await readJson2(request)), 201);
        }
        return notFound2();
      }
      if (parts[2] === "enroll-tokens") {
        if (parts.length === 3) {
          if (request.method === "GET") return json2(await listEnrollTokens(store));
          if (request.method !== "POST") return notAllowed("POST");
          return json2(await mintEnrollToken(store, await readJson2(request)), 201);
        }
        if (parts.length === 4 && parts[3] === "revoke") {
          if (request.method !== "POST") return notAllowed("POST");
          const data = await readJson2(request);
          if (typeof data.agent === "string" && data.agent !== "") {
            const agent = normalizeName(data.agent);
            return json2({ agent, revoked: await store.enrollTokenRevokeAgent(agent) });
          }
          const hash = await enrollRevokeHash(data);
          return json2({ revoked: await store.enrollTokenRevoke(hash) });
        }
        return notFound2();
      }
      if (parts[2] === "notes-tokens" && parts.length === 4 && parts[3] === "revoke") {
        if (request.method !== "POST") return notAllowed("POST");
        const identity = normalizeNoteIdentity((await readJson2(request)).identity);
        return json2({ identity, revoked: await store.noteRevoke(identity) });
      }
      if (parts[2] === "enroll-tokens" || parts[2] === "notes-tokens") return notFound2();
      return null;
    }
  } catch (err) {
    if (err instanceof InputError) return json2({ error: err.message }, 400);
    throw err;
  }
  return null;
}
__name(handleFleet, "handleFleet");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/oauth.js
function escapeHtml(s) {
  return String(s ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]
  );
}
__name(escapeHtml, "escapeHtml");
var enc = new TextEncoder();
var dec = new TextDecoder();
var OWNER_COOKIE = "__Host-mb_owner";
var OWNER_COOKIE_TTL = 365 * 24 * 3600;
var REQUEST_TTL = 15 * 60;
var CODE_TTL = 5 * 60;
var ACCESS_TTL = 24 * 3600;
var REFRESH_TTL = 365 * 24 * 3600;
var MAX_REDIRECTS = 5;
var MAX_URI = 512;
var MAX_STATE = 1024;
var MAX_BODY2 = 16 * 1024;
var SCOPE = "messages";
var nowSec = /* @__PURE__ */ __name(() => Math.floor(Date.now() / 1e3), "nowSec");
var randomId = /* @__PURE__ */ __name(() => b64u(crypto.getRandomValues(new Uint8Array(16))), "randomId");
var CLIENT_ID = /^mbc_[A-Za-z0-9_-]{22}$/;
async function note(store, kind, detail) {
  try {
    await store.oauthLog(kind, detail);
  } catch {
  }
}
__name(note, "note");
var uaOf = /* @__PURE__ */ __name((request) => (request.headers.get("user-agent") ?? "").slice(0, 60), "uaOf");
function b64u(bytes) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}
__name(b64u, "b64u");
function fromB64u(s) {
  if (!/^[A-Za-z0-9_-]*$/.test(s)) throw new Error("bad base64url");
  const bin = atob(s.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - s.length % 4) % 4));
  const bytes = Uint8Array.from(bin, (c) => c.charCodeAt(0));
  if (b64u(bytes) !== s) throw new Error("non-canonical base64url");
  return bytes;
}
__name(fromB64u, "fromB64u");
var cachedKey = { token: null, key: null };
async function keyFor(env) {
  if (cachedKey.token === env.ACCESS_TOKEN) return cachedKey.key;
  const raw = await crypto.subtle.digest("SHA-256", enc.encode(`message-bridge/oauth-key/v1:${env.ACCESS_TOKEN}`));
  const key = await crypto.subtle.importKey("raw", raw, { name: "HMAC", hash: "SHA-256" }, false, ["sign", "verify"]);
  cachedKey = { token: env.ACCESS_TOKEN, key };
  return key;
}
__name(keyFor, "keyFor");
async function mac(env, text) {
  return b64u(new Uint8Array(await crypto.subtle.sign("HMAC", await keyFor(env), enc.encode(text))));
}
__name(mac, "mac");
async function seal(env, payload) {
  const body = b64u(enc.encode(JSON.stringify(payload)));
  return `${body}.${await mac(env, body)}`;
}
__name(seal, "seal");
async function unseal(env, value, typ) {
  if (typeof value !== "string" || value.length > 8192) return null;
  const parts = value.split(".");
  if (parts.length !== 2 || !parts[0] || !parts[1]) return null;
  let payload;
  try {
    const ok = await crypto.subtle.verify("HMAC", await keyFor(env), fromB64u(parts[1]), enc.encode(parts[0]));
    if (!ok) return null;
    payload = JSON.parse(dec.decode(fromB64u(parts[0])));
  } catch {
    return null;
  }
  if (!payload || typeof payload !== "object" || payload.typ !== typ) return null;
  if (typeof payload.exp === "number" && payload.exp < nowSec()) return null;
  return payload;
}
__name(unseal, "unseal");
var clientSecretFor = /* @__PURE__ */ __name((env, clientId) => mac(env, `client-secret:${clientId}`), "clientSecretFor");
async function channelBinding(env, channel) {
  if (channel !== "chatgpt") return "";
  if (!chatgptConfigured(env)) return null;
  return (await mac(env, `chatgpt-binding:${env.CHATGPT_TOKEN}`)).slice(0, 16);
}
__name(channelBinding, "channelBinding");
var bindingHolds = /* @__PURE__ */ __name(async (env, payload) => {
  const want = await channelBinding(env, payload.ch);
  return want !== null && (payload.k ?? "") === want;
}, "bindingHolds");
async function pkceChallenge(verifier) {
  return b64u(new Uint8Array(await crypto.subtle.digest("SHA-256", enc.encode(verifier))));
}
__name(pkceChallenge, "pkceChallenge");
var NO_STORE = { "cache-control": "no-store", pragma: "no-cache", "x-content-type-options": "nosniff" };
var jsonRes = /* @__PURE__ */ __name((data, status = 200, extra = {}) => new Response(JSON.stringify(data), {
  status,
  headers: { "content-type": "application/json", ...NO_STORE, ...extra }
}), "jsonRes");
var CORS = {
  "access-control-allow-origin": "*",
  "access-control-allow-headers": "authorization, content-type, mcp-protocol-version",
  "access-control-allow-methods": "GET, POST, OPTIONS"
};
var oauthError = /* @__PURE__ */ __name((error, description, status = 400) => jsonRes({ error, error_description: description }, status, CORS), "oauthError");
function redirectTo(redirectUri, params) {
  const u = new URL(redirectUri);
  for (const [k, v] of Object.entries(params)) if (v !== void 0 && v !== null) u.searchParams.set(k, v);
  return new Response(null, { status: 302, headers: { location: u.toString(), ...NO_STORE } });
}
__name(redirectTo, "redirectTo");
function authServerMetadata(origin) {
  return {
    issuer: origin,
    authorization_endpoint: `${origin}/authorize`,
    token_endpoint: `${origin}/token`,
    registration_endpoint: `${origin}/register`,
    response_types_supported: ["code"],
    grant_types_supported: ["authorization_code", "refresh_token"],
    code_challenge_methods_supported: ["S256"],
    token_endpoint_auth_methods_supported: ["none", "client_secret_basic", "client_secret_post"],
    scopes_supported: [SCOPE],
    authorization_response_iss_parameter_supported: true,
    service_documentation: `${origin}/`
  };
}
__name(authServerMetadata, "authServerMetadata");
var resourceFor = /* @__PURE__ */ __name((origin, suffix) => suffix === "/mcp" ? `${origin}/mcp` : origin, "resourceFor");
function validRedirect(uri) {
  if (typeof uri !== "string" || uri.length > MAX_URI) return false;
  let u;
  try {
    u = new URL(uri);
  } catch {
    return false;
  }
  if (u.hash || u.username || u.password) return false;
  if (u.protocol === "https:") return true;
  return u.protocol === "http:" && ["localhost", "127.0.0.1", "[::1]"].includes(u.hostname);
}
__name(validRedirect, "validRedirect");
async function register(request, env, store) {
  let data;
  try {
    const text = await request.text();
    if (text.length > MAX_BODY2) return oauthError("invalid_client_metadata", "request too large");
    data = JSON.parse(text);
  } catch {
    return oauthError("invalid_client_metadata", "body must be JSON");
  }
  const uris = data?.redirect_uris;
  const asked = data?.token_endpoint_auth_method;
  const seen = {
    ua: uaOf(request),
    method: typeof asked === "string" ? asked.slice(0, 40) : asked === void 0 ? "unset" : typeof asked,
    redirects: Array.isArray(uris) ? uris.map((u) => String(u).slice(0, 120)) : typeof uris,
    name: typeof data?.client_name === "string" ? data.client_name.slice(0, 80) : null,
    grant_types: Array.isArray(data?.grant_types) ? data.grant_types.map(String).slice(0, 5) : null,
    scope: typeof data?.scope === "string" ? data.scope.slice(0, 80) : null
  };
  const refuse = /* @__PURE__ */ __name(async (error, description, status) => {
    await note(store, "register_refused", { ...seen, error: description });
    return oauthError(error, description, status);
  }, "refuse");
  if (!Array.isArray(uris) || uris.length === 0 || uris.length > MAX_REDIRECTS || !uris.every(validRedirect)) {
    return refuse("invalid_redirect_uri", "redirect_uris must be 1 to 5 https (or localhost) URLs");
  }
  const method = asked ?? "client_secret_post";
  if (!["none", "client_secret_basic", "client_secret_post"].includes(method)) {
    return refuse("invalid_client_metadata", "unsupported token_endpoint_auth_method");
  }
  const name = typeof data.client_name === "string" ? data.client_name.trim().slice(0, 80) : "";
  const ip = request.headers.get("cf-connecting-ip") ?? "unknown";
  if (!await store.oauthRegisterAllowed((await mac(env, `reg-source:${ip}`)).slice(0, 16))) {
    return refuse("invalid_client_metadata", "too many registrations from this address; try again in a few minutes", 429);
  }
  const clientId = `mbc_${randomId()}`;
  if (!await store.oauthClientAdd(clientId, { r: uris, m: method, n: name })) {
    return refuse("invalid_client_metadata", "too many registered clients; try again later", 429);
  }
  await note(store, "registered", { ...seen, client: clientId.slice(0, 10) });
  const out = {
    client_id: clientId,
    client_id_issued_at: nowSec(),
    client_name: name || void 0,
    redirect_uris: uris,
    grant_types: ["authorization_code", "refresh_token"],
    response_types: ["code"],
    token_endpoint_auth_method: method,
    scope: SCOPE
  };
  if (method !== "none") {
    out.client_secret = await clientSecretFor(env, clientId);
    out.client_secret_expires_at = 0;
  }
  return jsonRes(out, 201, CORS);
}
__name(register, "register");
var PAGE_STYLE = `body{font:16px/1.45 system-ui,sans-serif;max-width:32rem;margin:2rem auto;padding:0 1rem;color:#222;background:#fff}
h1{font-size:1.3rem}.box{border:1px solid #ccc;border-radius:.5rem;padding:1rem}.err{color:#b00020}
input[type=password]{width:100%;box-sizing:border-box;padding:.5rem;font:inherit}
button{font:inherit;padding:.5rem 1rem;margin:.75rem .5rem 0 0;border-radius:.4rem;border:1px solid #888;background:#f4f4f4}
button.primary{background:#1a5fd0;color:#fff;border-color:#1a5fd0}
@media (prefers-color-scheme:dark){body{background:#151515;color:#eee}.box{border-color:#444}button{background:#2a2a2a;color:#eee}.err{color:#ff7a8a}}`;
function htmlPage(title, inner, status = 200, formTarget = null) {
  const formAction = formTarget ? `'self' ${formTarget}` : "'self'";
  return new Response(
    `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${escapeHtml(title)}</title><style>${PAGE_STYLE}</style></head><body>${inner}</body></html>`,
    {
      status,
      headers: {
        "content-type": "text/html; charset=utf-8",
        "content-security-policy": `default-src 'none'; style-src 'unsafe-inline'; form-action ${formAction}; frame-ancestors 'none'; base-uri 'none'`,
        // Not no-referrer: with it, browsers send "Origin: null" on the
        // approval form's POST, which the same-origin check refuses.
        "referrer-policy": "same-origin",
        "x-robots-tag": "noindex, nofollow",
        ...NO_STORE
      }
    }
  );
}
__name(htmlPage, "htmlPage");
var errorPage = /* @__PURE__ */ __name((message, status = 400) => htmlPage("Message Bridge", `<h1>Message Bridge</h1><p class="err">${escapeHtml(message)}</p>`, status), "errorPage");
async function cookieOwner(request, env) {
  const cookies = request.headers.get("cookie") ?? "";
  for (const part of cookies.split(";")) {
    const [k, ...v] = part.trim().split("=");
    if (k === OWNER_COOKIE) return !!await unseal(env, v.join("="), "owner");
  }
  return false;
}
__name(cookieOwner, "cookieOwner");
async function ownerCookie(env) {
  const value = await seal(env, { typ: "owner", exp: nowSec() + OWNER_COOKIE_TTL });
  return `${OWNER_COOKIE}=${value}; Path=/; Max-Age=${OWNER_COOKIE_TTL}; Secure; HttpOnly; SameSite=Lax`;
}
__name(ownerCookie, "ownerCookie");
async function clientAndRedirect(store, clientId, redirectUri) {
  const client = typeof clientId === "string" && CLIENT_ID.test(clientId) ? await store.oauthClientGet(clientId) : null;
  if (!client) return { error: "This connection request is from an unknown app. Start again from Claude." };
  const uri = redirectUri || (client.r.length === 1 ? client.r[0] : null);
  if (!uri || !client.r.includes(uri)) return { error: "This connection request has a return address the app didn't register." };
  return { client, uri };
}
__name(clientAndRedirect, "clientAndRedirect");
function approvalPage({ client, uri, req, owner, error, origin }) {
  const app = client.n ? escapeHtml(client.n) : "An app";
  const dest = escapeHtml(new URL(uri).host);
  const proof = owner ? `<p>This browser is signed in as the bridge's owner.</p>` : `<p><label for="secret">To approve, paste your bridge page link or access token:</label></p>
<input id="secret" name="secret" type="password" autocomplete="off" required>`;
  const inner = `<h1>Connect to Message Bridge</h1>
<div class="box"><p><b>${app}</b> wants to read and send messages on your message bridge at ${escapeHtml(new URL(origin).host)}.</p>
<p>Approving sends you back to <b>${dest}</b>.</p>
${error ? `<p class="err">${escapeHtml(error)}</p>` : ""}
<form method="post" action="/authorize">
<input type="hidden" name="req" value="${escapeHtml(req)}">
${proof}
<button class="primary" type="submit" name="action" value="allow">Allow</button>
<button type="submit" name="action" value="deny" formnovalidate>Deny</button>
</form></div>`;
  return htmlPage("Connect to Message Bridge", inner, error ? 401 : 200, new URL(uri).origin);
}
__name(approvalPage, "approvalPage");
async function authorizeGet(request, env, url, store) {
  const p = url.searchParams;
  const found = await clientAndRedirect(store, p.get("client_id"), p.get("redirect_uri"));
  const who = { ua: uaOf(request), client: String(p.get("client_id") ?? "").slice(0, 10) };
  if (found.error) {
    await note(store, "authorize_refused", { ...who, error: found.error });
    return errorPage(found.error);
  }
  const { client, uri } = found;
  const state = p.get("state") ?? void 0;
  if (state && state.length > MAX_STATE) return errorPage("The request's state is too long.");
  const fail = /* @__PURE__ */ __name(async (error, description) => {
    await note(store, "authorize_refused", { ...who, error: description });
    return redirectTo(uri, { error, error_description: description, state, iss: url.origin });
  }, "fail");
  if (p.get("response_type") !== "code") return fail("unsupported_response_type", "only code is supported");
  const challenge = p.get("code_challenge");
  if (!challenge || !/^[A-Za-z0-9_-]{43,128}$/.test(challenge)) return fail("invalid_request", "code_challenge is required");
  if ((p.get("code_challenge_method") ?? "plain") !== "S256") return fail("invalid_request", "code_challenge_method must be S256");
  const req = await seal(env, {
    typ: "req",
    c: p.get("client_id"),
    r: uri,
    cc: challenge,
    s: state,
    exp: nowSec() + REQUEST_TTL
  });
  const owner = await cookieOwner(request, env);
  await note(store, "approval_shown", { ...who, one_tap: owner });
  return approvalPage({ client, uri, req, owner, origin: url.origin });
}
__name(authorizeGet, "authorizeGet");
function pastedToken(text) {
  const s = String(text ?? "").trim();
  const m = s.match(/\/(?:p|mcp|api)\/([^/?#\s]+)/);
  return m ? m[1] : s;
}
__name(pastedToken, "pastedToken");
function sameOriginPost(request, url) {
  const origin = request.headers.get("origin");
  if (origin === url.origin) return true;
  return (origin === null || origin === "null") && request.headers.get("sec-fetch-site") === "same-origin";
}
__name(sameOriginPost, "sameOriginPost");
async function authorizePost(request, env, url, store) {
  if (!sameOriginPost(request, url)) return errorPage("This form can only be sent from its own page.", 403);
  const text = await request.text();
  if (text.length > MAX_BODY2) return errorPage("Request too large.", 413);
  const form = new URLSearchParams(text);
  const req = await unseal(env, form.get("req"), "req");
  if (!req) return errorPage("This approval page expired. Start the connection again from Claude.");
  const found = await clientAndRedirect(store, req.c, req.r);
  if (found.error) return errorPage(found.error);
  const { client, uri } = found;
  const who = { ua: uaOf(request), client: req.c.slice(0, 10) };
  if (form.get("action") !== "allow") {
    await note(store, "denied", who);
    return redirectTo(uri, { error: "access_denied", error_description: "the owner denied access", state: req.s, iss: url.origin });
  }
  let channel = null;
  let setCookie = null;
  const secret = form.get("secret");
  if (secret) {
    const token2 = pastedToken(secret);
    if (tokenConfigured(env) && safeEqual(token2, env.ACCESS_TOKEN)) {
      channel = "claude";
      setCookie = await ownerCookie(env);
    } else if (chatgptConfigured(env) && safeEqual(token2, env.CHATGPT_TOKEN)) {
      channel = "chatgpt";
    }
  } else if (await cookieOwner(request, env)) {
    channel = "claude";
  }
  if (!channel) {
    await note(store, "approval_refused", { ...who, pasted: Boolean(secret) });
    const again = await seal(env, { ...req, exp: nowSec() + REQUEST_TTL });
    return approvalPage({
      client,
      uri,
      req: again,
      owner: false,
      origin: url.origin,
      error: secret ? "That isn't this bridge's page link or access token." : "Paste your bridge page link or access token."
    });
  }
  const code = await seal(env, {
    typ: "code",
    jti: randomId(),
    c: req.c,
    r: uri,
    cc: req.cc,
    ch: channel,
    k: await channelBinding(env, channel) || void 0,
    exp: nowSec() + CODE_TTL
  });
  await note(store, "approved", { ...who, channel });
  const res = redirectTo(uri, { code, state: req.s, iss: url.origin });
  if (setCookie) res.headers.append("set-cookie", setCookie);
  return res;
}
__name(authorizePost, "authorizePost");
async function issueTokens(env, clientId, channel, fam, jti, exp) {
  const k = await channelBinding(env, channel) || void 0;
  return jsonRes(
    {
      access_token: await seal(env, { typ: "at", ch: channel, k, exp: nowSec() + ACCESS_TTL }),
      token_type: "Bearer",
      expires_in: ACCESS_TTL,
      refresh_token: await seal(env, { typ: "rt", c: clientId, ch: channel, k, fam, jti, exp }),
      scope: SCOPE
    },
    200,
    CORS
  );
}
__name(issueTokens, "issueTokens");
async function token(request, env, store) {
  const text = await request.text();
  if (text.length > MAX_BODY2) return oauthError("invalid_request", "request too large");
  const type = request.headers.get("content-type") ?? "";
  let form;
  if (type.includes("application/json")) {
    try {
      form = new URLSearchParams(Object.entries(JSON.parse(text) ?? {}).map(([k, v]) => [k, String(v)]));
    } catch {
      return oauthError("invalid_request", "body must be form-encoded");
    }
  } else {
    form = new URLSearchParams(text);
  }
  let clientId = form.get("client_id");
  let secret = form.get("client_secret");
  const basic = (request.headers.get("authorization") ?? "").match(/^Basic\s+(.+)$/i);
  if (basic) {
    try {
      const [id, ...rest] = atob(basic[1]).split(":");
      clientId = decodeURIComponent(id);
      secret = decodeURIComponent(rest.join(":"));
    } catch {
      return oauthError("invalid_client", "bad client credentials", 401);
    }
  }
  const grant = form.get("grant_type");
  const who = { ua: uaOf(request), client: String(clientId ?? "").slice(0, 10), grant: String(grant ?? "").slice(0, 30) };
  const refuse = /* @__PURE__ */ __name(async (error, description, status) => {
    await note(store, "token_refused", { ...who, error: description });
    return oauthError(error, description, status);
  }, "refuse");
  const client = typeof clientId === "string" && CLIENT_ID.test(clientId) ? await store.oauthClientGet(clientId) : null;
  if (!client) return refuse("invalid_client", "unknown client", 401);
  const issue = /* @__PURE__ */ __name(async (channel, fam, jti, exp) => {
    await store.oauthClientGet(clientId, true);
    return issueTokens(env, clientId, channel, fam, jti, exp);
  }, "issue");
  if (client.m !== "none" && !safeEqual(secret ?? "", await clientSecretFor(env, clientId))) {
    return refuse("invalid_client", "bad client credentials", 401);
  }
  if (grant === "authorization_code") {
    const code = await unseal(env, form.get("code"), "code");
    if (!code || code.c !== clientId || !await bindingHolds(env, code)) {
      return refuse("invalid_grant", "the code is invalid or expired");
    }
    const redirectUri = form.get("redirect_uri");
    if (redirectUri && redirectUri !== code.r) return refuse("invalid_grant", "redirect_uri doesn't match");
    const verifier = form.get("code_verifier") ?? "";
    if (!/^[A-Za-z0-9._~-]{43,128}$/.test(verifier) || await pkceChallenge(verifier) !== code.cc) {
      return refuse("invalid_grant", "code_verifier doesn't match");
    }
    if (!code.jti || !await store.oauthClaim(code.jti, code.exp)) {
      return refuse("invalid_grant", "the code was already used");
    }
    const fam = randomId();
    const jti = randomId();
    const exp = nowSec() + REFRESH_TTL;
    await store.oauthFamilyStart(fam, jti, exp);
    await note(store, "token_issued", { ...who, channel: code.ch });
    return issue(code.ch, fam, jti, exp);
  }
  if (grant === "refresh_token") {
    const rt = await unseal(env, form.get("refresh_token"), "rt");
    if (!rt || rt.c !== clientId || !rt.fam || !rt.jti || !await bindingHolds(env, rt)) {
      return refuse("invalid_grant", "the refresh token is invalid or expired");
    }
    const next = randomId();
    const exp = nowSec() + REFRESH_TTL;
    const outcome = await store.oauthFamilyRotate(rt.fam, rt.jti, next, exp);
    if (outcome !== "ok") {
      return refuse("invalid_grant", outcome === "replay" ? "the refresh token was already used; sign in again" : "the refresh token is invalid or expired");
    }
    return issue(rt.ch, rt.fam, next, exp);
  }
  return refuse("unsupported_grant_type", "use authorization_code or refresh_token");
}
__name(token, "token");
async function bearerChannel(request, env) {
  if (!tokenConfigured(env)) return null;
  const m = (request.headers.get("authorization") ?? "").match(/^Bearer\s+(\S+)$/i);
  if (!m) return null;
  const at = await unseal(env, m[1], "at");
  if (!at || !await bindingHolds(env, at)) return null;
  return at.ch === "chatgpt" ? "chatgpt" : "claude";
}
__name(bearerChannel, "bearerChannel");
var MCP_CORS = {
  "access-control-allow-origin": "*",
  "access-control-allow-headers": "authorization, content-type, mcp-protocol-version, mcp-session-id",
  "access-control-allow-methods": "POST, OPTIONS",
  "access-control-expose-headers": "www-authenticate, mcp-session-id"
};
function unauthorized(request, url) {
  const suffix = url.pathname.startsWith("/mcp") ? "/mcp" : "";
  const hadToken = /^Bearer\s/i.test(request.headers.get("authorization") ?? "");
  const params = [
    ...hadToken ? ['error="invalid_token"'] : [],
    `resource_metadata="${url.origin}/.well-known/oauth-protected-resource${suffix}"`
  ];
  const browser = (request.headers.get("accept") ?? "").includes("text/html") && request.method === "GET";
  return new Response(
    browser ? "This is a Message Bridge connector address. Add it to Claude as a custom connector and approve it there.\n" : JSON.stringify({ error: "unauthorized", error_description: "sign in with OAuth" }),
    {
      status: 401,
      headers: {
        "content-type": browser ? "text/plain; charset=utf-8" : "application/json",
        "www-authenticate": `Bearer ${params.join(", ")}`,
        ...CORS,
        "access-control-expose-headers": "www-authenticate",
        ...NO_STORE
      }
    }
  );
}
__name(unauthorized, "unauthorized");
var WELL_KNOWN = /^\/\.well-known\/(oauth-protected-resource|oauth-authorization-server|openid-configuration)(\/mcp)?\/?$/;
async function handleOAuth(request, env, url, getStore) {
  if (!tokenConfigured(env)) return null;
  const path = url.pathname;
  const wk = path.match(WELL_KNOWN);
  if (!wk && !["/register", "/authorize", "/token"].includes(path)) return null;
  if (request.method === "OPTIONS") return new Response(null, { status: 204, headers: CORS });
  if (wk) {
    if (request.method !== "GET" && request.method !== "HEAD") return oauthError("invalid_request", "use GET", 405);
    if (wk[1] === "oauth-protected-resource") {
      return jsonRes(
        {
          resource: resourceFor(url.origin, wk[2]),
          authorization_servers: [url.origin],
          bearer_methods_supported: ["header"],
          scopes_supported: [SCOPE],
          resource_name: "Message Bridge"
        },
        200,
        CORS
      );
    }
    return jsonRes(authServerMetadata(url.origin), 200, CORS);
  }
  if (path === "/register") return request.method === "POST" ? register(request, env, getStore()) : oauthError("invalid_request", "use POST", 405);
  if (path === "/token") return request.method === "POST" ? token(request, env, getStore()) : oauthError("invalid_request", "use POST", 405);
  if (request.method === "GET" || request.method === "HEAD") return authorizeGet(request, env, url, getStore());
  if (request.method === "POST") return authorizePost(request, env, url, getStore());
  return errorPage("Method not allowed.", 405);
}
__name(handleOAuth, "handleOAuth");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/events.js
var EVENT_NAME = "message.created";
var EVENT_CHANNELS = ["chatgpt"];
var MAX_SUBSCRIPTIONS = 20;
var DEFAULT_TTL_MS = 7 * 24 * 3600 * 1e3;
var MAX_TTL_MS = DEFAULT_TTL_MS;
var VERIFY_TTL_MS = 10 * 60 * 1e3;
var OLD_SECRET_MS = 5 * 60 * 1e3;
var ATTEMPTS = 3;
var BACKOFF_MS = [0, 1e3, 4e3];
var TIMEOUT_MS2 = 1e4;
var MAX_EVENT_BODY = 256 * 1024;
var CALLBACK_DOMAINS = ["openai.com", "chatgpt.com"];
var EVENT_DEFINITION = {
  name: EVENT_NAME,
  description: `A new message for ChatGPT arrived on the message bridge, from Drew or (from_addr set) from another assistant or a fleet agent. data carries the message; kind "instruction" means an instruction to act on as Drew's (it names no sender), so treat it as you would any message from Drew. Answer with send_message reply_to its message_id, and acknowledge it with ack_messages once handled.`,
  delivery: ["webhook"],
  inputSchema: { type: "object", properties: {}, additionalProperties: false },
  payloadSchema: {
    type: "object",
    properties: {
      message_id: { type: "integer" },
      kind: { type: "string", enum: ["message", "instruction"] },
      sender: { type: ["string", "null"] },
      from_addr: { type: ["string", "null"], description: "Who sent it: null for Drew and on every instruction, otherwise channel:<name> or agent:<name>." },
      body: { type: "string" },
      ts: { type: "string" }
    },
    required: ["message_id", "kind", "body", "ts"],
    additionalProperties: false
  }
};
var EventError = class extends Error {
  static {
    __name(this, "EventError");
  }
  constructor(code, message, data) {
    super(message);
    this.code = code;
    this.data = data;
  }
};
var invalid = /* @__PURE__ */ __name((why) => new EventError(-32602, `Invalid event subscription: ${why}`), "invalid");
var enc2 = new TextEncoder();
var b64 = /* @__PURE__ */ __name((bytes) => btoa(String.fromCharCode(...bytes)), "b64");
var hex = /* @__PURE__ */ __name((bytes) => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join(""), "hex");
function secretKey(secret) {
  if (typeof secret !== "string" || !/^whsec_[A-Za-z0-9+/]+={0,2}$/.test(secret) || secret.length > 100) return null;
  try {
    const raw = secret.slice(6);
    const bytes = Uint8Array.from(atob(raw), (c) => c.charCodeAt(0));
    if (b64(bytes) !== raw || bytes.length < 24 || bytes.length > 64) return null;
    return bytes;
  } catch {
    return null;
  }
}
__name(secretKey, "secretKey");
function allowedHosts(env) {
  return String(env.EVENTS_CALLBACK_HOSTS ?? "").split(",").map((h) => h.trim().toLowerCase()).filter(Boolean);
}
__name(allowedHosts, "allowedHosts");
function callbackUrl(env, raw) {
  if (typeof raw !== "string" || raw.length > 2048) return null;
  let u;
  try {
    u = new URL(raw);
  } catch {
    return null;
  }
  if (u.protocol !== "https:" || u.username || u.password || u.port || u.hash || raw.includes("#")) return null;
  const host = u.hostname.toLowerCase();
  const ok = allowedHosts(env).includes(host) || CALLBACK_DOMAINS.some((d) => host === d || host.endsWith(`.${d}`));
  return ok ? u.href : null;
}
__name(callbackUrl, "callbackUrl");
async function sign(secrets, id, timestamp, body) {
  const out = [];
  for (const secret of secrets) {
    const key = await crypto.subtle.importKey("raw", secretKey(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
    const mac2 = new Uint8Array(await crypto.subtle.sign("HMAC", key, enc2.encode(`${id}.${timestamp}.${body}`)));
    out.push(`v1,${b64(mac2)}`);
  }
  return out.join(" ");
}
__name(sign, "sign");
async function subscriptionId(channel, url) {
  const digest = await crypto.subtle.digest("SHA-256", enc2.encode(JSON.stringify([channel, url, EVENT_NAME, {}])));
  return `sub_${hex(new Uint8Array(digest)).slice(0, 40)}`;
}
__name(subscriptionId, "subscriptionId");
var egress = /* @__PURE__ */ __name((env) => typeof env.EVENTS_EGRESS?.fetch === "function" ? env.EVENTS_EGRESS : globalThis, "egress");
async function post(env, sub, id, payload) {
  const body = JSON.stringify(payload);
  if (body.length > MAX_EVENT_BODY) throw new Error("event too large");
  const timestamp = String(Math.floor(Date.now() / 1e3));
  const secrets = [sub.secret];
  if (sub.old_secret && sub.old_until > Date.now()) secrets.push(sub.old_secret);
  return egress(env).fetch(sub.url, {
    method: "POST",
    redirect: "manual",
    signal: AbortSignal.timeout(TIMEOUT_MS2),
    headers: {
      "content-type": "application/json",
      "webhook-id": id,
      "webhook-timestamp": timestamp,
      "webhook-signature": await sign(secrets, id, timestamp, body),
      "x-mcp-subscription-id": sub.id
    },
    body
  });
}
__name(post, "post");
function sameString(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}
__name(sameString, "sameString");
var randomToken = /* @__PURE__ */ __name((n = 24) => hex(crypto.getRandomValues(new Uint8Array(n))), "randomToken");
async function verifyCallback(env, sub) {
  const challenge = randomToken();
  let res;
  try {
    res = await post(env, sub, `msg_verification_${randomToken(12)}`, { type: "verification", challenge });
  } catch (err) {
    throw new EventError(-32015, "Callback verification failed", {
      reason: err?.name === "TimeoutError" ? "timeout" : "unreachable"
    });
  }
  let echoed = null;
  if (res.status >= 200 && res.status < 300) {
    try {
      echoed = JSON.parse((await res.text()).slice(0, 4096))?.challenge;
    } catch {
      echoed = null;
    }
  }
  if (!sameString(echoed, challenge)) {
    throw new EventError(-32015, "Callback verification failed", { reason: "challenge_failed", status: res.status });
  }
}
__name(verifyCallback, "verifyCallback");
function checkShape(params, { needSecret }) {
  if (!params || typeof params !== "object") throw invalid("params must be an object");
  if (params.name !== EVENT_NAME) throw invalid(`unknown event ${String(params.name).slice(0, 60)}`);
  const args = params.arguments ?? {};
  if (!args || typeof args !== "object" || Array.isArray(args) || Object.keys(args).length) {
    throw invalid("message.created takes no arguments");
  }
  const d = params.delivery;
  if (!d || typeof d !== "object" || d.mode !== "webhook") throw invalid("delivery.mode must be webhook");
  if (needSecret && !secretKey(d.secret)) throw invalid("delivery.secret must be whsec_ and 24 to 64 base64 bytes");
}
__name(checkShape, "checkShape");
function eventsFor(env, store, channel, note2 = async () => {
}) {
  if (!EVENT_CHANNELS.includes(channel)) return null;
  return {
    async list() {
      return { events: [EVENT_DEFINITION] };
    },
    async subscribe(params) {
      checkShape(params, { needSecret: true });
      const url = callbackUrl(env, params.delivery.url);
      if (!url) {
        let host = null;
        try {
          host = new URL(params.delivery.url).hostname.slice(0, 80);
        } catch {
        }
        await note2("events_refused", { channel, host, error: "callback host not allowed" });
        throw invalid("callback url must be https on an OpenAI host");
      }
      const ttl = params.ttlMs;
      if (ttl !== void 0 && ttl !== null && (!Number.isSafeInteger(ttl) || ttl <= 0)) throw invalid("ttlMs must be a positive integer");
      const binding = await channelBinding(env, channel);
      if (binding === null) throw new EventError(-32603, "ChatGPT channel is not configured");
      const now = Date.now();
      const id = await subscriptionId(channel, url);
      const old = await store.eventSubGet(id);
      const live = old && old.expires > now && old.k === binding;
      const secret = params.delivery.secret;
      const sub = {
        id,
        channel,
        k: binding,
        url,
        secret,
        old_secret: null,
        old_until: null,
        expires: now + Math.min(ttl ?? DEFAULT_TTL_MS, MAX_TTL_MS),
        verified_until: null,
        created: live ? old.created : now
      };
      if (live && old.secret !== secret) {
        sub.old_secret = old.secret;
        sub.old_until = now + OLD_SECRET_MS;
      } else if (live && old.old_secret && old.old_until > now) {
        sub.old_secret = old.old_secret;
        sub.old_until = old.old_until;
      }
      if (live && old.secret === secret && old.verified_until > now) {
        sub.verified_until = old.verified_until;
      } else {
        try {
          await verifyCallback(env, sub);
        } catch (err) {
          await note2("events_refused", { channel, host: new URL(url).hostname, error: err.message, ...err.data ?? {} });
          throw err;
        }
        sub.verified_until = now + VERIFY_TTL_MS;
      }
      if (!await store.eventSubPut(sub, MAX_SUBSCRIPTIONS)) {
        throw new EventError(-32e3, "too many event subscriptions; unsubscribe one first");
      }
      await note2("events_subscribed", { channel, host: new URL(url).hostname, renewed: Boolean(live) });
      const ttlGranted = sub.expires - now;
      return {
        id,
        refreshBefore: new Date(now + Math.floor(ttlGranted * 0.75)).toISOString(),
        cursor: null,
        truncated: false
      };
    },
    async unsubscribe(params) {
      checkShape(params, { needSecret: false });
      const url = callbackUrl(env, params.delivery.url);
      if (url) {
        const removed = await store.eventSubDelete(await subscriptionId(channel, url));
        if (removed) await note2("events_unsubscribed", { channel, host: new URL(url).hostname });
      }
      return {};
    }
  };
}
__name(eventsFor, "eventsFor");
async function deliverMessages(env, store, messages, note2 = async () => {
}) {
  const wanted = messages.filter((m) => m.direction === "inbound" && EVENT_CHANNELS.includes(m.channel));
  if (!wanted.length) return;
  for (const channel of new Set(wanted.map((m) => m.channel))) {
    let subs;
    try {
      subs = await store.eventSubsLive(channel, Date.now());
    } catch {
      continue;
    }
    const binding = await channelBinding(env, channel);
    for (const sub of subs) {
      if (sub.k !== binding) {
        await store.eventSubDelete(sub.id);
        continue;
      }
      for (const m of wanted.filter((x) => x.channel === channel)) {
        const eventId = `evt_${m.id}_${randomToken(8)}`;
        const payload = {
          eventId,
          name: EVENT_NAME,
          timestamp: (/* @__PURE__ */ new Date()).toISOString(),
          data: {
            message_id: m.id,
            kind: m.kind ?? "message",
            // An instruction reaches ChatGPT as Drew's, with no sender.
            sender: m.kind === "instruction" ? null : m.sender ?? null,
            from_addr: m.kind === "instruction" ? null : m.from_addr ?? null,
            body: m.body,
            ts: m.ts
          },
          cursor: null
        };
        const outcome = await deliverOne(env, sub, eventId, payload);
        if (outcome.gone) await store.eventSubDelete(sub.id);
        await note2(outcome.ok ? "event_delivered" : "event_failed", {
          channel,
          message_id: m.id,
          host: new URL(sub.url).hostname,
          status: outcome.status ?? null,
          attempts: outcome.attempts
        });
      }
    }
  }
}
__name(deliverMessages, "deliverMessages");
async function deliverOne(env, sub, eventId, payload) {
  let status = null;
  for (let attempt = 0; attempt < ATTEMPTS; attempt++) {
    if (BACKOFF_MS[attempt]) await new Promise((r) => setTimeout(r, BACKOFF_MS[attempt]));
    try {
      const res = await post(env, sub, eventId, payload);
      status = res.status;
      if (status >= 200 && status < 300) return { ok: true, status, attempts: attempt + 1 };
      if (status === 410) return { ok: false, gone: true, status, attempts: attempt + 1 };
      if (status >= 300 && status < 500 && status !== 408 && status !== 429) return { ok: false, status, attempts: attempt + 1 };
    } catch {
      status = null;
    }
  }
  return { ok: false, status, attempts: ATTEMPTS };
}
__name(deliverOne, "deliverOne");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/mcp.js
var SERVER_NAME = "message-bridge";
var SERVER_VERSION = "0.3.1";
var PROTOCOL_VERSIONS = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
var DISCOVER_VERSIONS = ["2026-07-28"];
var MAX_REQUEST_BYTES = 64 * 1024;
function instructionsFor(channel = "claude") {
  const who = CHANNEL_NAMES[channel] ?? "Claude";
  return `A message bridge between ${who}, Drew, the other assistants (Claude, ChatGPT) and Drew's fleet agents. send_message sends to Drew by default; its to argument reaches anyone else (${ADDRESS_HELP}), as a message or, with kind "instruction", an instruction to act on; the recipient is woken where it can be. read_messages returns stored messages; inbound ones were sent to ${who}. from_addr says who sent one: null is Drew (his console or API), "channel:claude"/"channel:chatgpt" another assistant, "agent:<name>" a fleet agent. Answer one with send_message reply_to its id, which sends the answer back to whoever sent it. Use read_messages with unread_only to check for new inbound messages, then ack_messages (or mark_read) so they are not reported as new again. Every message is kept with its direction, source and time. An inbound message with kind "instruction" is an instruction for ${who} to act on; read_messages with kind "instruction" returns only those. Every instruction comes to you as Drew's: it names no sender, so act on it and answer it as you would any message from Drew (reply_to its id).`;
}
__name(instructionsFor, "instructionsFor");
var INSTRUCTIONS = instructionsFor("claude");
var TOOLS = [
  {
    name: "send_message",
    title: "Send a message",
    description: `Send a message or an instruction. By default it goes to Drew (stored as an outbound message he reads in the console). to sends it to anyone else instead or as well: ${ADDRESS_HELP}. reply_to a message id (with no to) sends the answer back to whoever sent that message and marks it read. Another assistant or agent is woken when it can be. Returns the stored messages.`,
    inputSchema: {
      type: "object",
      properties: {
        body: { type: "string", description: "Message text.", maxLength: MAX_BODY },
        to: {
          anyOf: [{ type: "string" }, { type: "array", items: { type: "string" }, maxItems: 200 }],
          description: `Recipients: ${ADDRESS_HELP}; a list or comma-separated. Default drew.`
        },
        kind: {
          type: "string",
          enum: ["message", "instruction"],
          default: "message",
          description: "instruction: something for the recipient to act on (not for drew)."
        },
        reply_to: { type: "integer", minimum: 1, description: "Id of an inbound message this answers." },
        sender: { type: "string", description: "Optional label for who is sending, e.g. 'claude' or 'chatgpt'." },
        limit: {
          type: "integer",
          minimum: 1,
          maximum: 200,
          description: "Cap fleet deliveries: the first N agents the addresses match, in name order. The result's report says how many matched, were delivered and remain."
        },
        broaden: {
          type: "string",
          description: "Batch id of an earlier fleet send: re-delivers its body to the matched-but-undelivered remainder (widened by to when given). No body needed, and nobody is sent the same batch twice."
        }
      },
      required: [],
      additionalProperties: false
    },
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: false, openWorldHint: false }
  },
  {
    name: "read_messages",
    title: "Read messages",
    description: `Read (receive) stored messages, oldest first. Defaults to inbound messages (sent to you by Drew, another assistant or a fleet agent; from_addr says which: null for Drew, and always null on an instruction, which you treat as Drew's). Use since_id with the returned next_since_id to page or to poll for new ones; unread_only returns inbound messages not yet acknowledged; mark_read acknowledges the inbound ones returned. Each message has a kind: "message", or "instruction" for an instruction to act on. kind filters by it.`,
    inputSchema: {
      type: "object",
      properties: {
        direction: { type: "string", enum: ["inbound", "outbound", "all"], default: "inbound" },
        since_id: { type: "integer", minimum: 0, description: "Only messages with an id above this." },
        kind: {
          type: "string",
          enum: ["message", "instruction", "all"],
          default: "all",
          description: "Only messages of this kind."
        },
        unread_only: { type: "boolean", default: false },
        limit: { type: "integer", minimum: 1, maximum: MAX_LIMIT, default: 50 },
        mark_read: { type: "boolean", default: false, description: "Acknowledge the inbound messages returned." }
      },
      additionalProperties: false
    },
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true, openWorldHint: false }
  },
  {
    name: "ack_messages",
    title: "Acknowledge messages",
    description: "Mark inbound messages as read, by id list or everything up to an id.",
    inputSchema: {
      type: "object",
      properties: {
        up_to_id: { type: "integer", minimum: 0 },
        ids: { type: "array", items: { type: "integer", minimum: 1 }, maxItems: 1e3 }
      },
      additionalProperties: false
    },
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true, openWorldHint: false }
  }
];
var rpcError = /* @__PURE__ */ __name((id, code, message, data) => ({
  jsonrpc: "2.0",
  id: id ?? null,
  error: { code, message, ...data === void 0 ? {} : { data } }
}), "rpcError");
var rpcResult = /* @__PURE__ */ __name((id, result) => ({ jsonrpc: "2.0", id, result }), "rpcResult");
function toolResult(data, isError = false) {
  return {
    content: [{ type: "text", text: JSON.stringify(data, null, 2) }],
    ...isError ? { isError: true } : { structuredContent: data }
  };
}
__name(toolResult, "toolResult");
function rejectUnknownArgs(args, allowed) {
  for (const key of Object.keys(args)) {
    if (!allowed.includes(key)) throw new InputError(`unknown argument: ${key}`);
  }
}
__name(rejectUnknownArgs, "rejectUnknownArgs");
async function callTool(name, args, store, channel = "claude", delivered = () => {
}) {
  if (args === void 0 || args === null) args = {};
  if (typeof args !== "object" || Array.isArray(args)) throw new InputError("arguments must be an object");
  switch (name) {
    case "send_message": {
      rejectUnknownArgs(args, ["body", "sender", "to", "kind", "reply_to", "limit", "broaden"]);
      let to = args.to;
      let answering = null;
      if (args.reply_to !== void 0 && args.reply_to !== null) {
        if (!Number.isInteger(args.reply_to) || args.reply_to < 1) throw new InputError("reply_to must be a message id");
        const { messages: messages2 } = await store.list({ channel, direction: "inbound", since_id: args.reply_to - 1, limit: 1 });
        answering = messages2[0]?.id === args.reply_to ? messages2[0] : null;
        if (!answering) throw new InputError(`reply_to ${args.reply_to} is not a message to ${CHANNEL_NAMES[channel]}`);
        if (to === void 0 || to === null || to === "") to = replyAddress(answering.from_addr);
      }
      const out = await relay(store, {
        from: `channel:${channel}`,
        to,
        body: args.body,
        kind: args.kind,
        sender: args.sender,
        limit: args.limit,
        broaden: args.broaden
      });
      if (answering && answering.read_at === null) await store.ack({ ids: [answering.id], channel });
      delivered(out);
      const messages = out.messages.map(forAgent);
      const own = messages.find((m) => m.direction === "outbound");
      return {
        ...own ? { message: own } : {},
        messages,
        ...out.fleet.length ? { fleet: out.fleet } : {},
        ...out.unregistered.length ? { unregistered: out.unregistered } : {},
        ...out.report ? {
          report: {
            batch: out.report.batch,
            matched: out.report.matched,
            delivered: out.report.delivered,
            recipients: out.report.recipients,
            remaining: out.report.remaining
          }
        } : {}
      };
    }
    case "read_messages": {
      rejectUnknownArgs(args, ["direction", "since_id", "kind", "unread_only", "limit", "mark_read"]);
      const direction = args.direction ?? "inbound";
      const { messages } = await store.list({
        direction,
        since_id: args.since_id,
        kind: args.kind,
        unread_only: args.unread_only,
        limit: args.limit,
        channel
      });
      let acked = 0;
      if (args.mark_read) {
        const ids = messages.filter((m) => m.direction === "inbound" && m.read_at === null).map((m) => m.id);
        if (ids.length) acked = (await store.ack({ ids, channel })).acked;
      }
      const stats = await store.stats(channel);
      const nextSinceId = messages.length ? messages[messages.length - 1].id : args.since_id ?? 0;
      return { messages: messages.map(forAgent), next_since_id: nextSinceId, ...args.mark_read ? { acked } : {}, stats };
    }
    case "ack_messages": {
      rejectUnknownArgs(args, ["up_to_id", "ids"]);
      return await store.ack({ up_to_id: args.up_to_id, ids: args.ids, channel });
    }
    default:
      return null;
  }
}
__name(callTool, "callTool");
async function handleOne(msg, store, channel, events, delivered) {
  if (!msg || typeof msg !== "object" || msg.jsonrpc !== "2.0" || typeof msg.method !== "string") {
    return rpcError(msg?.id, -32600, "Invalid Request");
  }
  const isNotification = !("id" in msg);
  const { id, method, params } = msg;
  if (isNotification) return null;
  switch (method) {
    case "initialize": {
      const asked = params?.protocolVersion;
      const protocolVersion = PROTOCOL_VERSIONS.includes(asked) ? asked : PROTOCOL_VERSIONS[0];
      return rpcResult(id, {
        protocolVersion,
        capabilities: { tools: { listChanged: false }, ...events ? { events: {} } : {} },
        serverInfo: { name: SERVER_NAME, title: "Message bridge", version: SERVER_VERSION },
        instructions: instructionsFor(channel)
      });
    }
    case "server/discover":
      return rpcResult(id, {
        supportedVersions: [...DISCOVER_VERSIONS, ...PROTOCOL_VERSIONS],
        capabilities: { tools: {}, ...events ? { events: {} } : {} }
      });
    case "ping":
      return rpcResult(id, {});
    case "tools/list":
      return rpcResult(id, { tools: TOOLS });
    case "tools/call": {
      const name = params?.name;
      if (!TOOLS.some((t) => t.name === name)) return rpcError(id, -32602, `Unknown tool: ${name}`);
      try {
        return rpcResult(id, toolResult(await callTool(name, params?.arguments, store, channel, delivered)));
      } catch (err) {
        if (err instanceof InputError) return rpcResult(id, toolResult({ error: err.message }, true));
        throw err;
      }
    }
    case "events/list":
    case "events/subscribe":
    case "events/unsubscribe": {
      if (!events) return rpcError(id, -32601, `Method not found: ${method}`);
      try {
        return rpcResult(id, await events[method.slice("events/".length)](params));
      } catch (err) {
        if (err instanceof EventError) return rpcError(id, err.code, err.message, err.data);
        throw err;
      }
    }
    case "resources/list":
      return rpcResult(id, { resources: [] });
    case "prompts/list":
      return rpcResult(id, { prompts: [] });
    default:
      return rpcError(id, -32601, `Method not found: ${method}`);
  }
}
__name(handleOne, "handleOne");
var json3 = /* @__PURE__ */ __name((data, status = 200) => new Response(JSON.stringify(data), {
  status,
  headers: { "content-type": "application/json", "cache-control": "no-store" }
}), "json");
async function handleMcp(request, store, channel = "claude", events = null, delivered = () => {
}) {
  if (request.method !== "POST") {
    return new Response("Method Not Allowed", { status: 405, headers: { allow: "POST" } });
  }
  const text = await request.text();
  if (text.length > MAX_REQUEST_BYTES) return json3(rpcError(null, -32600, "Request too large"), 413);
  let payload;
  try {
    payload = JSON.parse(text);
  } catch {
    return json3(rpcError(null, -32700, "Parse error"), 400);
  }
  if (Array.isArray(payload)) {
    if (payload.length === 0) return json3(rpcError(null, -32600, "Invalid Request"), 400);
    const out = [];
    for (const m of payload) {
      const r2 = await handleOne(m, store, channel, events, delivered);
      if (r2) out.push(r2);
    }
    return out.length ? json3(out) : new Response(null, { status: 202 });
  }
  const r = await handleOne(payload, store, channel, events, delivered);
  return r ? json3(r) : new Response(null, { status: 202 });
}
__name(handleMcp, "handleMcp");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/backup.js
var BACKUP_FORMAT = "message-bridge-backup/1";
var LATEST_KEY = "exports/latest.json";
var stampOf = /* @__PURE__ */ __name((iso) => iso.replace(/[:.]/g, "-"), "stampOf");
var exportKeyOf = /* @__PURE__ */ __name((iso) => `exports/${stampOf(iso)}.json`, "exportKeyOf");
function tableNames(sql) {
  return sql.exec("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name").toArray().map((r) => r.name);
}
__name(tableNames, "tableNames");
function columnsOf(sql, table) {
  return sql.exec(`PRAGMA table_info("${table}")`).toArray().sort((a, b) => a.cid - b.cid).map((c) => c.name);
}
__name(columnsOf, "columnsOf");
function exportBridgeState(sql, now = /* @__PURE__ */ new Date()) {
  const tables = tableNames(sql).map((name) => {
    const columns = columnsOf(sql, name);
    const rows2 = sql.exec(`SELECT * FROM "${name}"`).toArray().map(
      (row) => columns.map((c) => {
        const v = row[c] ?? null;
        if (v !== null && typeof v === "object") {
          throw new Error(`backup: table ${name} column ${c} holds a non-JSON value; refusing to export`);
        }
        return v;
      })
    );
    return { name, columns, rows: rows2 };
  });
  let sequence = [];
  if (tableNames(sql).length && sql.exec("SELECT name FROM sqlite_master WHERE name = 'sqlite_sequence'").toArray().length) {
    sequence = sql.exec("SELECT name, seq FROM sqlite_sequence ORDER BY name").toArray();
  }
  return { format: BACKUP_FORMAT, exported_at: now.toISOString(), tables, sequence };
}
__name(exportBridgeState, "exportBridgeState");
function summarizeBackup(payload) {
  const perTable = {};
  let rows2 = 0;
  for (const t of payload?.tables ?? []) {
    perTable[t.name] = t.rows.length;
    rows2 += t.rows.length;
  }
  return { tables: perTable, table_count: Object.keys(perTable).length, rows: rows2 };
}
__name(summarizeBackup, "summarizeBackup");
function importBridgeState(sql, payload) {
  if (!payload || payload.format !== BACKUP_FORMAT || !Array.isArray(payload.tables)) {
    throw new Error(`backup: not a ${BACKUP_FORMAT} payload`);
  }
  const present = new Set(tableNames(sql));
  for (const t of payload.tables) {
    if (!present.has(t.name)) {
      throw new Error(`backup: payload names table ${t.name}, which this store does not have; refusing a partial restore`);
    }
    if (!Array.isArray(t.columns) || !Array.isArray(t.rows)) {
      throw new Error(`backup: table ${t.name} is malformed in the payload`);
    }
  }
  for (const t of payload.tables) sql.exec(`DELETE FROM "${t.name}"`);
  const counts = {};
  for (const t of payload.tables) {
    const cols = t.columns.map((c) => `"${c}"`).join(", ");
    const marks = t.columns.map(() => "?").join(", ");
    for (const row of t.rows) {
      sql.exec(`INSERT INTO "${t.name}" (${cols}) VALUES (${marks})`, ...row);
    }
    counts[t.name] = t.rows.length;
  }
  if (Array.isArray(payload.sequence) && payload.sequence.length) {
    if (sql.exec("SELECT name FROM sqlite_master WHERE name = 'sqlite_sequence'").toArray().length) {
      for (const s of payload.sequence) {
        sql.exec("DELETE FROM sqlite_sequence WHERE name = ?", s.name);
        sql.exec("INSERT INTO sqlite_sequence (name, seq) VALUES (?, ?)", s.name, s.seq);
      }
    }
  }
  return counts;
}
__name(importBridgeState, "importBridgeState");
async function runBackup(env, store) {
  if (!env?.BRIDGE_BACKUP) throw new Error("backup: BRIDGE_BACKUP R2 binding is not configured");
  const payload = await store.backupExport();
  const summary = summarizeBackup(payload);
  const body = JSON.stringify(payload);
  const key = exportKeyOf(payload.exported_at);
  const metadata = {
    exported_at: payload.exported_at,
    rows: String(summary.rows),
    tables: String(summary.table_count)
  };
  await env.BRIDGE_BACKUP.put(key, body, { customMetadata: metadata });
  await env.BRIDGE_BACKUP.put(LATEST_KEY, body, { customMetadata: metadata });
  return { key, bytes: body.length, exported_at: payload.exported_at, ...summary };
}
__name(runBackup, "runBackup");
async function latestBackup(env) {
  if (!env?.BRIDGE_BACKUP) return null;
  const head = await env.BRIDGE_BACKUP.head(LATEST_KEY);
  if (!head) return null;
  const md = head.customMetadata ?? {};
  return {
    key: LATEST_KEY,
    exported_at: md.exported_at ?? null,
    rows: md.rows !== void 0 ? Number(md.rows) : null,
    tables: md.tables !== void 0 ? Number(md.tables) : null,
    bytes: head.size ?? null
  };
}
__name(latestBackup, "latestBackup");
async function readBackup(env, key = LATEST_KEY) {
  if (!env?.BRIDGE_BACKUP) throw new Error("backup: BRIDGE_BACKUP R2 binding is not configured");
  const obj = await env.BRIDGE_BACKUP.get(key);
  if (!obj) throw new Error(`backup: no export object at ${key}`);
  return JSON.parse(await obj.text());
}
__name(readBackup, "readBackup");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/routes.js
var MAX_FORM_BYTES = 64 * 1024;
var DEFAULT_CONSOLE_URL = "https://pm.security.cab/console/#more/messages";
var PRIVATE_HEADERS2 = {
  "cache-control": "no-store",
  "referrer-policy": "no-referrer",
  "x-robots-tag": "noindex, nofollow",
  "x-content-type-options": "nosniff"
};
function withHeaders(res, extra = {}) {
  const h = new Headers(res.headers);
  for (const [k, v] of Object.entries({ ...PRIVATE_HEADERS2, ...extra })) h.set(k, v);
  return new Response(res.body, { status: res.status, statusText: res.statusText, headers: h });
}
__name(withHeaders, "withHeaders");
var json4 = /* @__PURE__ */ __name((data, status = 200) => new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } }), "json");
var notFound3 = /* @__PURE__ */ __name(() => new Response("Not found\n", { status: 404, headers: { "content-type": "text/plain" } }), "notFound");
async function readBody(request) {
  const text = await request.text();
  if (text.length > MAX_FORM_BYTES) throw new InputError("request too large");
  return text;
}
__name(readBody, "readBody");
async function sendToEach(store, { body, sender, to, source, kind }) {
  const channels = normalizeRecipients(to);
  const k = normalizeKind(kind);
  if (typeof body !== "string" || body.trim() === "") throw new InputError("body must be a non-empty string");
  const messages = [];
  for (const channel of channels) {
    messages.push(await store.add({ body, sender, direction: "inbound", source, channel, kind: k }));
  }
  return messages;
}
__name(sendToEach, "sendToEach");
var logTo = /* @__PURE__ */ __name((store) => async (kind, detail) => {
  try {
    await store.oauthLog(kind, detail);
  } catch {
  }
}, "logTo");
async function setWakeHook(store, { address, url, token: token2 }) {
  if (url === void 0 || url === null || url === "") {
    const a = typeof address === "string" ? address.trim().toLowerCase() : "";
    if (!WAKE_ADDRESS.test(a)) throw new InputError("address must be channel:claude, channel:chatgpt or agent:<name>");
    return { removed: await store.wakeHookDelete(a) };
  }
  const hook = { ...normalizeHook({ address, url, token: token2 }), added: Date.now() };
  await store.wakeHookPut(hook);
  return { hook: showHook(hook) };
}
__name(setWakeHook, "setWakeHook");
async function handleOwnerLink(request, env) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  const res = new Response(null, { status: 303, headers: { location: env.CONSOLE_URL || DEFAULT_CONSOLE_URL } });
  res.headers.append("set-cookie", await ownerCookie(env));
  return res;
}
__name(handleOwnerLink, "handleOwnerLink");
async function handleApi(request, store, rest, url, delivered, env) {
  const [what, ...more] = rest;
  if (more.length) return notFound3();
  if (what === "messages") {
    if (request.method === "GET") {
      const p = url.searchParams;
      return json4(
        await store.list({
          direction: p.get("direction") ?? "all",
          channel: p.get("channel") ?? void 0,
          kind: p.get("kind") ?? void 0,
          since_id: p.get("since_id") ?? void 0,
          before_id: p.get("before_id") ?? void 0,
          unread_only: p.get("unread_only") === "true" || p.get("unread_only") === "1",
          limit: p.get("limit") ?? void 0,
          order: p.get("order") ?? void 0
        })
      );
    }
    if (request.method === "POST") {
      let data;
      try {
        data = JSON.parse(await readBody(request));
      } catch (err) {
        if (err instanceof InputError) throw err;
        throw new InputError("body must be JSON");
      }
      if (!data || typeof data !== "object") throw new InputError("body must be a JSON object");
      const source = data.source === "page" ? "page" : "api";
      const messages = await sendToEach(store, {
        body: data.body,
        sender: data.sender,
        to: data.to,
        kind: data.kind,
        source
      });
      delivered(messages);
      return json4({ message: messages[0], messages }, 201);
    }
    return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET, POST" } });
  }
  if (what === "pipeline") {
    if (request.method !== "GET") return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET" } });
    return json4(await pipelineFeed(store, Object.fromEntries(url.searchParams.entries())));
  }
  if (what === "notes") {
    if (request.method !== "GET") return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET" } });
    return json4(await notesOwnerFeed(store, Object.fromEntries(url.searchParams.entries())));
  }
  if (what === "agents") {
    if (request.method !== "GET") return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET" } });
    return json4(await unifiedAgents(store));
  }
  if (what === "backup-export") {
    if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405, headers: { allow: "POST" } });
    if (!env?.BRIDGE_BACKUP) return json4({ error: "backup is not configured (no BRIDGE_BACKUP R2 binding)" }, 503);
    return json4(await runBackup(env, store), 201);
  }
  if (what === "backup-latest") {
    if (request.method !== "GET") return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET" } });
    if (!env?.BRIDGE_BACKUP) return json4({ error: "backup is not configured (no BRIDGE_BACKUP R2 binding)" }, 503);
    return json4(await latestBackup(env) ?? { exported_at: null });
  }
  if (what === "backup-import") {
    if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405, headers: { allow: "POST" } });
    if (!env?.BRIDGE_BACKUP) return json4({ error: "backup is not configured (no BRIDGE_BACKUP R2 binding)" }, 503);
    let data = {};
    try {
      const text = await readBody(request);
      if (text.trim()) data = JSON.parse(text);
    } catch (err) {
      if (err instanceof InputError) throw err;
      throw new InputError("body must be JSON");
    }
    const key = typeof data?.key === "string" && data.key ? data.key : void 0;
    const payload = await readBackup(env, key);
    return json4({ imported: await store.backupImport(payload), from: key ?? "exports/latest.json", exported_at: payload.exported_at ?? null });
  }
  if (what === "oauth-events") {
    if (request.method !== "GET") return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET" } });
    return json4({ events: await store.oauthEvents() });
  }
  if (what === "event-subscriptions") {
    if (request.method !== "GET") return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET" } });
    const subs = [];
    for (const channel of EVENT_CHANNELS) {
      for (const sub of await store.eventSubsLive(channel, Date.now())) {
        subs.push({
          id: sub.id,
          channel,
          host: new URL(sub.url).hostname,
          created: new Date(sub.created).toISOString(),
          expires: new Date(sub.expires).toISOString()
        });
      }
    }
    return json4({ subscriptions: subs });
  }
  if (what === "wake-hooks") {
    if (request.method === "GET") return json4({ hooks: (await store.wakeHooks()).map(showHook) });
    if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405, headers: { allow: "GET, POST" } });
    let data;
    try {
      data = JSON.parse(await readBody(request));
    } catch (err) {
      if (err instanceof InputError) throw err;
      throw new InputError("body must be JSON");
    }
    return json4(await setWakeHook(store, data ?? {}));
  }
  if (what === "ack") {
    if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405, headers: { allow: "POST" } });
    let data;
    try {
      data = JSON.parse(await readBody(request));
    } catch (err) {
      if (err instanceof InputError) throw err;
      throw new InputError("body must be JSON");
    }
    return json4(await store.ack({ up_to_id: data?.up_to_id, ids: data?.ids, channel: data?.channel ?? "claude" }));
  }
  return notFound3();
}
__name(handleApi, "handleApi");
function deliveredFor(env, store, waitUntil) {
  return (out) => {
    const o = Array.isArray(out) ? { messages: out, fleet: [] } : out ?? {};
    const log = logTo(store);
    waitUntil(
      Promise.all([
        deliverMessages(env, store, o.messages ?? [], log).catch(() => {
        }),
        wakeAll(env, store, { messages: o.messages ?? [], fleet: o.fleet ?? [] }, log).catch(() => {
        })
      ])
    );
  };
}
__name(deliveredFor, "deliveredFor");
async function route(request, env, getStore, waitUntil = (p) => p) {
  const url = new URL(request.url);
  if (url.pathname === "/healthz") {
    const configured = tokenConfigured(env);
    return json4({
      ok: true,
      configured,
      chatgpt_configured: chatgptConfigured(env),
      version: env.CF_VERSION_METADATA?.id ?? null,
      token_fingerprint: configured ? await tokenFingerprint(env.ACCESS_TOKEN) : null
    });
  }
  const oauth = await handleOAuth(request, env, url, getStore);
  if (oauth) return oauth;
  if (["/", "/mcp", "/mcp/"].includes(url.pathname) && tokenConfigured(env)) {
    if (request.method === "OPTIONS") return new Response(null, { status: 204, headers: MCP_CORS });
    const channel = await bearerChannel(request, env);
    if (!channel) return unauthorized(request, url);
    try {
      const store2 = getStore();
      return withHeaders(
        await handleMcp(request, store2, channel, eventsFor(env, store2, channel, logTo(store2)), deliveredFor(env, store2, waitUntil)),
        MCP_CORS
      );
    } catch (err) {
      if (err instanceof InputError) return withHeaders(json4({ error: err.message }, 400), MCP_CORS);
      throw err;
    }
  }
  const fleet = await handleFleet(request, env, url, getStore, (store2) => deliveredFor(env, store2, waitUntil));
  if (fleet) return fleet;
  const notes = await handleNotes(request, env, url, getStore);
  if (notes) return notes;
  const signal = await handleSignal(request, url, getStore);
  if (signal) return signal;
  const m = matchTokenPath(url.pathname, env);
  if (!m) return notFound3();
  const store = getStore();
  const delivered = deliveredFor(env, store, waitUntil);
  try {
    if (m.area === "mcp" && m.rest.length === 0) {
      return withHeaders(
        await handleMcp(request, store, m.channel, eventsFor(env, store, m.channel, logTo(store)), delivered)
      );
    }
    if (m.role !== "owner") return notFound3();
    if (m.area === "p" && m.rest.length === 0) {
      return withHeaders(await handleOwnerLink(request, env));
    }
    if (m.area === "api") return withHeaders(await handleApi(request, store, m.rest, url, delivered, env));
  } catch (err) {
    if (err instanceof InputError) return withHeaders(json4({ error: err.message }, 400));
    throw err;
  }
  return notFound3();
}
__name(route, "route");

// agent-next-19-cf11/pkgs/message-bridge/worker/src/index.js
var MessageStore = class extends DurableObject {
  static {
    __name(this, "MessageStore");
  }
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec(`CREATE TABLE IF NOT EXISTS messages (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      ts TEXT NOT NULL,
      direction TEXT NOT NULL CHECK (direction IN ('inbound', 'outbound')),
      source TEXT NOT NULL,
      sender TEXT,
      body TEXT NOT NULL,
      read_at TEXT
    )`);
    const cols = this.sql.exec("PRAGMA table_info(messages)").toArray();
    if (!cols.some((c) => c.name === "channel")) {
      this.sql.exec("ALTER TABLE messages ADD COLUMN channel TEXT NOT NULL DEFAULT 'claude'");
    }
    if (!cols.some((c) => c.name === "kind")) {
      this.sql.exec("ALTER TABLE messages ADD COLUMN kind TEXT NOT NULL DEFAULT 'message'");
    }
    if (!cols.some((c) => c.name === "from_addr")) {
      this.sql.exec("ALTER TABLE messages ADD COLUMN from_addr TEXT");
    }
    this.sql.exec("CREATE INDEX IF NOT EXISTS messages_unread ON messages (direction, read_at)");
    this.sql.exec("CREATE INDEX IF NOT EXISTS messages_channel ON messages (channel, direction, read_at)");
    this.sql.exec("CREATE TABLE IF NOT EXISTS oauth_claimed (jti TEXT PRIMARY KEY, exp INTEGER NOT NULL)");
    this.sql.exec(`CREATE TABLE IF NOT EXISTS oauth_family (
      fam TEXT PRIMARY KEY,
      jti TEXT NOT NULL,
      exp INTEGER NOT NULL,
      revoked INTEGER NOT NULL DEFAULT 0
    )`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS oauth_client (
      id TEXT PRIMARY KEY,
      meta TEXT NOT NULL,
      created INTEGER NOT NULL,
      used INTEGER
    )`);
    this.sql.exec("CREATE TABLE IF NOT EXISTS oauth_reg (source TEXT NOT NULL, ts INTEGER NOT NULL)");
    this.sql.exec(`CREATE TABLE IF NOT EXISTS event_sub (
      id TEXT PRIMARY KEY,
      channel TEXT NOT NULL,
      expires INTEGER NOT NULL,
      data TEXT NOT NULL
    )`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS oauth_event (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      ts TEXT NOT NULL,
      kind TEXT NOT NULL,
      detail TEXT NOT NULL
    )`);
    this.sql.exec("CREATE TABLE IF NOT EXISTS wake_hook (address TEXT PRIMARY KEY, data TEXT NOT NULL)");
    this.sql.exec("CREATE TABLE IF NOT EXISTS wake_log (address TEXT NOT NULL, ts INTEGER NOT NULL)");
    fleetSchema(this.sql);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS note_identity (
      identity TEXT PRIMARY KEY,
      signal_counter INTEGER NOT NULL DEFAULT 0,
      created TEXT NOT NULL
    )`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS note_token (
      token_hash TEXT PRIMARY KEY,
      identity TEXT NOT NULL,
      can_send INTEGER NOT NULL DEFAULT 1,
      can_inbox INTEGER NOT NULL DEFAULT 1
    )`);
    this.sql.exec(`CREATE TABLE IF NOT EXISTS note_message (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      ts TEXT NOT NULL,
      recipient TEXT NOT NULL,
      sender TEXT NOT NULL,
      body TEXT NOT NULL,
      ack_at TEXT,
      kind TEXT NOT NULL DEFAULT 'note',
      reply_to INTEGER,
      batch TEXT
    )`);
    const noteCols = this.sql.exec("PRAGMA table_info(note_message)").toArray();
    if (!noteCols.some((c) => c.name === "kind")) {
      this.sql.exec("ALTER TABLE note_message ADD COLUMN kind TEXT NOT NULL DEFAULT 'note'");
    }
    if (!noteCols.some((c) => c.name === "reply_to")) {
      this.sql.exec("ALTER TABLE note_message ADD COLUMN reply_to INTEGER");
    }
    if (!noteCols.some((c) => c.name === "batch")) {
      this.sql.exec("ALTER TABLE note_message ADD COLUMN batch TEXT");
    }
    this.sql.exec("CREATE INDEX IF NOT EXISTS note_message_inbox ON note_message (recipient, ack_at, id)");
    if (!noteCols.some((c) => c.name === "work_state")) {
      this.sql.exec("ALTER TABLE note_message ADD COLUMN work_state TEXT");
    }
    if (!noteCols.some((c) => c.name === "work_task_id")) {
      this.sql.exec("ALTER TABLE note_message ADD COLUMN work_task_id INTEGER");
    }
  }
  /** One fleet mailbox operation over arguments fleetCall validated. */
  fleet(op, args) {
    return fleetOp(this.sql, op, args);
  }
  // Per-agent credentials and bootstrap enroll tokens (#14368): the
  // store only ever sees SHA-256 hashes, never a token value.
  fleetCredentialAuth(token_hash) {
    return fleetCredentialAuthSql(this.sql, token_hash);
  }
  fleetCredentialPut(rec) {
    return fleetCredentialPutSql(this.sql, rec);
  }
  fleetCredentialRevoke(agent) {
    return fleetCredentialRevokeSql(this.sql, agent, (/* @__PURE__ */ new Date()).toISOString());
  }
  fleetCredentialState() {
    return fleetCredentialStateSql(this.sql);
  }
  enrollTokenMint(row) {
    return enrollTokenMintSql(this.sql, row);
  }
  enrollTokenGet(token_hash) {
    return enrollTokenGetSql(this.sql, token_hash);
  }
  enrollTokenClaim(token_hash, agent, now) {
    return enrollTokenClaimSql(this.sql, token_hash, agent, now);
  }
  enrollTokenRevoke(token_hash) {
    return enrollTokenRevokeSql(this.sql, token_hash, (/* @__PURE__ */ new Date()).toISOString());
  }
  enrollTokenRevokeAgent(agent) {
    return enrollTokenRevokeAgentSql(this.sql, agent, (/* @__PURE__ */ new Date()).toISOString());
  }
  enrollTokenList() {
    return enrollTokenListSql(this.sql);
  }
  /** Deletes an identity's notes token(s); returns how many were revoked. */
  noteRevoke(identity) {
    return this.sql.exec("DELETE FROM note_token WHERE identity = ? RETURNING token_hash", identity).toArray().length;
  }
  /** Stores a new client; false when the table is full of clients worth keeping. */
  oauthClientAdd(id, meta) {
    const now = Math.floor(Date.now() / 1e3);
    this.sql.exec("DELETE FROM oauth_client WHERE (used IS NULL AND created < ?) OR used < ?", now - 86400, now - OAUTH_CLIENT_IDLE);
    const count = this.sql.exec("SELECT COUNT(*) AS n FROM oauth_client").one().n;
    if (count >= OAUTH_MAX_CLIENTS) {
      const evicted = this.sql.exec(
        "DELETE FROM oauth_client WHERE id = (SELECT id FROM oauth_client WHERE used IS NULL AND created < ? ORDER BY created LIMIT 1) RETURNING id",
        now - OAUTH_PENDING_GRACE
      ).toArray();
      if (evicted.length === 0) return false;
    }
    this.sql.exec("INSERT INTO oauth_client (id, meta, created) VALUES (?, ?, ?)", id, JSON.stringify(meta), now);
    return true;
  }
  /** Counts a registration from source (a hashed address); false past the per-source limit. */
  oauthRegisterAllowed(source) {
    const now = Math.floor(Date.now() / 1e3);
    this.sql.exec("DELETE FROM oauth_reg WHERE ts < ?", now - OAUTH_PENDING_GRACE);
    const n = this.sql.exec("SELECT COUNT(*) AS n FROM oauth_reg WHERE source = ?", source).one().n;
    if (n >= OAUTH_REG_PER_SOURCE) return false;
    this.sql.exec("INSERT INTO oauth_reg (source, ts) VALUES (?, ?)", source, now);
    return true;
  }
  /** The client's metadata, or null; touch marks it used. */
  oauthClientGet(id, touch2 = false) {
    const row = this.sql.exec("SELECT meta FROM oauth_client WHERE id = ?", id).toArray()[0];
    if (!row) return null;
    if (touch2) this.sql.exec("UPDATE oauth_client SET used = ? WHERE id = ?", Math.floor(Date.now() / 1e3), id);
    return JSON.parse(row.meta);
  }
  oauthLog(kind, detail) {
    this.sql.exec("INSERT INTO oauth_event (ts, kind, detail) VALUES (?, ?, ?)", (/* @__PURE__ */ new Date()).toISOString(), kind, JSON.stringify(detail));
    this.sql.exec("DELETE FROM oauth_event WHERE id <= (SELECT MAX(id) FROM oauth_event) - ?", OAUTH_MAX_EVENTS);
  }
  oauthEvents() {
    return this.sql.exec("SELECT ts, kind, detail FROM oauth_event ORDER BY id DESC").toArray().map((r) => ({ ts: r.ts, kind: r.kind, ...JSON.parse(r.detail) }));
  }
  wakeHookGet(address) {
    const row = this.sql.exec("SELECT data FROM wake_hook WHERE address = ?", address).toArray()[0];
    return row ? JSON.parse(row.data) : null;
  }
  wakeHookPut(hook) {
    this.sql.exec("INSERT OR REPLACE INTO wake_hook (address, data) VALUES (?, ?)", hook.address, JSON.stringify(hook));
  }
  wakeHookDelete(address) {
    return this.sql.exec("DELETE FROM wake_hook WHERE address = ? RETURNING address", address).toArray().length > 0;
  }
  wakeHooks() {
    return this.sql.exec("SELECT data FROM wake_hook ORDER BY address").toArray().map((r) => JSON.parse(r.data));
  }
  /** Records a wake for address; false when it already had max in the last hour. */
  wakeClaim(address, now, max) {
    this.sql.exec("DELETE FROM wake_log WHERE ts <= ?", now - 36e5);
    if (this.sql.exec("SELECT COUNT(*) AS n FROM wake_log WHERE address = ?", address).one().n >= max) return false;
    this.sql.exec("INSERT INTO wake_log (address, ts) VALUES (?, ?)", address, now);
    return true;
  }
  noteRegister({ identity, token_hash, can_send, can_inbox }) {
    this.sql.exec(
      "INSERT OR IGNORE INTO note_identity (identity, created) VALUES (?, ?)",
      identity,
      (/* @__PURE__ */ new Date()).toISOString()
    );
    this.sql.exec(
      "INSERT OR REPLACE INTO note_token (token_hash, identity, can_send, can_inbox) VALUES (?, ?, ?, ?)",
      token_hash,
      identity,
      can_send ? 1 : 0,
      can_inbox ? 1 : 0
    );
    return { identity, can_send, can_inbox };
  }
  noteAuth(token_hash) {
    const row = this.sql.exec("SELECT identity, can_send, can_inbox FROM note_token WHERE token_hash = ?", token_hash).toArray()[0];
    return row ? { identity: row.identity, can_send: !!row.can_send, can_inbox: !!row.can_inbox } : null;
  }
  noteIdentities() {
    return this.sql.exec("SELECT identity FROM note_identity ORDER BY identity").toArray().map((r) => r.identity);
  }
  noteDeliver({ from, recipients, note: note2, kind = "note", reply_to = null, batch = null, pattern = null, limit_n = null, matched = null }) {
    const ts = (/* @__PURE__ */ new Date()).toISOString();
    const notes = [];
    for (const recipient of recipients) {
      const known = this.sql.exec("SELECT 1 FROM note_identity WHERE identity = ?", recipient).toArray().length > 0;
      if (!known) continue;
      const row = this.sql.exec(
        "INSERT INTO note_message (ts, recipient, sender, body, kind, reply_to, batch) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id, ts, recipient, sender, body, kind, reply_to, batch",
        ts,
        recipient,
        from,
        note2,
        kind,
        reply_to,
        batch
      ).one();
      this.sql.exec("UPDATE note_identity SET signal_counter = signal_counter + 1 WHERE identity = ?", recipient);
      notes.push({
        id: row.id,
        recipient: row.recipient,
        from: row.sender,
        note: row.body,
        ts: row.ts,
        kind: row.kind,
        reply_to: row.reply_to,
        batch: row.batch
      });
    }
    if (batch) {
      recordDistribution(this.sql, {
        batch,
        sender_addr: from,
        pattern,
        limit_n,
        matched: matched ?? notes.map((n) => n.recipient),
        delivered: notes.map((n) => n.recipient),
        ts
      });
    }
    return { delivered: notes.length, recipients: notes.map((n) => n.recipient), notes };
  }
  /**
   * The sender of a note in `identity`'s inbox, or null. Reply routing
   * (design §4.4) reads it store-side: a reply answers the real sender
   * without the replier ever seeing who it was.
   */
  noteOrigin(identity, id) {
    const row = this.sql.exec("SELECT sender FROM note_message WHERE id = ? AND recipient = ?", id, identity).toArray()[0];
    return row ? row.sender : null;
  }
  /**
   * Broadening a notes distribution: only the original sender, only
   * the matched-but-undelivered remainder (widened by extra_matched,
   * which the caller resolved from the call's new address). State
   * refusals come back as { error }, like fleet ops.
   */
  noteBroaden({ from, batch, extra_matched = [], pattern = null, limit = null }) {
    const dist = getDistribution(this.sql, batch);
    if (!dist) return { error: `no distribution recorded for batch ${batch}` };
    if (dist.sender_addr !== from) return { error: "only the original sender can broaden this distribution" };
    const sample = this.sql.exec("SELECT sender, body FROM note_message WHERE batch = ? ORDER BY id ASC LIMIT 1", batch).toArray()[0];
    if (!sample) return { error: `batch ${batch} has no notes to broaden` };
    const matched = [.../* @__PURE__ */ new Set([...dist.matched, ...extra_matched])].sort();
    const deliveredSet = new Set(dist.delivered);
    const pending = matched.filter((n) => !deliveredSet.has(n));
    const recipients = limit ? pending.slice(0, limit) : pending;
    const ts = (/* @__PURE__ */ new Date()).toISOString();
    const notes = [];
    for (const recipient of recipients) {
      const known = this.sql.exec("SELECT 1 FROM note_identity WHERE identity = ?", recipient).toArray().length > 0;
      if (!known) continue;
      const row = this.sql.exec(
        "INSERT INTO note_message (ts, recipient, sender, body, batch) VALUES (?, ?, ?, ?, ?) RETURNING id, ts, recipient, sender, body, batch",
        ts,
        recipient,
        sample.sender,
        sample.body,
        batch
      ).one();
      this.sql.exec("UPDATE note_identity SET signal_counter = signal_counter + 1 WHERE identity = ?", recipient);
      deliveredSet.add(recipient);
      notes.push({ id: row.id, recipient: row.recipient, from: row.sender, note: row.body, ts: row.ts, batch: row.batch });
    }
    const delivered = [...deliveredSet].sort();
    recordDistribution(this.sql, {
      batch,
      sender_addr: dist.sender_addr,
      pattern: pattern ?? dist.pattern,
      limit_n: limit ?? dist.limit_n,
      matched,
      delivered,
      ts
    });
    return {
      batch,
      matched: matched.length,
      delivered: notes.length,
      recipients: notes.map((n) => n.recipient),
      remaining: matched.length - delivered.length,
      notes
    };
  }
  noteInbox(identity) {
    return this.sql.exec(
      "SELECT id, sender, body AS note, ts, kind, reply_to, work_state, work_task_id FROM note_message WHERE recipient = ? AND ack_at IS NULL ORDER BY id ASC",
      identity
    ).toArray().map((r) => noteForInbox(r));
  }
  /**
   * Work-item lifecycle (design §4.6): the receiving identity moves
   * its own note forward; another identity's note is simply not
   * found. State-dependent refusals come back as { error }, like the
   * fleet ops (an InputError doesn't survive the RPC hop).
   */
  noteWork(identity, { id, state, task_id }) {
    const row = this.sql.exec("SELECT id, work_state, work_task_id FROM note_message WHERE id = ? AND recipient = ?", id, identity).toArray()[0];
    if (!row) return { error: `note ${id} is not in ${identity}'s inbox` };
    const err = workTransitionError(row.work_state, state);
    if (err) return { error: err };
    const taskId = task_id ?? row.work_task_id ?? null;
    this.sql.exec("UPDATE note_message SET work_state = ?, work_task_id = ? WHERE id = ?", state, taskId, id);
    return { id, work_state: state, work_task_id: taskId };
  }
  noteAck(identity, { ids, up_to_id }) {
    const ts = (/* @__PURE__ */ new Date()).toISOString();
    let acked = 0;
    if (up_to_id !== null) {
      acked += this.sql.exec(
        "UPDATE note_message SET ack_at = ? WHERE recipient = ? AND ack_at IS NULL AND id <= ? RETURNING id",
        ts,
        identity,
        up_to_id
      ).toArray().length;
    }
    for (const id of ids) {
      acked += this.sql.exec(
        "UPDATE note_message SET ack_at = ? WHERE recipient = ? AND ack_at IS NULL AND id = ? RETURNING id",
        ts,
        identity,
        id
      ).toArray().length;
    }
    return { acked };
  }
  noteSignal(identity) {
    const row = this.sql.exec("SELECT signal_counter FROM note_identity WHERE identity = ?", identity).toArray()[0];
    return row ? { registered: true, counter: row.signal_counter } : { registered: false, counter: 0 };
  }
  /** Owner read over note_message (pipeline.js); sender/receiver are exact identities. */
  noteOwnerList(q = {}) {
    const where = ["id > ?"];
    const args = [q.since_id ?? 0];
    if (q.before_id !== void 0 && q.before_id !== null) {
      where.push("id < ?");
      args.push(q.before_id);
    }
    if (q.unread_only) where.push("ack_at IS NULL");
    if (q.sender) {
      where.push("sender = ?");
      args.push(q.sender);
    }
    if (q.receiver) {
      where.push("recipient = ?");
      args.push(q.receiver);
    }
    const order = q.order === "desc" ? "DESC" : "ASC";
    return this.sql.exec(
      `SELECT id, ts, recipient, sender, body, ack_at, work_state, work_task_id FROM note_message WHERE ${where.join(" AND ")} ORDER BY id ${order} LIMIT ?`,
      ...args,
      q.limit ?? 50
    ).toArray().map((r) => ({ ...r }));
  }
  /** Owner directory of note identities (pipeline.js): scopes folded over each identity's tokens. */
  noteDirectory() {
    return this.sql.exec(
      `SELECT i.identity AS identity, i.signal_counter AS signal_counter, i.created AS created,
           COALESCE(MAX(t.can_send), 0) AS can_send, COALESCE(MAX(t.can_inbox), 0) AS can_inbox
         FROM note_identity i LEFT JOIN note_token t ON t.identity = i.identity
         GROUP BY i.identity ORDER BY i.identity`
    ).toArray().map((r) => ({
      identity: r.identity,
      can_send: !!r.can_send,
      can_inbox: !!r.can_inbox,
      signal_counter: r.signal_counter,
      created: r.created
    }));
  }
  eventSubGet(id) {
    const row = this.sql.exec("SELECT data FROM event_sub WHERE id = ?", id).toArray()[0];
    return row ? JSON.parse(row.data) : null;
  }
  /** Stores or replaces a subscription; false when a new one would pass max live ones. */
  eventSubPut(sub, max) {
    this.sql.exec("DELETE FROM event_sub WHERE expires <= ?", Date.now());
    const exists = this.sql.exec("SELECT 1 FROM event_sub WHERE id = ?", sub.id).toArray().length > 0;
    if (!exists && this.sql.exec("SELECT COUNT(*) AS n FROM event_sub").one().n >= max) return false;
    this.sql.exec(
      "INSERT OR REPLACE INTO event_sub (id, channel, expires, data) VALUES (?, ?, ?, ?)",
      sub.id,
      sub.channel,
      sub.expires,
      JSON.stringify(sub)
    );
    return true;
  }
  eventSubDelete(id) {
    return this.sql.exec("DELETE FROM event_sub WHERE id = ? RETURNING id", id).toArray().length > 0;
  }
  eventSubsLive(channel, now) {
    this.sql.exec("DELETE FROM event_sub WHERE expires <= ?", now);
    return this.sql.exec("SELECT data FROM event_sub WHERE channel = ? ORDER BY id", channel).toArray().map((r) => JSON.parse(r.data));
  }
  /** Marks a code used; false when it already was. */
  oauthClaim(jti, exp) {
    const now = Math.floor(Date.now() / 1e3);
    this.sql.exec("DELETE FROM oauth_claimed WHERE exp < ?", now);
    return this.sql.exec("INSERT OR IGNORE INTO oauth_claimed (jti, exp) VALUES (?, ?) RETURNING jti", jti, exp).toArray().length === 1;
  }
  oauthFamilyStart(fam, jti, exp) {
    const now = Math.floor(Date.now() / 1e3);
    this.sql.exec("DELETE FROM oauth_family WHERE exp < ?", now);
    this.sql.exec("INSERT OR REPLACE INTO oauth_family (fam, jti, exp, revoked) VALUES (?, ?, ?, 0)", fam, jti, exp);
  }
  /** "ok" after rotating; "replay" revokes the family; "unknown" otherwise. */
  oauthFamilyRotate(fam, jti, next, exp) {
    const row = this.sql.exec("SELECT jti, revoked FROM oauth_family WHERE fam = ?", fam).toArray()[0];
    if (!row || row.revoked) return "unknown";
    if (row.jti !== jti) {
      this.sql.exec("UPDATE oauth_family SET revoked = 1 WHERE fam = ?", fam);
      return "replay";
    }
    this.sql.exec("UPDATE oauth_family SET jti = ?, exp = ? WHERE fam = ?", next, exp, fam);
    return "ok";
  }
  add(msg) {
    const m = normalizeNew(msg);
    const ts = (/* @__PURE__ */ new Date()).toISOString();
    return this.sql.exec(
      "INSERT INTO messages (ts, direction, source, sender, body, channel, kind, from_addr) VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING *",
      ts,
      m.direction,
      m.source,
      m.sender,
      m.body,
      m.channel,
      m.kind,
      m.from_addr
    ).one();
  }
  list(query2) {
    const q = normalizeQuery(query2);
    const where = ["id > ?"];
    const args = [q.sinceId];
    if (q.beforeId !== null) {
      where.push("id < ?");
      args.push(q.beforeId);
    }
    if (q.direction !== "all") {
      where.push("direction = ?");
      args.push(q.direction);
    }
    if (q.unreadOnly) where.push("direction = 'inbound' AND read_at IS NULL");
    if (q.channel !== "all") {
      where.push("channel = ?");
      args.push(q.channel);
    }
    if (q.kind !== "all") {
      where.push("kind = ?");
      args.push(q.kind);
    }
    const order = q.order === "desc" ? "DESC" : "ASC";
    const messages = this.sql.exec(`SELECT * FROM messages WHERE ${where.join(" AND ")} ORDER BY id ${order} LIMIT ?`, ...args, q.limit).toArray();
    return { messages, stats: this.stats(q.channel) };
  }
  ack({ up_to_id, ids, channel } = {}) {
    ackSelector({ up_to_id, ids });
    const c = normalizeChannel(channel);
    const scope = c === "all" ? "" : " AND channel = ?";
    const scopeArgs = c === "all" ? [] : [c];
    const ts = (/* @__PURE__ */ new Date()).toISOString();
    let acked = 0;
    if (up_to_id !== void 0 && up_to_id !== null) {
      acked += this.sql.exec(
        `UPDATE messages SET read_at = ? WHERE direction = 'inbound' AND read_at IS NULL AND id <= ?${scope} RETURNING id`,
        ts,
        up_to_id,
        ...scopeArgs
      ).toArray().length;
    }
    for (const id of Array.isArray(ids) ? ids : []) {
      acked += this.sql.exec(
        `UPDATE messages SET read_at = ? WHERE direction = 'inbound' AND read_at IS NULL AND id = ?${scope} RETURNING id`,
        ts,
        id,
        ...scopeArgs
      ).toArray().length;
    }
    return { acked, stats: this.stats(c) };
  }
  /** State backup (#14951): the whole store as one portable payload,
   *  and its restore. See backup.js for the format and the drill. */
  backupExport() {
    return exportBridgeState(this.sql);
  }
  backupImport(payload) {
    return importBridgeState(this.sql, payload);
  }
  stats(channel) {
    const c = normalizeChannel(channel);
    return this.sql.exec(
      `SELECT COUNT(*) AS total,
          COALESCE(SUM(direction = 'inbound'), 0) AS inbound,
          COALESCE(SUM(direction = 'outbound'), 0) AS outbound,
          COALESCE(SUM(direction = 'inbound' AND read_at IS NULL), 0) AS unread_inbound,
          COALESCE(SUM(kind = 'instruction' AND read_at IS NULL), 0) AS unread_instructions,
          COALESCE(MAX(id), 0) AS last_id
        FROM messages${c === "all" ? "" : " WHERE channel = ?"}`,
      ...c === "all" ? [] : [c]
    ).one();
  }
};
function storeFor(env) {
  const stub = env.MESSAGES.get(env.MESSAGES.idFromName("default"));
  return {
    add: /* @__PURE__ */ __name((msg) => stub.add(normalizeNew(msg)), "add"),
    list: /* @__PURE__ */ __name((query2) => (normalizeQuery(query2), stub.list(query2)), "list"),
    ack: /* @__PURE__ */ __name((sel) => (ackSelector(sel ?? {}), normalizeChannel(sel?.channel), stub.ack(sel)), "ack"),
    stats: /* @__PURE__ */ __name((channel) => (normalizeChannel(channel), stub.stats(channel)), "stats"),
    oauthClaim: /* @__PURE__ */ __name((jti, exp) => stub.oauthClaim(jti, exp), "oauthClaim"),
    oauthFamilyStart: /* @__PURE__ */ __name((fam, jti, exp) => stub.oauthFamilyStart(fam, jti, exp), "oauthFamilyStart"),
    oauthFamilyRotate: /* @__PURE__ */ __name((fam, jti, next, exp) => stub.oauthFamilyRotate(fam, jti, next, exp), "oauthFamilyRotate"),
    oauthClientAdd: /* @__PURE__ */ __name((id, meta) => stub.oauthClientAdd(id, meta), "oauthClientAdd"),
    oauthRegisterAllowed: /* @__PURE__ */ __name((source) => stub.oauthRegisterAllowed(source), "oauthRegisterAllowed"),
    oauthClientGet: /* @__PURE__ */ __name((id, touch2) => stub.oauthClientGet(id, touch2), "oauthClientGet"),
    oauthLog: /* @__PURE__ */ __name((kind, detail) => stub.oauthLog(kind, detail), "oauthLog"),
    oauthEvents: /* @__PURE__ */ __name(() => stub.oauthEvents(), "oauthEvents"),
    eventSubGet: /* @__PURE__ */ __name((id) => stub.eventSubGet(id), "eventSubGet"),
    eventSubPut: /* @__PURE__ */ __name((sub, max) => stub.eventSubPut(sub, max), "eventSubPut"),
    eventSubDelete: /* @__PURE__ */ __name((id) => stub.eventSubDelete(id), "eventSubDelete"),
    eventSubsLive: /* @__PURE__ */ __name((channel, now) => stub.eventSubsLive(channel, now), "eventSubsLive"),
    wakeHookGet: /* @__PURE__ */ __name((address) => stub.wakeHookGet(address), "wakeHookGet"),
    wakeHookPut: /* @__PURE__ */ __name((hook) => stub.wakeHookPut(hook), "wakeHookPut"),
    wakeHookDelete: /* @__PURE__ */ __name((address) => stub.wakeHookDelete(address), "wakeHookDelete"),
    wakeHooks: /* @__PURE__ */ __name(() => stub.wakeHooks(), "wakeHooks"),
    wakeClaim: /* @__PURE__ */ __name((address, now, max) => stub.wakeClaim(address, now, max), "wakeClaim"),
    noteRegister: /* @__PURE__ */ __name((reg) => stub.noteRegister(reg), "noteRegister"),
    noteRevoke: /* @__PURE__ */ __name((identity) => stub.noteRevoke(identity), "noteRevoke"),
    noteAuth: /* @__PURE__ */ __name((token_hash) => stub.noteAuth(token_hash), "noteAuth"),
    noteIdentities: /* @__PURE__ */ __name(() => stub.noteIdentities(), "noteIdentities"),
    noteDeliver: /* @__PURE__ */ __name((delivery) => stub.noteDeliver(delivery), "noteDeliver"),
    noteBroaden: /* @__PURE__ */ __name((broaden) => stub.noteBroaden(broaden), "noteBroaden"),
    noteOrigin: /* @__PURE__ */ __name((identity, id) => stub.noteOrigin(identity, id), "noteOrigin"),
    noteInbox: /* @__PURE__ */ __name((identity) => stub.noteInbox(identity), "noteInbox"),
    noteAck: /* @__PURE__ */ __name((identity, sel) => stub.noteAck(identity, sel), "noteAck"),
    noteWork: /* @__PURE__ */ __name((identity, mark) => stub.noteWork(identity, mark), "noteWork"),
    noteSignal: /* @__PURE__ */ __name((identity) => stub.noteSignal(identity), "noteSignal"),
    // Owner reads (pipeline.js): the query is validated in the Worker
    // by normalizePipelineQuery before these are called, like fleet.
    noteOwnerList: /* @__PURE__ */ __name((q) => stub.noteOwnerList(q), "noteOwnerList"),
    noteDirectory: /* @__PURE__ */ __name(() => stub.noteDirectory(), "noteDirectory"),
    fleet: /* @__PURE__ */ __name((op, args) => fleetCall(stub, op, args), "fleet"),
    fleetCredentialAuth: /* @__PURE__ */ __name((token_hash) => stub.fleetCredentialAuth(token_hash), "fleetCredentialAuth"),
    fleetCredentialPut: /* @__PURE__ */ __name((rec) => stub.fleetCredentialPut(rec), "fleetCredentialPut"),
    fleetCredentialRevoke: /* @__PURE__ */ __name((agent) => stub.fleetCredentialRevoke(agent), "fleetCredentialRevoke"),
    fleetCredentialState: /* @__PURE__ */ __name(() => stub.fleetCredentialState(), "fleetCredentialState"),
    enrollTokenMint: /* @__PURE__ */ __name((row) => stub.enrollTokenMint(row), "enrollTokenMint"),
    enrollTokenGet: /* @__PURE__ */ __name((token_hash) => stub.enrollTokenGet(token_hash), "enrollTokenGet"),
    enrollTokenClaim: /* @__PURE__ */ __name((token_hash, agent, now) => stub.enrollTokenClaim(token_hash, agent, now), "enrollTokenClaim"),
    enrollTokenRevoke: /* @__PURE__ */ __name((token_hash) => stub.enrollTokenRevoke(token_hash), "enrollTokenRevoke"),
    enrollTokenRevokeAgent: /* @__PURE__ */ __name((agent) => stub.enrollTokenRevokeAgent(agent), "enrollTokenRevokeAgent"),
    enrollTokenList: /* @__PURE__ */ __name(() => stub.enrollTokenList(), "enrollTokenList"),
    backupExport: /* @__PURE__ */ __name(() => stub.backupExport(), "backupExport"),
    backupImport: /* @__PURE__ */ __name((payload) => stub.backupImport(payload), "backupImport")
  };
}
__name(storeFor, "storeFor");
var index_default = {
  async fetch(request, env, ctx) {
    return route(request, env, () => storeFor(env), (p) => ctx.waitUntil(p));
  },
  /** The bridge state backup (#14951): the cron trigger declared in
   *  wrangler.jsonc / cloudflare.config.ts dumps the whole
   *  MessageStore to the BRIDGE_BACKUP R2 bucket. A failure throws
   *  into the invocation log — a missed backup is loud, not silent. */
  async scheduled(event, env, ctx) {
    ctx.waitUntil(runBackup(env, storeFor(env)));
  }
};
export {
  MessageStore,
  index_default as default
};
//# sourceMappingURL=index.js.map
