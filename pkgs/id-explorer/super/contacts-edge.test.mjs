import assert from 'node:assert/strict'
import test from 'node:test'
import {contacts} from './contacts.mjs'

const OWNER = 'u-' + 'a'.repeat(32)
const PEER_A = 'u-' + 'b'.repeat(32)
const PEER_B = 'u-' + 'c'.repeat(32)

function makeApi({online = true, hidden = new Set(), people = []} = {}) {
  const store = new Map()
  return {
    owner: () => 'user',
    online: () => online,
    player: {id: OWNER},
    safety: {hidden: id => hidden.has(id)},
    people: () => people,
    local: (k, fallback) => (store.has(k) ? structuredClone(store.get(k)) : fallback),
    save: (k, v) => store.set(k, structuredClone(v)),
    onClose: () => {},
    close: () => {},
  }
}

test('has, count, and forget track visible contacts without requiring peer in room', () => {
  const people = [{id: PEER_A, name: 'Alice'}, {id: PEER_B, name: 'Bob'}]
  const hidden = new Set()
  const api = makeApi({people, hidden})
  const book = contacts(api)

  assert.equal(book.count(), 0)
  assert.equal(book.has(PEER_A), false)

  assert.equal(book.set(PEER_A, 'Ally', true), '')
  assert.equal(book.set(PEER_B, 'Bobby', false), '')
  assert.equal(book.count(), 2)
  assert.equal(book.has(PEER_A), true)
  assert.equal(book.has(PEER_B), true)

  // Hiding PEER_B excludes it from count() and has().
  hidden.add(PEER_B)
  assert.equal(book.count(), 1)
  assert.equal(book.has(PEER_B), false)
  assert.equal(book.forget(PEER_B), 'Contact unavailable.')

  // Even after PEER_A leaves the room, forget(PEER_A) removes it cleanly.
  people.length = 0
  assert.equal(book.forget(PEER_A), '')
  assert.equal(book.has(PEER_A), false)
  assert.equal(book.count(), 0)
  // Forgetting an absent visible contact is an idempotent no-op.
  assert.equal(book.forget(PEER_A), '')
})

test('has, count, and forget fail safely when offline', () => {
  const api = makeApi({online: false})
  const book = contacts(api)
  assert.equal(book.count(), 0)
  assert.equal(book.has(PEER_A), false)
  assert.equal(book.forget(PEER_A), 'Contact unavailable.')
})
