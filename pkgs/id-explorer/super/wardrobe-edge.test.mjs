import test from 'node:test'
import assert from 'node:assert/strict'
import {knownThemes, knownRecipes, progress} from './wardrobe.mjs'

function makeApi(initial = {}) {
  const store = new Map(Object.entries(initial))
  return {
    local(k, fallback) { return store.has(k) ? store.get(k) : fallback },
    save(k, v) { store.set(k, v) },
  }
}

test('knownThemes returns all festival pack IDs', () => {
  assert.deepEqual(knownThemes(), ['house', 'frost', 'parade'])
})

test('knownRecipes returns defensive copies of recipe definitions', () => {
  const list = knownRecipes()
  assert.equal(list.length, 5)
  assert.equal(list[0].id, 'bell')
  list[0].needs.push('Mutated')
  assert.equal(knownRecipes()[0].needs.includes('Mutated'), false)
})

test('progress summarizes stamps, sewn count, and readyToSew for active theme', () => {
  const empty = progress(makeApi())
  assert.equal(empty.theme, 'house')
  assert.deepEqual(empty.stamps, [])
  assert.equal(empty.totalRooms, 8)
  assert.equal(empty.sewnCount, 0)
  assert.deepEqual(empty.readyToSew, [])

  const api = makeApi({
    'wardrobe.v1': {
      theme: 'frost',
      stamps: ['Reception', 'Bar', 'Atrium', 'Den', 'BogusRoom'],
      sewn: ['frost.bell', 'frost.star'],
    },
  })
  const p = progress(api)
  assert.equal(p.theme, 'frost')
  assert.deepEqual(p.stamps, ['Reception', 'Bar', 'Atrium', 'Den'])
  assert.equal(p.sewnCount, 1)
  assert.deepEqual(p.readyToSew, ['frost.leaf'])
})
