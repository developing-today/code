import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { applySkinState, formatRoomDeniedMessage, makeChatEntry } from './main.mjs'
import { ROOM_REFUSAL_LABELS } from './places.mjs'
import { floor } from './floor.mjs'
import { skin, tailor } from './wardrobe.mjs'
import * as marks from './marks.mjs'

test('main.mjs chat.push oracle • records finite epoch ms timestamp at alongside existing chat fields', () => {
  const before = Date.now()
  const entry = makeChatEntry({ id: 'u-1', name: 'Fox', text: 'hello', seq: 7, proof: 'p-1', timingKey: 'seq:7' })
  const after = Date.now()
  assert.equal(entry.id, 'u-1')
  assert.equal(entry.name, 'Fox')
  assert.equal(entry.text, 'hello')
  assert.equal(entry.seq, 7)
  assert.equal(entry.proof, 'p-1')
  assert.equal(entry.timingKey, 'seq:7')
  assert.ok(Number.isFinite(entry.at) && entry.at >= before && entry.at <= after)
})

test('main.mjs roomDenied oracle • renders ROOM_REFUSAL_LABELS for known codes and preserves guest/member fallbacks', () => {
  for (const [reason, label] of Object.entries(ROOM_REFUSAL_LABELS)) {
    assert.equal(formatRoomDeniedMessage(reason, 'guest'), label)
    assert.equal(formatRoomDeniedMessage(reason, 'u-member'), label)
  }
  assert.match(formatRoomDeniedMessage('', 'guest'), /Sign in to Launchpad/)
  assert.match(formatRoomDeniedMessage('__proto__', 'guest'), /Sign in to Launchpad/)
  assert.match(formatRoomDeniedMessage('unknown_code', 'u-member'), /ask the owner/)
  assert.match(formatRoomDeniedMessage('', 'u-member'), /ask the owner/)
})

test('main.mjs live applySkin oracle • frost -> house restores labels and palette in place, updates marks/atmo/wraps/wake without reload', () => {
  const saved = new Map()
  const api = {
    marks,
    local: (k, d) => (saved.has(k) ? saved.get(k) : d),
    save: (k, v) => saved.set(k, v),
    applySkin: null,
  }
  api.skin = skin(api)
  api.palette = api.skin.palette
  const hotel = floor(api)
  const baseLabels = new WeakMap()
  for (const o of hotel.objects) baseLabels.set(o, o.label)
  const bar = hotel.objects.find((o) => o.kind === 'bar')
  const origBarLabel = bar.label
  assert.ok(origBarLabel)

  const seenSkins = []
  const atmo = { setSkin: (s) => seenSkins.push(s.id) }
  const wraps = new Map([['old', { w: 1 }]])
  let wakes = 0
  let currentChrome = marks.chrome(api.skin.id)
  api.applySkin = (next) => {
    const res = applySkinState({ api, next, hotel, baseLabels, atmo, marks, wraps, wake: () => wakes++ })
    if (res.applied) currentChrome = res.chrome
  }

  assert.equal(tailor(api, 'theme', 'frost'), true)
  assert.equal(api.skin.id, 'frost')
  assert.equal(bar.label, 'Frost bar')
  assert.equal(marks.getActiveTheme().themeId, 'winter_festival')
  assert.deepEqual(seenSkins, ['frost'])
  assert.equal(wraps.size, 0)
  assert.equal(wakes, 1)
  assert.ok(api.skin.overrides && Object.keys(api.skin.overrides).length > 0)
  const frostChromeBg = currentChrome.badgeBg

  wraps.set('frost-wrap', { w: 2 })
  assert.equal(tailor(api, 'theme', 'house'), true)
  assert.equal(api.skin.id, 'house')
  assert.equal(bar.label, origBarLabel, 'switching frost -> house must restore original object label')
  assert.equal(marks.getActiveTheme().themeId, 'default')
  assert.deepEqual(seenSkins, ['frost', 'house'])
  assert.equal(wraps.size, 0)
  assert.equal(wakes, 2)
  assert.notEqual(currentChrome.badgeBg, frostChromeBg)

  // Verify visualSignature and marks.mjs loader wiring stay connected (no location.reload in applySkin).
  const src = readFileSync(new URL('./main.mjs', import.meta.url), 'utf8')
  assert.doesNotMatch(src, /applySkin:\s*\(\)\s*=>\s*location\.reload/)
  assert.match(src, /api\.marks=module/)
  assert.match(src, /api\.skin\?\.id\?\?''/)
  assert.match(src, /chrome\?\.badgeBg\?\?''/)
})
