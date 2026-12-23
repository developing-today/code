import { SCALE_FACTORS, isPoolAchievementTainted, snapshotPoolFields } from "./sprites-25d.mjs";
import { ACHIEVEMENT_CATALOG } from "./achievements.mjs";

export const MAX_CHAT_CODEPOINTS = 180;
export const MAX_CHAT_BYTES = 2048;
export const MAX_BUBBLE_STACK = 3;
export const MAX_TRANSCRIPT = 100;
export const DEFAULT_CHAT_TTL_MS = 6200;
export const DEFAULT_STICKER_TTL_MS = 4000;
export const DEFAULT_ACHIEVEMENT_TTL_MS = 5500;

export const STICKER_CATALOG = Object.freeze({
  heart: Object.freeze({
    id: "heart",
    label: "Heart",
    glyph: "♥",
    color: "#ff7fa4",
    animation: "pulse_float",
    ttlMs: DEFAULT_STICKER_TTL_MS,
  }),
  star: Object.freeze({
    id: "star",
    label: "Star",
    glyph: "★",
    color: "#ffcf63",
    animation: "sparkle_arc",
    ttlMs: DEFAULT_STICKER_TTL_MS,
  }),
  coffee: Object.freeze({
    id: "coffee",
    label: "Coffee",
    glyph: "☕",
    color: "#e6a96c",
    animation: "steam_rise",
    ttlMs: DEFAULT_STICKER_TTL_MS,
  }),
  music: Object.freeze({
    id: "music",
    label: "Music",
    glyph: "♫",
    color: "#80f1c6",
    animation: "bounce_note",
    ttlMs: DEFAULT_STICKER_TTL_MS,
  }),
  goal: Object.freeze({
    id: "goal",
    label: "Goal",
    glyph: "⚽",
    color: "#91cfff",
    animation: "arc_burst",
    ttlMs: DEFAULT_STICKER_TTL_MS,
  }),
  cheers: Object.freeze({
    id: "cheers",
    label: "Cheers",
    glyph: "🥂",
    color: "#ffd58a",
    animation: "clink_pop",
    ttlMs: DEFAULT_STICKER_TTL_MS,
  }),
  sparkle: Object.freeze({
    id: "sparkle",
    label: "Sparkle",
    glyph: "✦",
    color: "#dbb4ff",
    animation: "twinkle_orbit",
    ttlMs: DEFAULT_STICKER_TTL_MS,
  }),
  trophy: Object.freeze({
    id: "trophy",
    label: "Trophy",
    glyph: "🏆",
    color: "#ffcc58",
    animation: "crest_rise",
    ttlMs: DEFAULT_STICKER_TTL_MS,
  }),
});

const FORBIDDEN_IDS = new Set(["__proto__", "constructor", "prototype", "toString", "valueOf"]);
const encoder = new TextEncoder();

// Rejects non-whitespace C0 (\u0000-\u0008, \u000b-\u000c, \u000e-\u001f), DEL (\u007f),
// C1 (\u0080-\u009f), all BiDi controls (\p{Bidi_Control}), and line/paragraph separators (\u2028-\u2029).
const RAW_FORBIDDEN_RE = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}]/u;
const FINAL_FORBIDDEN_RE = /[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\p{Cs}]/u;

function hasLoneSurrogate(str) {
  if (typeof str.isWellFormed === "function") return !str.isWellFormed();
  for (let i = 0; i < str.length; i++) {
    const code = str.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = str.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) i += 1;
      else return true;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      return true;
    }
  }
  return false;
}

export function validateChat(text, opts = {}) {
  const maxCodepoints = Number.isInteger(opts.maxCodepoints) && opts.maxCodepoints > 0
    ? opts.maxCodepoints
    : MAX_CHAT_CODEPOINTS;
  const maxBytes = Number.isInteger(opts.maxBytes) && opts.maxBytes > 0
    ? opts.maxBytes
    : MAX_CHAT_BYTES;

  if (typeof text !== "string") {
    return { ok: false, text: "", reason: "not_string", codepoints: 0, bytes: 0 };
  }
  if (text.length > 16384) {
    return { ok: false, text: "", reason: "raw_too_long", codepoints: 0, bytes: 0 };
  }
  if (hasLoneSurrogate(text)) {
    return { ok: false, text: "", reason: "lone_surrogate", codepoints: 0, bytes: 0 };
  }
  if (RAW_FORBIDDEN_RE.test(text)) {
    return { ok: false, text: "", reason: "forbidden_control", codepoints: 0, bytes: 0 };
  }

  const normalized = text.normalize("NFC").trim().replace(/\s+/gu, " ");
  if (!normalized) {
    return { ok: false, text: "", reason: "empty", codepoints: 0, bytes: 0 };
  }
  if (FINAL_FORBIDDEN_RE.test(normalized)) {
    return { ok: false, text: "", reason: "forbidden_control", codepoints: 0, bytes: 0 };
  }
  if (!/[^\s\p{Cf}]/u.test(normalized)) {
    return { ok: false, text: "", reason: "invisible_only", codepoints: 0, bytes: 0 };
  }

  const codepoints = Array.from(normalized).length;
  if (codepoints > maxCodepoints) {
    return { ok: false, text: "", reason: "too_many_codepoints", codepoints, bytes: 0 };
  }
  const bytes = encoder.encode(normalized).length;
  if (bytes > maxBytes) {
    return { ok: false, text: "", reason: "too_many_bytes", codepoints, bytes };
  }

  return { ok: true, text: normalized, reason: "ok", codepoints, bytes };
}

export function sanitizeChat(text, maxCodepoints = MAX_CHAT_CODEPOINTS, maxBytes = MAX_CHAT_BYTES) {
  const result = validateChat(text, { maxCodepoints, maxBytes });
  return result.ok ? result.text : "";
}

function isSafeActorId(id) {
  if (typeof id !== "string" || id.length === 0 || id.length > 96) return false;
  if (FORBIDDEN_IDS.has(id)) return false;
  if (hasLoneSurrogate(id)) return false;
  if (/[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\s]/u.test(id)) return false;
  return true;
}

function sanitizeDisplayLabel(name, fallback = "Guest") {
  const clean = sanitizeChat(typeof name === "string" ? name : "", 40, 256);
  return clean || fallback;
}

const PUBLIC_ALLOWLIST = Object.freeze([
  "id",
  "kind",
  "senderId",
  "displayName",
  "text",
  "stickerId",
  "targetId",
  "achievementId",
  "title",
  "proofId",
  "badgeGlyph",
  "badgeColor",
  "tier",
  "room",
  "createdAt",
  "expiresAt",
  "ttlMs",
  "mode",
  "label",
  "glyph",
  "color",
  "animation",
]);

const HEX_COLOR_RE = /^#(?:[0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const UNSAFE_CSS_RE = /url\(|expression\(|javascript:|<|>|;|\\|\{|\}/i;
const NUM_RE = /^(?:\d+(?:\.\d+)?|\.\d+)$/;
const SIGNED_NUM_RE = /^[+-]?(?:\d+(?:\.\d+)?|\.\d+)$/;

function parseAlphaTok(tok) {
  if (tok.endsWith("%")) {
    const raw = tok.slice(0, -1);
    if (!NUM_RE.test(raw)) return false;
    const v = Number(raw);
    return Number.isFinite(v) && v >= 0 && v <= 100;
  }
  if (!NUM_RE.test(tok)) return false;
  const v = Number(tok);
  return Number.isFinite(v) && v >= 0 && v <= 1;
}

function parseRgbTok(tok) {
  if (tok.endsWith("%")) {
    const raw = tok.slice(0, -1);
    if (!NUM_RE.test(raw)) return false;
    const v = Number(raw);
    return Number.isFinite(v) && v >= 0 && v <= 100;
  }
  if (!NUM_RE.test(tok)) return false;
  const v = Number(tok);
  return Number.isFinite(v) && v >= 0 && v <= 255;
}

function parsePercentTok(tok) {
  if (!tok.endsWith("%")) return false;
  const raw = tok.slice(0, -1);
  if (!NUM_RE.test(raw)) return false;
  const v = Number(raw);
  return Number.isFinite(v) && v >= 0 && v <= 100;
}

function parseHueTok(tok) {
  const raw = tok.toLowerCase().endsWith("deg") ? tok.slice(0, -3) : tok;
  if (!SIGNED_NUM_RE.test(raw)) return false;
  const v = Number(raw);
  return Number.isFinite(v) && Math.abs(v) <= 3600;
}

function isSafeColor(value) {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > 64) return false;
  if (FINAL_FORBIDDEN_RE.test(trimmed) || hasLoneSurrogate(trimmed) || UNSAFE_CSS_RE.test(trimmed)) return false;
  if (trimmed === "transparent") return true;
  if (HEX_COLOR_RE.test(trimmed)) return true;
  const m = /^(rgb|rgba|hsl|hsla)\(\s*([^()]+?)\s*\)$/i.exec(trimmed);
  if (!m) return false;
  const fn = m[1].toLowerCase();
  const inner = m[2].trim();
  let args;
  let alpha = null;
  if (inner.includes(",")) {
    if (inner.includes("/")) return false;
    args = inner.split(",").map(s => s.trim());
    if (args.length !== 3 && args.length !== 4) return false;
    if (args.length === 4) alpha = args[3];
  } else {
    const slashParts = inner.split("/");
    if (slashParts.length > 2) return false;
    args = slashParts[0].trim().split(/\s+/).filter(Boolean);
    if (args.length !== 3) return false;
    if (slashParts.length === 2) {
      alpha = slashParts[1].trim();
      if (!alpha) return false;
    }
  }
  if (alpha !== null && !parseAlphaTok(alpha)) return false;
  if (fn === "rgb" || fn === "rgba") {
    return parseRgbTok(args[0]) && parseRgbTok(args[1]) && parseRgbTok(args[2]);
  }
  return parseHueTok(args[0]) && parsePercentTok(args[1]) && parsePercentTok(args[2]);
}

function isSafeTokenString(val, maxLen = 128, allowEmpty = false) {
  if (typeof val !== "string") return false;
  if (!allowEmpty && val.length === 0) return false;
  if (val.length > maxLen) return false;
  if (hasLoneSurrogate(val)) return false;
  if (/[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\p{Cs}\s]/u.test(val)) return false;
  return true;
}

const ACHIEVEMENT_ID_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/;
const SIMPLE_SLUG_RE = /^[a-z0-9_-]{1,32}$/i;

export function stripPrivateFields(record) {
  if (!record || typeof record !== "object") return {};
  const out = {};
  for (const key of PUBLIC_ALLOWLIST) {
    if (!Object.hasOwn(record, key)) continue;
    const val = record[key];
    if (val === undefined) continue;
    if (key === "displayName") {
      out.displayName = sanitizeDisplayLabel(val, "Guest");
    } else if (key === "text") {
      out.text = typeof val === "string" ? sanitizeChat(val) : "";
    } else if (key === "title") {
      out.title = typeof val === "string" ? sanitizeChat(val, 64, 512) : "";
    } else if (key === "room") {
      if (typeof val === "string") {
        const cleanRoom = sanitizeChat(val, 48, 256);
        if (cleanRoom) out.room = cleanRoom;
      }
    } else if (key === "badgeColor" || key === "color") {
      if (isSafeColor(val)) out[key] = val.trim();
    } else if (key === "createdAt" || key === "expiresAt" || key === "ttlMs") {
      if (typeof val === "number" && Number.isFinite(val)) out[key] = val;
    } else if (key === "targetId") {
      if (val === null || isSafeActorId(val)) out.targetId = val;
    } else if (key === "senderId") {
      if (isSafeActorId(val)) out.senderId = val;
    } else if (key === "id" || key === "stickerId" || key === "achievementId") {
      if (isSafeTokenString(val, 128, false) && !FORBIDDEN_IDS.has(val)) out[key] = val;
    } else if (key === "proofId") {
      if (isSafeTokenString(val, 128, true)) out.proofId = val;
    } else if (key === "kind" || key === "mode" || key === "tier" || key === "animation") {
      if (typeof val === "string" && SIMPLE_SLUG_RE.test(val)) out[key] = val;
    } else if (key === "badgeGlyph" || key === "glyph" || key === "label") {
      if (typeof val === "string") {
        const clean = sanitizeChat(val, 48, 256);
        if (clean) out[key] = clean;
      }
    }
  }
  return out;
}

function createTokenBucket(nowFn, capacity, perSecond) {
  const safeCap = Number.isFinite(capacity) && capacity > 0 ? capacity : 1;
  const safeRate = Number.isFinite(perSecond) && perSecond >= 0 ? perSecond : 0;
  const state = new Map();
  return function consume(senderId) {
    const now = nowFn();
    if (!Number.isFinite(now)) return false;
    let entry = state.get(senderId);
    if (!entry) {
      entry = { count: safeCap, at: now };
      state.set(senderId, entry);
    } else {
      const effectiveNow = Math.max(entry.at, now);
      entry.count = Math.min(safeCap, entry.count + ((effectiveNow - entry.at) * safeRate) / 1000);
      entry.at = effectiveNow;
    }
    if (entry.count < 1) return false;
    entry.count -= 1;
    return true;
  };
}

function toIdSet(val) {
  if (val instanceof Set) return new Set(val);
  if (Array.isArray(val)) return new Set(val.filter(isSafeActorId));
  return new Set();
}

export function createBubbleManager(opts = {}) {
  const clockFn = typeof opts.clock === "function"
    ? opts.clock
    : typeof opts.clock?.now === "function"
      ? () => opts.clock.now()
      : () => Date.now();

  const maxStack = Number.isInteger(opts.maxStack) && opts.maxStack > 0 ? opts.maxStack : MAX_BUBBLE_STACK;
  const maxTranscript = Number.isInteger(opts.maxTranscript) && opts.maxTranscript > 0
    ? opts.maxTranscript
    : MAX_TRANSCRIPT;
  const chatTtlMs = Number.isFinite(opts.chatTtlMs) && opts.chatTtlMs > 0 ? opts.chatTtlMs : DEFAULT_CHAT_TTL_MS;
  const stickerTtlMs = Number.isFinite(opts.stickerTtlMs) && opts.stickerTtlMs > 0
    ? opts.stickerTtlMs
    : DEFAULT_STICKER_TTL_MS;
  const achievementTtlMs = Number.isFinite(opts.achievementTtlMs) && opts.achievementTtlMs > 0
    ? opts.achievementTtlMs
    : DEFAULT_ACHIEVEMENT_TTL_MS;

  const chatRateCfg = opts.chatRate || { capacity: 4, perSecond: 1 };
  const stickerRateCfg = opts.stickerRate || { capacity: 4, perSecond: 0.5 };
  const achievementRateCfg = opts.achievementRate || { capacity: 3, perSecond: 0.25 };

  const consumeChat = createTokenBucket(clockFn, chatRateCfg.capacity ?? 4, chatRateCfg.perSecond ?? 1);
  const consumeSticker = createTokenBucket(clockFn, stickerRateCfg.capacity ?? 4, stickerRateCfg.perSecond ?? 0.5);
  const consumeAchievement = createTokenBucket(
    clockFn,
    achievementRateCfg.capacity ?? 3,
    achievementRateCfg.perSecond ?? 0.25
  );

  const mutedIds = toIdSet(opts.mutedIds);
  const blockedIds = toIdSet(opts.blockedIds);
  const speakerBubbles = new Map();
  const transcript = [];
  let seq = 0;

  function prune(now = clockFn()) {
    if (!Number.isFinite(now)) return 0;
    let removed = 0;
    for (const [senderId, list] of speakerBubbles.entries()) {
      const kept = list.filter(b => b.expiresAt > now);
      removed += list.length - kept.length;
      if (kept.length === 0) speakerBubbles.delete(senderId);
      else if (kept.length !== list.length) speakerBubbles.set(senderId, kept);
    }
    return removed;
  }

  function pushSpeakerBubble(senderId, bubble) {
    let list = speakerBubbles.get(senderId);
    if (!list) {
      list = [];
      speakerBubbles.set(senderId, list);
    }
    list.push(bubble);
    while (list.length > maxStack) list.shift();
  }

  function pushTranscript(entry) {
    transcript.push(entry);
    while (transcript.length > maxTranscript) transcript.shift();
  }

  function isVisibleToViewer(entry, viewerOverrides) {
    const mutes = viewerOverrides?.mutedIds ? toIdSet(viewerOverrides.mutedIds) : mutedIds;
    const blocks = viewerOverrides?.blockedIds ? toIdSet(viewerOverrides.blockedIds) : blockedIds;
    if (blocks.has(entry.senderId) || mutes.has(entry.senderId)) return false;
    if (entry.targetId && blocks.has(entry.targetId)) return false;
    return true;
  }

  function postChat(msg) {
    if (!msg || typeof msg !== "object") {
      return { ok: false, reason: "invalid_sender" };
    }
    const senderId = msg.senderId;
    if (!isSafeActorId(senderId)) {
      return { ok: false, reason: "invalid_sender" };
    }
    const now = clockFn();
    prune(now);

    const validated = validateChat(msg.text, opts.chatValidation);
    if (!validated.ok) {
      return { ok: false, reason: "invalid_text", detail: validated.reason };
    }
    if (!consumeChat(senderId)) {
      return { ok: false, reason: "rate_limited" };
    }

    const ttlMs = Number.isFinite(msg.ttlMs) && msg.ttlMs > 0 ? msg.ttlMs : chatTtlMs;
    const bubble = Object.freeze(
      stripPrivateFields({
        id: `bbl-${++seq}`,
        kind: "chat",
        senderId,
        displayName: sanitizeDisplayLabel(msg.displayName, "Guest"),
        text: validated.text,
        room: msg.room === undefined ? "Reception" : msg.room,
        createdAt: now,
        expiresAt: now + ttlMs,
        ttlMs,
      })
    );

    pushSpeakerBubble(senderId, bubble);
    pushTranscript(bubble);
    return { ok: true, bubble, entry: bubble };
  }

  function sendSticker(msg) {
    if (!msg || typeof msg !== "object") {
      return { ok: false, reason: "invalid_sender" };
    }
    const senderId = msg.senderId;
    if (!isSafeActorId(senderId)) {
      return { ok: false, reason: "invalid_sender" };
    }
    if (typeof msg.stickerId !== "string" || !Object.hasOwn(STICKER_CATALOG, msg.stickerId)) {
      return { ok: false, reason: "unknown_sticker" };
    }

    const hasTarget = msg.targetId !== undefined && msg.targetId !== null;
    if (hasTarget) {
      if (!isSafeActorId(msg.targetId)) {
        return { ok: false, reason: "invalid_target" };
      }
      if (msg.targetId === senderId) {
        return { ok: false, reason: "self_target_not_allowed" };
      }
      const targetBlocks = toIdSet(msg.targetBlockedIds);
      const blockedByTarget = targetBlocks.has(senderId) ||
        (typeof opts.isTargetBlocked === "function" && opts.isTargetBlocked(msg.targetId, senderId));
      if (blockedByTarget) {
        return { ok: false, reason: "blocked" };
      }
    }

    const now = clockFn();
    prune(now);

    if (!consumeSticker(senderId)) {
      return { ok: false, reason: "rate_limited" };
    }

    const spec = STICKER_CATALOG[msg.stickerId];
    const ttlMs = Number.isFinite(msg.ttlMs) && msg.ttlMs > 0 ? msg.ttlMs : spec.ttlMs || stickerTtlMs;
    const bubble = Object.freeze(
      stripPrivateFields({
        id: `stk-${++seq}`,
        kind: "sticker",
        mode: hasTarget ? "targeted" : "room",
        stickerId: spec.id,
        label: spec.label,
        glyph: spec.glyph,
        color: spec.color,
        animation: spec.animation,
        senderId,
        displayName: sanitizeDisplayLabel(msg.displayName, "Guest"),
        targetId: hasTarget ? msg.targetId : null,
        text: hasTarget ? `${spec.glyph} → ${sanitizeDisplayLabel(msg.targetName, msg.targetId.slice(0, 12))}` : `${spec.glyph} ${spec.label}`,
        room: msg.room === undefined ? "Reception" : msg.room,
        createdAt: now,
        expiresAt: now + ttlMs,
        ttlMs,
      })
    );

    pushSpeakerBubble(senderId, bubble);
    pushTranscript(bubble);
    return { ok: true, bubble, entry: bubble };
  }

  function flauntAchievement(msg) {
    if (!msg || typeof msg !== "object") {
      return { ok: false, reason: "invalid_sender" };
    }
    const senderId = msg.senderId;
    if (!isSafeActorId(senderId)) {
      return { ok: false, reason: "invalid_sender" };
    }
    const snap = snapshotPoolFields(msg);
    if (
      typeof snap.achievementId !== "string" ||
      !ACHIEVEMENT_ID_RE.test(snap.achievementId) ||
      FORBIDDEN_IDS.has(snap.achievementId)
    ) {
      return { ok: false, reason: "invalid_achievement" };
    }
    if (isPoolAchievementTainted(Object.assign(Object.create(null), snap, { proofId: undefined }))) {
      return { ok: false, reason: "pool_has_no_score" };
    }
    if (Array.isArray(msg)) {
      return { ok: false, reason: isPoolAchievementTainted(snap) ? "pool_has_no_score" : "invalid_achievement" };
    }

    let proofId = "";
    if (snap.proofId !== undefined && snap.proofId !== null && snap.proofId !== "") {
      if (!isSafeTokenString(snap.proofId, 128, false)) {
        return { ok: false, reason: "invalid_proof_id" };
      }
      proofId = snap.proofId;
    }
    if (isPoolAchievementTainted(snap)) {
      return { ok: false, reason: "pool_has_no_score" };
    }

    let title;
    if (snap.title !== undefined && snap.title !== null) {
      title = typeof snap.title === "string" ? sanitizeChat(snap.title, 64, 512) : "";
      if (!title) {
        return { ok: false, reason: "invalid_achievement_title" };
      }
    } else {
      const catalogEntry = Object.hasOwn(ACHIEVEMENT_CATALOG, snap.achievementId)
        ? ACHIEVEMENT_CATALOG[snap.achievementId]
        : null;
      title = catalogEntry ? catalogEntry.title : sanitizeChat(snap.achievementId, 64, 512);
      if (!title) {
        return { ok: false, reason: "invalid_achievement_title" };
      }
    }

    const now = clockFn();
    prune(now);

    if (!consumeAchievement(senderId)) {
      return { ok: false, reason: "rate_limited" };
    }

    const ttlMs = Number.isFinite(msg.ttlMs) && msg.ttlMs > 0 ? msg.ttlMs : achievementTtlMs;
    const glyph = typeof msg.badgeGlyph === "string" ? sanitizeChat(msg.badgeGlyph, 8, 32) || "🏆" : "🏆";
    const badgeColor = isSafeColor(msg.badgeColor) ? msg.badgeColor.trim() : "#ffcc58";
    const tier = typeof msg.tier === "string" && SIMPLE_SLUG_RE.test(msg.tier) ? msg.tier : "bronze";
    const bubble = Object.freeze(
      stripPrivateFields({
        id: `ach-${++seq}`,
        kind: "achievement",
        senderId,
        displayName: sanitizeDisplayLabel(msg.displayName, "Guest"),
        achievementId: snap.achievementId,
        title,
        proofId,
        badgeGlyph: glyph,
        badgeColor,
        tier,
        text: `${glyph} ${title}`,
        room: msg.room === undefined ? "Reception" : msg.room,
        createdAt: now,
        expiresAt: now + ttlMs,
        ttlMs,
      })
    );

    pushSpeakerBubble(senderId, bubble);
    pushTranscript(bubble);
    return { ok: true, bubble, entry: bubble };
  }

  function setMuted(id, muted = true) {
    if (!isSafeActorId(id)) return false;
    if (muted) mutedIds.add(id);
    else mutedIds.delete(id);
    return true;
  }

  function setBlocked(id, blocked = true) {
    if (!isSafeActorId(id)) return false;
    if (blocked) blockedIds.add(id);
    else blockedIds.delete(id);
    return true;
  }

  function setViewerLists(lists = {}) {
    if (lists.mutedIds !== undefined) {
      mutedIds.clear();
      for (const id of toIdSet(lists.mutedIds)) mutedIds.add(id);
    }
    if (lists.blockedIds !== undefined) {
      blockedIds.clear();
      for (const id of toIdSet(lists.blockedIds)) blockedIds.add(id);
    }
  }

  function getActiveBubbles(senderId, viewerOpts = {}) {
    const now = Number.isFinite(viewerOpts.now) ? viewerOpts.now : clockFn();
    prune(now);
    const list = speakerBubbles.get(senderId) || [];
    return list.filter(b => isVisibleToViewer(b, viewerOpts));
  }

  function getAllVisibleBubbles(viewerOpts = {}) {
    const now = Number.isFinite(viewerOpts.now) ? viewerOpts.now : clockFn();
    prune(now);
    const result = [];
    for (const list of speakerBubbles.values()) {
      for (const b of list) {
        if (isVisibleToViewer(b, viewerOpts)) result.push(b);
      }
    }
    return result.sort((a, b) => a.createdAt - b.createdAt);
  }

  function getTranscript(viewerOpts = {}) {
    if (viewerOpts.includeMuted === true) return transcript.slice();
    return transcript.filter(entry => isVisibleToViewer(entry, viewerOpts));
  }

  return {
    postChat,
    sendSticker,
    flauntAchievement,
    prune,
    setMuted,
    setBlocked,
    setViewerLists,
    getActiveBubbles,
    getAllVisibleBubbles,
    getTranscript,
    getMutedIds: () => new Set(mutedIds),
    getBlockedIds: () => new Set(blockedIds),
  };
}

function finite(v, fallback = 0) {
  return typeof v === "number" && Number.isFinite(v) ? v : fallback;
}

export function drawAvatarBubbles(ctx, bubbles, anchorX, anchorY, avatarMeta = {}, opts = {}) {
  if (!ctx || !Array.isArray(bubbles) || bubbles.length === 0) return [];
  const ax = finite(anchorX, 0);
  const ay = finite(anchorY, 0);
  const tilePx = Number.isFinite(opts.tilePx) && opts.tilePx > 0 ? opts.tilePx : 32;
  const z = Math.max(0, finite(avatarMeta.z, 0));
  const scaleFactor = Object.hasOwn(SCALE_FACTORS, avatarMeta.scaleClass)
    ? SCALE_FACTORS[avatarMeta.scaleClass]
    : 1.0;

  const headTopY = ay - z * tilePx - 46 * scaleFactor;
  const layout = [];
  const ordered = bubbles.slice(-MAX_BUBBLE_STACK);

  for (let i = 0; i < ordered.length; i++) {
    const bubble = ordered[ordered.length - 1 - i];
    const text = String(bubble.text || bubble.glyph || "");
    const width = Math.max(46, Math.min(200, text.length * 6.8 + 18));
    const height = 22;
    const cy = headTopY - 14 - i * (height + 6);
    const left = ax - width * 0.5;
    const top = cy - height;

    ctx.save();
    try {
      ctx.beginPath();
      if (typeof ctx.roundRect === "function") {
        ctx.roundRect(left, top, width, height, 6);
      } else {
        ctx.moveTo(left, top);
        ctx.lineTo(left + width, top);
        ctx.lineTo(left + width, top + height);
        ctx.lineTo(left, top + height);
        ctx.closePath();
      }
      ctx.fillStyle = bubble.kind === "achievement"
        ? "#2a1e44"
        : bubble.kind === "sticker"
          ? "#1c2642"
          : "#fff9e9";
      ctx.fill();
      ctx.strokeStyle = bubble.kind === "achievement"
        ? (bubble.badgeColor || "#ffcc58")
        : bubble.kind === "sticker"
          ? (bubble.color || "#80f1c6")
          : "#17243b";
      ctx.lineWidth = 1.5;
      ctx.stroke();

      ctx.fillStyle = bubble.kind === "chat" ? "#17243b" : "#fff9e9";
      ctx.font = "bold 11px sans-serif";
      ctx.textAlign = "center";
      ctx.fillText(text, ax, top + 14.5);
    } finally {
      ctx.restore();
    }
    layout.push({ id: bubble.id, stackIndex: i, x: ax, y: top, width, height });
  }
  return layout;
}

export function drawStickerEffect(ctx, stickerBubble, senderPos, targetPos, nowMs = 0, opts = {}) {
  if (!ctx || !stickerBubble || stickerBubble.kind !== "sticker") return null;
  const reducedMotion = Boolean(
    opts.prefersReducedMotion ??
      opts.reducedMotion ??
      (typeof globalThis.matchMedia === "function" && globalThis.matchMedia("(prefers-reduced-motion: reduce)")?.matches)
  );

  const sx = finite(senderPos?.x, 0);
  const sy = finite(senderPos?.y, 0);
  const tx = targetPos ? finite(targetPos.x, sx) : sx;
  const ty = targetPos ? finite(targetPos.y, sy) : sy;
  const createdAt = finite(stickerBubble.createdAt, 0);
  const ttlMs = Math.max(500, finite(stickerBubble.ttlMs, DEFAULT_STICKER_TTL_MS));
  const elapsed = Math.max(0, finite(nowMs, createdAt) - createdAt);

  let x = sx;
  let y = sy - 54;
  let progress = 1;
  if (stickerBubble.mode === "targeted" && targetPos) {
    progress = reducedMotion ? 1 : Math.min(1, elapsed / Math.min(1200, ttlMs));
    const arcLift = reducedMotion ? 0 : Math.sin(progress * Math.PI) * 26;
    x = sx + (tx - sx) * progress;
    y = sy - 42 + (ty - sy) * progress - arcLift;
  } else if (!reducedMotion) {
    y -= Math.sin(elapsed / 260) * 5;
  }

  ctx.save();
  try {
    ctx.beginPath();
    if (typeof ctx.ellipse === "function") {
      ctx.ellipse(x, y, 13, 13, 0, 0, Math.PI * 2);
    } else {
      ctx.moveTo(x - 13, y);
      ctx.lineTo(x, y - 13);
      ctx.lineTo(x + 13, y);
      ctx.lineTo(x, y + 13);
      ctx.closePath();
    }
    ctx.fillStyle = "#17243b";
    ctx.fill();
    ctx.strokeStyle = stickerBubble.color || "#ffcf63";
    ctx.lineWidth = 2;
    ctx.stroke();

    ctx.fillStyle = stickerBubble.color || "#ffcf63";
    ctx.font = "bold 13px sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(String(stickerBubble.glyph || "★"), x, y + 4.5);
  } finally {
    ctx.restore();
  }

  return { x, y, progress, reducedMotion };
}

function resolveDoc(container, opts) {
  if (opts?.doc && typeof opts.doc.createElement === "function") return opts.doc;
  if (container?.ownerDocument && typeof container.ownerDocument.createElement === "function") {
    return container.ownerDocument;
  }
  if (typeof globalThis.document?.createElement === "function") return globalThis.document;
  return null;
}

export function renderTranscriptLog(container, entries = [], opts = {}) {
  if (!container || typeof container.setAttribute !== "function") return null;
  const doc = resolveDoc(container, opts);
  if (!doc) return null;

  container.setAttribute("data-super-chat-log", "");
  container.setAttribute("role", "log");
  container.setAttribute("aria-live", "polite");
  container.setAttribute("aria-label", opts.ariaLabel || "Room chat transcript");

  const nodes = [];
  for (const entry of Array.isArray(entries) ? entries : []) {
    if (!entry || typeof entry !== "object") continue;
    const row = doc.createElement("div");
    row.setAttribute("data-entry-id", String(entry.id || ""));
    row.setAttribute("data-entry-kind", String(entry.kind || "chat"));
    row.setAttribute("data-sender-id", String(entry.senderId || ""));

    const speaker = doc.createElement("span");
    speaker.setAttribute("data-speaker", "");
    speaker.textContent = String(entry.displayName || "Guest");

    const sep = doc.createElement("span");
    sep.textContent = ": ";

    const body = doc.createElement("span");
    body.setAttribute("data-body", "");
    body.textContent = String(entry.text || "");

    if (typeof row.append === "function") row.append(speaker, sep, body);
    else if (typeof row.appendChild === "function") {
      row.appendChild(speaker);
      row.appendChild(sep);
      row.appendChild(body);
    }
    nodes.push(row);
  }

  if (typeof container.replaceChildren === "function") {
    container.replaceChildren(...nodes);
  } else {
    container.textContent = "";
    for (const n of nodes) container.appendChild?.(n);
  }
  return container;
}

export function renderSpeechBubblesOverlay(container, bubbles = [], opts = {}) {
  if (!container || typeof container.setAttribute !== "function") return null;
  const doc = resolveDoc(container, opts);
  if (!doc) return null;

  const nodes = [];
  for (const bubble of Array.isArray(bubbles) ? bubbles : []) {
    if (!bubble || typeof bubble !== "object") continue;
    const el = doc.createElement("div");
    const kind = String(bubble.kind || "chat");
    const sender = String(bubble.displayName || bubble.senderId || "Guest");
    const bodyText = String(bubble.text || bubble.glyph || "");

    el.setAttribute("data-super-bubble-id", String(bubble.id || ""));
    el.setAttribute("data-bubble-kind", kind);
    el.setAttribute("data-sender-id", String(bubble.senderId || ""));
    el.setAttribute("role", "status");
    el.setAttribute("aria-live", "polite");
    el.setAttribute("aria-label", `${sender} (${kind}): ${bodyText}`);
    el.textContent = bodyText;
    nodes.push(el);
  }

  if (typeof container.replaceChildren === "function") {
    container.replaceChildren(...nodes);
  } else {
    container.textContent = "";
    for (const n of nodes) container.appendChild?.(n);
  }
  return container;
}
