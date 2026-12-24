// Run from pkgs/id-explorer with node --test super/graph-sync.test.mjs.
import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {FIXTURE_KINDS, buildFixtureGraphRecord, createGraphRecorder} from './graph-sync.mjs'

const ALLOWED_ENVELOPE_KEYS = new Set([
  'room', 'text', 'replyTo', 'nonce', 'target', 'category',
  'quote', 'image', 'imageData', 'viewer', 'verb', 'refs',
])

test('oracle: FIXTURE_KINDS and buildFixtureGraphRecord emit frozen canonical id.super.fixture/v1 records for all 6 kinds', () => {
  assert.deepEqual(FIXTURE_KINDS, ['chess', 'checkers', 'pool', 'theme', 'jukebox', 'song'])
  assert.equal(Object.isFrozen(FIXTURE_KINDS), true)

  for (const kind of FIXTURE_KINDS) {
    const rec = buildFixtureGraphRecord(
      {
        fixture: kind.toUpperCase(),
        action: 'record_event-1',
        mode: 'standard',
        at: 1700000000000,
        meta: { round: 2, tags: ['live', 'room'] },
      },
      { room: 'super-hall', actor: 'u-player-1' },
    )
    assert.ok(rec, `expected record for ${kind}`)
    assert.equal(Object.isFrozen(rec), true)
    assert.equal(Object.isFrozen(rec.meta), true)
    assert.equal(Object.isFrozen(rec.meta.tags), true)
    assert.deepEqual(rec, {
      schema: 'id.super.fixture/v1',
      target: `id:super/${kind}`,
      fixture: kind,
      action: 'record_event-1',
      room: 'super-hall',
      mode: 'standard',
      actor: 'u-player-1',
      at: 1700000000000,
      meta: { round: 2, tags: ['live', 'room'] },
    })
  }

  // Compatibility with backroom.mjs { fixture, actor, at, kind, mode, move } shape
  const backroom = buildFixtureGraphRecord({
    fixture: 'chess',
    actor: 'Alice',
    at: 42,
    kind: 'move',
    mode: 'checkers',
  })
  assert.equal(backroom.action, 'move')
  assert.equal(backroom.mode, 'checkers')
  assert.equal(backroom.room, 'super')
  assert.equal(backroom.actor, 'Alice')
  assert.equal(backroom.meta, null)
})

test('oracle: buildFixtureGraphRecord rejects invalid fixtures, unsafe slugs, prototype pollution, non-plain/oversize meta, and bad timestamps', () => {
  // Fixture rejections
  for (const fixture of ['unknown', '', '   ', null, undefined, 123, 'chess/1']) {
    assert.equal(buildFixtureGraphRecord({ fixture, action: 'move', at: 1 }), null)
  }

  // Action rejections (including explicit bad action overriding valid kind)
  for (const action of ['', '   ', '-lead', 'has space', 'bad/slash', 'a'.repeat(49), null, undefined, 9]) {
    assert.equal(buildFixtureGraphRecord({ fixture: 'chess', action, kind: 'move', at: 1 }), null)
  }
  assert.equal(buildFixtureGraphRecord({ fixture: 'chess', at: 1 }), null)

  // Room, mode, actor rejections
  assert.equal(buildFixtureGraphRecord({ fixture: 'pool', action: 'shot', at: 1 }, { room: '' }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'pool', action: 'shot', at: 1 }, { room: 'Upper' }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'pool', action: 'shot', at: 1 }, { room: 'a'.repeat(65) }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'pool', action: 'shot', mode: 'bad mode', at: 1 }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'pool', action: 'shot', mode: 'm'.repeat(33), at: 1 }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'pool', action: 'shot', actor: '   ', at: 1 }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'pool', action: 'shot', actor: 'a'.repeat(129), at: 1 }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'pool', action: 'shot', actor: 'bad\nactor', at: 1 }), null)

  // Timestamp rejections
  for (const at of [-1, 1.5, NaN, Infinity, -Infinity, '100', null]) {
    assert.equal(buildFixtureGraphRecord({ fixture: 'theme', action: 'apply', at }), null)
  }

  // Prototype-poisoning keys (top-level and nested in meta)
  const topProto = JSON.parse('{"fixture":"chess","action":"move","at":1,"__proto__":{"polluted":true}}')
  const topCtor = { fixture: 'chess', action: 'move', at: 1, constructor: { evil: true } }
  const topPrototype = { fixture: 'chess', action: 'move', at: 1, prototype: {} }
  const nestedProto = JSON.parse('{"ok":true,"nested":{"__proto__":{"x":1}}}')
  const nestedCtor = { nested: [{ constructor: 'boom' }] }
  assert.equal(buildFixtureGraphRecord(topProto), null)
  assert.equal(buildFixtureGraphRecord(topCtor), null)
  assert.equal(buildFixtureGraphRecord(topPrototype), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'chess', action: 'move', at: 1, meta: nestedProto }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'chess', action: 'move', at: 1, meta: nestedCtor }), null)
  assert.equal(buildFixtureGraphRecord(null), null)
  assert.equal(buildFixtureGraphRecord([]), null)

  // Non-plain and oversize meta (> 4096 UTF-8 bytes)
  assert.equal(buildFixtureGraphRecord({ fixture: 'song', action: 'save', at: 1, meta: ['not-object'] }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'song', action: 'save', at: 1, meta: new Date() }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'song', action: 'save', at: 1, meta: 'str' }), null)
  assert.equal(buildFixtureGraphRecord({ fixture: 'song', action: 'save', at: 1, meta: { bad: NaN } }), null)
  const cyclic = {}
  cyclic.self = cyclic
  assert.equal(buildFixtureGraphRecord({ fixture: 'song', action: 'save', at: 1, meta: cyclic }), null)

  const exactOk = { pad: 'a'.repeat(4096 - JSON.stringify({ pad: '' }).length) }
  assert.ok(buildFixtureGraphRecord({ fixture: 'song', action: 'save', at: 1, meta: exactOk }))
  const tooBig = { pad: 'a'.repeat(4097 - JSON.stringify({ pad: '' }).length) }
  assert.equal(buildFixtureGraphRecord({ fixture: 'song', action: 'save', at: 1, meta: tooBig }), null)
  const utf8TooBig = { pad: 'é'.repeat(2100) }
  assert.equal(buildFixtureGraphRecord({ fixture: 'song', action: 'save', at: 1, meta: utf8TooBig }), null)
})

test('oracle: guest/offline and throwing canPublish invariants make zero network calls while keeping local ring buffer', async () => {
  let fetchCalls = 0
  const recorder = createGraphRecorder({
    canPublish: () => false,
    maxQueue: 2,
    fetchImpl: async () => {
      fetchCalls += 1
      return { ok: true, status: 200 }
    },
    now: () => 1000,
  })

  assert.ok(recorder.record({ fixture: 'chess', action: 'move' }))
  assert.ok(recorder.record({ fixture: 'pool', action: 'shot' }))
  assert.ok(recorder.record({ fixture: 'jukebox', action: 'play' }))
  assert.equal(recorder.record({ fixture: 'invalid', action: 'nope' }), null)

  const res = await recorder.flush({ force: true })
  assert.equal(res.skipped, true)
  assert.equal(fetchCalls, 0)
  assert.equal(recorder.pending(), 0)
  assert.deepEqual(recorder.recent().map(r => r.fixture), ['pool', 'jukebox'])
  assert.equal(recorder.stats().recorded, 3)
  assert.equal(recorder.stats().skippedOffline, 3)
  assert.equal(recorder.stats().rejected, 1)

  const throwing = createGraphRecorder({
    canPublish: () => { throw new Error('boom') },
    fetchImpl: async () => { fetchCalls += 1; return { ok: true, status: 200 } },
  })
  assert.ok(throwing.record({ fixture: 'theme', action: 'apply' }))
  await throwing.flush({ force: true })
  assert.equal(fetchCalls, 0)
  assert.equal(throwing.stats().skippedOffline, 1)
})

test('oracle: signed-in recorder enforces maxQueue drop-oldest, minGapMs throttle, /try/graph/api POST envelope, and non-throwing failure recovery', async () => {
  let clock = 1000
  let failNext = false
  let throwNext = false
  const calls = []

  const recorder = createGraphRecorder({
    canPublish: () => true,
    maxQueue: 2,
    minGapMs: 250,
    now: () => clock,
    fetchImpl: async (url, init) => {
      calls.push({ url, init })
      if (throwNext) {
        throwNext = false
        throw new TypeError('network down')
      }
      if (failNext) {
        failNext = false
        return { ok: false, status: 500 }
      }
      return { ok: true, status: 200 }
    },
  })

  // First record triggers immediate flush
  recorder.record({ fixture: 'chess', action: 'move', meta: { p: 1 } })
  await Promise.resolve()
  await Promise.resolve()
  assert.equal(calls.length, 1)
  assert.equal(calls[0].url, '/try/graph/api')
  assert.equal(calls[0].init.method, 'POST')
  assert.equal(calls[0].init.credentials, 'same-origin')
  assert.equal(calls[0].init.headers['content-type'], 'application/json')

  const envelope = JSON.parse(calls[0].init.body)
  assert.ok(Object.keys(envelope).every(k => ALLOWED_ENVELOPE_KEYS.has(k)))
  assert.match(envelope.room, /^[a-z0-9][a-z0-9_-]{0,47}$/)
  assert.match(envelope.nonce, /^[a-zA-Z0-9_-]{12,80}$/)
  assert.match(envelope.verb, /^app\.[a-z0-9][a-z0-9_.-]{0,62}$/)
  assert.equal(envelope.target, 'id:super/chess')
  const decoded = JSON.parse(envelope.text)
  assert.equal(decoded.schema, 'id.super.fixture/v1')
  assert.equal(decoded.fixture, 'chess')
  assert.equal(decoded.action, 'move')
  assert.deepEqual(decoded.meta, { p: 1 })

  // Within minGapMs: 3 rapid records queue without flushing; oldest ('checkers') dropped
  clock = 1050
  recorder.record({ fixture: 'checkers', action: 'move' })
  recorder.record({ fixture: 'pool', action: 'shot' })
  recorder.record({ fixture: 'jukebox', action: 'queue' })
  assert.equal(calls.length, 1)
  assert.equal(recorder.pending(), 2)
  assert.equal(recorder.stats().dropped, 1)

  const throttled = await recorder.flush()
  assert.equal(throttled.throttled, true)
  assert.equal(calls.length, 1)

  // Advance past minGapMs -> drains both remaining records ('pool', 'jukebox')
  clock = 1300
  failNext = true
  const drained = await recorder.flush()
  assert.equal(calls.length, 3)
  assert.equal(drained.flushed, 1)
  assert.equal(drained.remaining, 0)
  assert.equal(recorder.stats().sent, 2)
  assert.equal(recorder.stats().failed, 1)
  assert.equal(JSON.parse(JSON.parse(calls[1].init.body).text).fixture, 'pool')
  assert.equal(JSON.parse(JSON.parse(calls[2].init.body).text).fixture, 'jukebox')

  // Network throw never escapes into gameplay loops, then subsequent record succeeds
  clock = 1600
  throwNext = true
  assert.ok(recorder.record({ fixture: 'song', action: 'save' }))
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(recorder.stats().failed, 2)
  assert.equal(recorder.pending(), 0)

  clock = 1900
  assert.ok(recorder.record({ fixture: 'theme', action: 'apply' }))
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(recorder.stats().sent, 3)
  assert.equal(recorder.pending(), 0)
})

test('oracle: sw.mjs and build-starter.sh both stage graph-sync.mjs with bumped cache generation', () => {
  const sw = readFileSync(new URL('./sw.mjs', import.meta.url), 'utf8')
  const build = readFileSync(new URL('../build-starter.sh', import.meta.url), 'utf8')
  const cacheMatch = /const cacheName='id-super-shell-(\d+)'/.exec(sw)
  assert.ok(cacheMatch, 'sw.mjs must declare id-super-shell-N cacheName')
  assert.ok(Number(cacheMatch[1]) >= 27, `expected cache generation >= 27, got ${cacheMatch[1]}`)
  assert.match(sw, /'graph-sync\.mjs'/)
  assert.match(build, /cp super\/\{[^}]*\bgraph-sync\.mjs\b[^}]*\} "\$dest\/super\/"/)
})
