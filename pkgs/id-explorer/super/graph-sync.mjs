// Pure, fail-closed fixture graph recorder for Super.
// Always retains valid records in a bounded local ring buffer. Never calls
// fetch for guests, offline sessions, or unauthenticated contexts, and never
// throws into gameplay loops.

export const FIXTURE_KINDS = Object.freeze([
  'chess',
  'checkers',
  'pool',
  'theme',
  'jukebox',
  'song',
])

const FIXTURE_SET = new Set(FIXTURE_KINDS)
const FORBIDDEN_KEYS = new Set(['__proto__', 'constructor', 'prototype'])
const ACTION_RE = /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,47}$/
const ROOM_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/
const GRAPH_ROOM_RE = /^[a-z0-9][a-z0-9_-]{0,47}$/
const MODE_RE = /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,31}$/
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/
const LONE_SURROGATE_RE = /[\ud800-\udfff]/u
const MAX_META_BYTES = 4096
const MAX_META_DEPTH = 8
const MAX_ACTOR_LEN = 128
const DEFAULT_MAX_QUEUE = 32
const DEFAULT_MIN_GAP_MS = 250
const DEFAULT_ENDPOINT = '/try/graph/api'
const utf8 = new TextEncoder()

function isPlainObject(value) {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false
  const proto = Object.getPrototypeOf(value)
  return proto === Object.prototype || proto === null
}

function hasForbiddenOwnKey(obj) {
  for (const key of Object.getOwnPropertyNames(obj)) {
    if (FORBIDDEN_KEYS.has(key)) return true
  }
  return false
}

function cloneJsonValue(value, seen, depth) {
  if (depth > MAX_META_DEPTH) return { ok: false }
  if (value === null) return { ok: true, value: null }
  const kind = typeof value
  if (kind === 'boolean') return { ok: true, value }
  if (kind === 'number') {
    return Number.isFinite(value) ? { ok: true, value } : { ok: false }
  }
  if (kind === 'string') {
    return LONE_SURROGATE_RE.test(value) ? { ok: false } : { ok: true, value }
  }
  if (kind !== 'object') return { ok: false }
  if (seen.has(value)) return { ok: false }
  seen.add(value)
  try {
    if (Array.isArray(value)) {
      const out = []
      for (let i = 0; i < value.length; i++) {
        if (!Object.prototype.hasOwnProperty.call(value, i)) return { ok: false }
        const child = cloneJsonValue(value[i], seen, depth + 1)
        if (!child.ok) return { ok: false }
        out.push(child.value)
      }
      return { ok: true, value: Object.freeze(out) }
    }
    if (!isPlainObject(value) || hasForbiddenOwnKey(value)) return { ok: false }
    const out = {}
    for (const key of Object.keys(value)) {
      if (FORBIDDEN_KEYS.has(key) || LONE_SURROGATE_RE.test(key)) return { ok: false }
      const child = cloneJsonValue(value[key], seen, depth + 1)
      if (!child.ok) return { ok: false }
      out[key] = child.value
    }
    return { ok: true, value: Object.freeze(out) }
  } finally {
    seen.delete(value)
  }
}

function validateMeta(meta) {
  if (meta === undefined || meta === null) return { ok: true, value: null }
  if (!isPlainObject(meta) || hasForbiddenOwnKey(meta)) return { ok: false }
  const cloned = cloneJsonValue(meta, new WeakSet(), 0)
  if (!cloned.ok) return { ok: false }
  let serialized
  try {
    serialized = JSON.stringify(cloned.value)
  } catch {
    return { ok: false }
  }
  if (typeof serialized !== 'string') return { ok: false }
  if (utf8.encode(serialized).length > MAX_META_BYTES) return { ok: false }
  return { ok: true, value: cloned.value }
}

function validateActor(actor) {
  if (actor === undefined || actor === null) return { ok: true, value: null }
  if (typeof actor !== 'string') return { ok: false }
  if (actor.length < 1 || actor.length > MAX_ACTOR_LEN) return { ok: false }
  if (!actor.trim() || CONTROL_CHAR_RE.test(actor) || LONE_SURROGATE_RE.test(actor)) {
    return { ok: false }
  }
  return { ok: true, value: actor }
}

export function buildFixtureGraphRecord(
  entry,
  { room = 'super', actor = null, now = Date.now() } = {},
) {
  if (!isPlainObject(entry) || hasForbiddenOwnKey(entry)) return null

  const rawFixture = entry.fixture
  if (typeof rawFixture !== 'string') return null
  const fixture = rawFixture.toLowerCase()
  if (!FIXTURE_SET.has(fixture)) return null

  const rawAction = Object.prototype.hasOwnProperty.call(entry, 'action')
    ? entry.action
    : entry.kind
  if (typeof rawAction !== 'string' || !ACTION_RE.test(rawAction)) return null

  const rawRoom = entry.room !== undefined ? entry.room : room
  if (typeof rawRoom !== 'string' || !ROOM_RE.test(rawRoom)) return null

  let mode = null
  if (entry.mode !== undefined && entry.mode !== null) {
    if (typeof entry.mode !== 'string' || !MODE_RE.test(entry.mode)) return null
    mode = entry.mode
  }

  const rawActor =
    entry.actor !== undefined && entry.actor !== null ? entry.actor : actor
  const actorResult = validateActor(rawActor)
  if (!actorResult.ok) return null

  const at = entry.at !== undefined ? entry.at : now
  if (typeof at !== 'number' || !Number.isSafeInteger(at) || at < 0) return null

  const metaResult = validateMeta(entry.meta)
  if (!metaResult.ok) return null

  return Object.freeze({
    schema: 'id.super.fixture/v1',
    target: 'id:super/' + fixture,
    fixture,
    action: rawAction,
    room: rawRoom,
    mode,
    actor: actorResult.value,
    at,
    meta: metaResult.value,
  })
}

function buildGraphEnvelope(record, seq) {
  const graphRoom = GRAPH_ROOM_RE.test(record.room) ? record.room : 'super'
  const actionSlug = record.action.toLowerCase().replace(/[^a-z0-9_-]/g, '-')
  const verb = `app.super.${record.fixture}.${actionSlug}`.slice(0, 64)
  const rand = Math.random().toString(36).slice(2, 8).padEnd(6, '0')
  const nonce = `sup-${record.at.toString(36)}-${seq.toString(36)}-${rand}`
    .replace(/[^a-zA-Z0-9_-]/g, '-')
    .slice(0, 80)
  return {
    room: graphRoom,
    nonce,
    verb,
    target: record.target,
    text: JSON.stringify(record),
  }
}

export function createGraphRecorder({
  fetchImpl = globalThis.fetch,
  canPublish = () => false,
  endpoint = DEFAULT_ENDPOINT,
  maxQueue = DEFAULT_MAX_QUEUE,
  minGapMs = DEFAULT_MIN_GAP_MS,
  now = () => Date.now(),
} = {}) {
  const cap =
    typeof maxQueue === 'number' && Number.isSafeInteger(maxQueue) && maxQueue >= 1
      ? maxQueue
      : DEFAULT_MAX_QUEUE
  const gap =
    typeof minGapMs === 'number' && Number.isFinite(minGapMs) && minGapMs >= 0
      ? minGapMs
      : DEFAULT_MIN_GAP_MS
  const targetEndpoint =
    typeof endpoint === 'string' &&
    endpoint.trim().length > 0 &&
    !CONTROL_CHAR_RE.test(endpoint) &&
    !LONE_SURROGATE_RE.test(endpoint)
      ? endpoint
      : DEFAULT_ENDPOINT
  const safeNow = () => {
    try {
      const value = now()
      return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
        ? value
        : 0
    } catch {
      return 0
    }
  }
  const publishAllowed = () => {
    try {
      return Boolean(canPublish())
    } catch {
      return false
    }
  }

  const ring = []
  const queue = []
  const counters = {
    recorded: 0,
    sent: 0,
    failed: 0,
    dropped: 0,
    skippedOffline: 0,
    rejected: 0,
  }
  let seq = 0
  let lastFlushAt = -Infinity
  let inFlight = null

  async function drain() {
    let flushed = 0
    while (queue.length > 0) {
      if (!publishAllowed() || typeof fetchImpl !== 'function') break
      const item = queue.shift()
      seq += 1
      const envelope = buildGraphEnvelope(item, seq)
      try {
        const res = await fetchImpl(targetEndpoint, {
          method: 'POST',
          credentials: 'same-origin',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify(envelope),
        })
        if (res && res.ok) {
          counters.sent += 1
          flushed += 1
        } else {
          counters.failed += 1
        }
      } catch {
        counters.failed += 1
      }
    }
    return { flushed, remaining: queue.length }
  }

  function flush({ force = false } = {}) {
    if (inFlight) return inFlight
    if (!publishAllowed() || typeof fetchImpl !== 'function') {
      return Promise.resolve({ flushed: 0, remaining: queue.length, skipped: true })
    }
    if (queue.length === 0) return Promise.resolve({ flushed: 0, remaining: 0 })
    const ts = safeNow()
    if (!force && Number.isFinite(lastFlushAt) && ts >= lastFlushAt && ts - lastFlushAt < gap) {
      return Promise.resolve({ flushed: 0, remaining: queue.length, throttled: true })
    }
    lastFlushAt = ts
    inFlight = drain().finally(() => {
      inFlight = null
    })
    return inFlight
  }

  function record(entry, options) {
    const rec = buildFixtureGraphRecord(entry, { now: safeNow(), ...options })
    if (!rec) {
      counters.rejected += 1
      return null
    }
    ring.push(rec)
    if (ring.length > cap) ring.shift()
    counters.recorded += 1

    if (!publishAllowed()) {
      counters.skippedOffline += 1
      return rec
    }
    if (queue.length >= cap) {
      queue.shift()
      counters.dropped += 1
    }
    queue.push(rec)
    void flush()
    return rec
  }

  function clear() {
    queue.length = 0
    ring.length = 0
    lastFlushAt = -Infinity
  }

  return {
    record,
    flush,
    clear,
    peek: () => Object.freeze(queue.slice()),
    pending: () => queue.length,
    recent: () => ring.slice(),
    stats: () =>
      Object.freeze({
        ...counters,
        pending: queue.length,
        recent: ring.length,
      }),
  }
}
