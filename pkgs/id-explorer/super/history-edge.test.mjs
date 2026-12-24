import test from 'node:test'
import assert from 'node:assert/strict'
import { memoryPages, recentScene } from './history.mjs'

test('memoryPages clamps invalid constructor limits and guards bad rows', () => {
  const zeroCap = memoryPages(0, -5)
  zeroCap.add({ name: 'a', at: 1000, pending: 1 })
  zeroCap.add({ name: 'b', at: 2000, pending: 1 })
  assert.equal(zeroCap.stats().count, 1)
  assert.equal(zeroCap.read().name, 'b')

  const nanCap = memoryPages(Number.NaN, Number.NaN)
  assert.equal(nanCap.add(null), undefined)
  assert.equal(nanCap.add('bad'), undefined)
  nanCap.add({ name: 'ok', at: Number.NaN, pending: 0 })
  assert.equal(nanCap.stats().count, 1)
  assert.equal(Number.isFinite(nanCap.read().at), true)
})

test('recentScene handles invalid config, non-finite timestamps, and backwards clock jumps', () => {
  const scene = recentScene({ windowMs: Number.NaN, checkpointEvery: 0 })
  const me = { x: 100, y: 120, face: 1, color: '#f5ba74', emote: '', jump: 0 }

  scene.capture(Number.NaN, me, [], true)
  assert.equal(scene.read(1000).length, 0)

  scene.capture(5000, me, [], true)
  // Forward throttle within capture interval is ignored
  scene.capture(5050, { ...me, x: 110 }, [], true)
  assert.equal(scene.read(5050).length, 1)

  // Backwards clock jump does not permanently stall future captures
  scene.capture(2000, { ...me, x: 140 }, [], true)
  const frames = scene.read(2000)
  assert.equal(frames.length, 2)
  assert.equal(frames[1].actors[0].x, 140)
})
