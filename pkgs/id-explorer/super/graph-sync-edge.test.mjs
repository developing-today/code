import test from 'node:test'
import assert from 'node:assert/strict'
import { createGraphRecorder } from './graph-sync.mjs'

test('createGraphRecorder falls back to default endpoint on blank or control-char endpoints', async () => {
  const seenUrls = []
  const recorder = createGraphRecorder({
    endpoint: '   \n',
    canPublish: () => true,
    minGapMs: 0,
    now: () => 1000,
    fetchImpl: async (url) => {
      seenUrls.push(url)
      return { ok: true }
    },
  })
  recorder.record({ fixture: 'chess', action: 'move' })
  await recorder.flush({ force: true })
  assert.deepEqual(seenUrls, ['/try/graph/api'])
})

test('flush does not permanently throttle when system clock jumps backwards', async () => {
  let clock = 5000
  let calls = 0
  let allow = true
  const recorder = createGraphRecorder({
    canPublish: () => allow,
    minGapMs: 1000,
    now: () => clock,
    fetchImpl: async () => {
      calls += 1
      return { ok: true }
    },
  })
  // First record + flush at t=5000
  recorder.record({ fixture: 'pool', action: 'shot' })
  await recorder.flush()
  assert.equal(calls, 1)

  // Queue while temporarily offline, then jump clock backwards to t=1000
  allow = false
  // Wait: offline skips queue; simulate throttled enqueue at t=5100 then clock jump back
  allow = true
  clock = 5100
  recorder.record({ fixture: 'pool', action: 'win' })
  // That auto-flush at t=5100 was throttled (5100 - 5000 < 1000)
  assert.equal(recorder.pending(), 1)

  // Clock jumps backwards to t=1000 -> must NOT remain throttled
  clock = 1000
  const res = await recorder.flush()
  assert.equal(res.throttled, undefined)
  assert.equal(res.flushed, 1)
  assert.equal(calls, 2)
})

test('peek returns frozen queue snapshot and clear empties queue and ring safely', () => {
  let clock = 1000
  const recorder = createGraphRecorder({
    canPublish: () => true,
    minGapMs: 10_000,
    now: () => clock,
    fetchImpl: async () => ({ ok: true }),
  })
  recorder.record({ fixture: 'theme', action: 'set' })
  clock = 1001
  recorder.record({ fixture: 'song', action: 'play' })
  const snapshot = recorder.peek()
  assert.ok(Object.isFrozen(snapshot))
  assert.equal(snapshot.length, 1)
  assert.equal(snapshot[0].fixture, 'song')

  recorder.clear()
  assert.equal(recorder.pending(), 0)
  assert.equal(recorder.recent().length, 0)
  assert.equal(recorder.peek().length, 0)
})
