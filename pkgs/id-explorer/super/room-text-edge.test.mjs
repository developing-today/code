import test from 'node:test'
import assert from 'node:assert/strict'
import {knownRooms, isKnownRoom, compassDirection} from './room-text.mjs'

test('knownRooms returns a defensive copy of the fixed room vocabulary', () => {
  const first = knownRooms()
  assert.ok(first.includes('Reception'))
  assert.ok(first.includes('Warehouse'))
  assert.equal(first.length, 8)
  first.push('Secret')
  assert.equal(knownRooms().length, 8)
  assert.equal(isKnownRoom('Secret'), false)
})

test('isKnownRoom validates exact known room names only', () => {
  assert.equal(isKnownRoom('Atrium'), true)
  assert.equal(isKnownRoom('Arcade'), true)
  assert.equal(isKnownRoom('atrium'), false)
  assert.equal(isKnownRoom(''), false)
  assert.equal(isKnownRoom(null), false)
  assert.equal(isKnownRoom(42), false)
})

test('compassDirection maps cardinal, diagonal, zero, and non-finite offsets safely', () => {
  assert.equal(compassDirection(0, 0), 'Here')
  assert.equal(compassDirection(NaN, 10), 'Here')
  assert.equal(compassDirection(10, Infinity), 'Here')
  assert.equal(compassDirection(0, -100), 'North')
  assert.equal(compassDirection(0, 100), 'South')
  assert.equal(compassDirection(100, 0), 'East')
  assert.equal(compassDirection(-100, 0), 'West')
  assert.equal(compassDirection(50, -50), 'Northeast')
  assert.equal(compassDirection(-50, 50), 'Southwest')
})
