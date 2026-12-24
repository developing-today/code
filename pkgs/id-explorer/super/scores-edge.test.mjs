import test from 'node:test'
import assert from 'node:assert/strict'
import { applyBatch, finishTurn, idle, startTurn, streamTurn } from './scores.mjs'

test('applyBatch rejects null/non-object packets and non-finite timestamps safely', () => {
  const room = { ...idle(), turn: 'p1', until: 10000, round: 1 }
  const turn = startTurn(room, 1000)

  assert.equal(applyBatch(turn, room, 'p1', null, 1050), null)
  assert.equal(applyBatch(turn, room, 'p1', 'bad', 1050), null)
  assert.equal(
    applyBatch(turn, room, 'p1', { until: 10000, tick: 0, paused: false, share: true, controls: [-2] }, Number.NaN),
    null,
  )

  const ok = applyBatch(
    turn,
    room,
    'p1',
    { until: 10000, tick: 0, paused: false, share: true, controls: [-2] },
    1050,
  )
  assert.ok(ok)
  assert.equal(ok.state.tick, 1)
})

test('finishTurn handles missing player without throwing', () => {
  const room = { ...idle(), turn: 'p1', until: 10000, round: 2, side: 'a', a: 5, b: 3 }
  const turn = startTurn(room, 1000)
  const res = finishTurn(turn, room, null, 'u-0123456789abcdef0123456789abcdef', 1100)
  assert.equal(res.best, null)
  assert.equal(res.value.side, 'b')
  assert.equal(res.value.round, 3)
  assert.equal(res.value.a, 5)
})

test('streamTurn exposes pending, isPaused, and reset for clean teardown', () => {
  const sent = []
  const api = { rallyInput(p) { sent.push(p); return true } }
  const s = streamTurn(api, { until: 9000 }, true)

  assert.equal(s.pending(), 0)
  assert.equal(s.isPaused(), false)

  s.frame({ direction: 1 })
  s.frame({ direction: 0 })
  assert.equal(s.pending(), 2)

  s.pause(true)
  assert.equal(s.isPaused(), true)
  assert.equal(s.pending(), 0)
  assert.equal(sent.length, 1)

  s.frame({ target: 200 })
  assert.equal(s.pending(), 1)
  s.reset()
  assert.equal(s.pending(), 0)
  assert.equal(s.isPaused(), false)
  assert.equal(sent.length, 1)
})
