import test from 'node:test'
import assert from 'node:assert/strict'
import {
  boothTone,
  decorOptionCount,
  defaultDecor,
  isHallBooth,
  normalizeDecor,
  serves,
  setting,
  validDecor,
} from './events.mjs'

test('decor metadata helpers return fresh defensive copies and reject unknown keys', () => {
  assert.equal(decorOptionCount('festival'), 3)
  assert.equal(decorOptionCount('booth0'), 4)
  assert.equal(decorOptionCount('booth9'), 0)

  const f1 = defaultDecor('festival')
  assert.deepEqual(f1, [0, 0, 0])
  f1[0] = 2
  assert.deepEqual(defaultDecor('festival'), [0, 0, 0])
  assert.equal(defaultDecor('invalid'), null)

  assert.equal(isHallBooth('booth6'), true)
  assert.equal(isHallBooth('booth8'), true)
  assert.equal(isHallBooth('booth5'), false)
  assert.equal(isHallBooth(null), false)
})

test('normalizeDecor validates wire vectors and falls back cleanly', () => {
  assert.deepEqual(normalizeDecor('festival', [1, 2, 3]), [1, 2, 3])
  assert.deepEqual(normalizeDecor('festival', [99, 0, 0]), [0, 0, 0])
  assert.deepEqual(normalizeDecor('booth2', [1, 2, 3, 4]), [1, 2, 3, 4])
  assert.deepEqual(normalizeDecor('booth2', [1, 2]), [0, 0, 0, 0])
  assert.equal(normalizeDecor('nope', [0, 0, 0]), null)
  assert.equal(validDecor('booth0', [0, 0, 0, 0]), true)
})

test('serves, boothTone, and setting guard null or missing object inputs', () => {
  assert.equal(serves(null, 'booth0'), false)
  assert.equal(serves(undefined, 'festival'), false)
  assert.equal(serves({ kind: 'table', booth: 'booth7' }, 'festival'), true)
  assert.equal(serves({ kind: 'table', booth: 'booth2' }, 'festival'), false)

  const api = { read: () => null, local: () => ({}) }
  assert.equal(boothTone(api, null, 0, 'maple'), 'maple')
  assert.equal(boothTone(api, {}, 0, 'maple'), 'maple')
  assert.equal(setting(api, {}, null, () => {}), false)
})
