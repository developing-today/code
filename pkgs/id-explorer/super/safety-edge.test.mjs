import test from 'node:test'
import assert from 'node:assert/strict'
import {
  blockAvailability,
  isSafetyAddress,
  isValidReportReason,
  receiptRemainingMs,
  safetyLink,
  safetyReasons,
} from './safety.mjs'

const PEER_A = 'u-' + 'a'.repeat(32)
const PROOF_36 = 'p'.repeat(36)

test('address and report reason helpers validate canonical values and return fresh copies', () => {
  assert.equal(isSafetyAddress(PEER_A), true)
  assert.equal(isSafetyAddress('g-' + '0'.repeat(32)), true)
  assert.equal(isSafetyAddress('x-' + 'a'.repeat(32)), false)
  assert.equal(isSafetyAddress('u-short'), false)
  assert.equal(isSafetyAddress(null), false)

  const list = safetyReasons()
  assert.equal(isValidReportReason(list[0]), true)
  assert.equal(isValidReportReason('Not a real reason'), false)
  assert.equal(isValidReportReason(null), false)
  list.push('Mutated')
  assert.equal(isValidReportReason('Mutated'), false)
})

test('receiptRemainingMs handles valid, expired, future-skewed, and malformed receipts', () => {
  const now = 1_000_000
  assert.equal(receiptRemainingMs(null, now), 0)
  assert.equal(receiptRemainingMs({ seq: 1, proof: PROOF_36, at: now - 60_000 }, now), 14 * 60_000)
  assert.equal(receiptRemainingMs({ seq: 1, proof: PROOF_36, at: now - 15 * 60_000 }, now), 0)
  assert.equal(receiptRemainingMs({ seq: 1, proof: PROOF_36, at: now + 1000 }, now), 0)
  assert.equal(receiptRemainingMs({ seq: 1, proof: 'short', at: now - 1000 }, now), 0)
})

test('safetyLink restore filters malformed entries and receive ignores null payloads', () => {
  const cleared = []
  const link = safetyLink(() => true, () => true, () => {}, (id) => cleared.push(id))
  link.receive(null)
  link.receive(undefined)
  link.restore([
    null,
    { peer: 'bad-id', alias: 'Bad', expires: 2000 },
    { peer: PEER_A, alias: 'NaN', expires: Number.NaN },
    { peer: PEER_A, alias: 'Valid', expires: 100_000 },
  ], 10_000)
  assert.equal(link.hidden(PEER_A), true)
  assert.deepEqual(cleared, [PEER_A])
  assert.equal(link.blocked().length, 1)

  const avail = blockAvailability({ online: () => true, people: () => [] }, { id: PEER_A, seq: 1, proof: PROOF_36, at: 1000 }, 2000)
  assert.equal(avail.canBlock, true)
  assert.equal(avail.mode, 'receipt')
})
