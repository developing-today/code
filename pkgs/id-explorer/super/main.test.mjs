import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { applySkinState, formatRoomDeniedMessage, hydrateSkinMarks, makeChatEntry } from './main.mjs'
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
  // Dynamic themed bar pushed after boot (absent from initial baseLabels) must still restore on frost -> house (R3b).
  const dynBar = { kind: 'bar', label: 'Secret Speakeasy Bar' }
  hotel.objects.push(dynBar)

  const seenSkins = []
  const atmo = { setSkin: (s) => seenSkins.push(s.id) }
  const wraps = new Map([['old', { w: 1 }]])
  let wakes = 0
  let currentChrome = marks.chrome(api.skin.id)
  api.applySkin = (next) => {
    const res = applySkinState({ api, next, hotel, baseLabels, atmo, marks, wraps, wake: () => wakes++ })
    if (res.applied) currentChrome = res.chrome
  }

  // Primitive/array next arguments must be ignored safely (R3a).
  const prevSkin = api.skin
  const prevPalette = api.palette
  assert.deepEqual(applySkinState({ api, next: 'frost', hotel, baseLabels, atmo, marks, wraps, wake: () => wakes++ }), {
    applied: false,
    chrome: undefined,
  })
  assert.equal(api.skin, prevSkin)
  assert.equal(api.palette, prevPalette)

  assert.equal(tailor(api, 'theme', 'frost'), true)
  assert.equal(api.skin.id, 'frost')
  assert.equal(bar.label, 'Frost bar')
  assert.equal(dynBar.label, 'Frost bar')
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
  assert.equal(dynBar.label, 'Secret Speakeasy Bar', 'dynamic themed bar must restore its original label on frost -> house')
  assert.equal(marks.getActiveTheme().themeId, 'default')
  assert.deepEqual(seenSkins, ['frost', 'house'])
  assert.equal(wraps.size, 0)
  assert.equal(wakes, 2)
  assert.notEqual(currentChrome.badgeBg, frostChromeBg)

  // Dynamic non-themed prop absent from baseLabels must preserve o.label rather than wiping to '' (kills M1).
  const untrackedProp = { kind: 'custom_prop', label: 'Untracked Sign' }
  applySkinState({ api, next: { id: 'frost', palette: {}, labels: {} }, hotel: { objects: [untrackedProp] }, baseLabels: undefined })
  assert.equal(untrackedProp.label, 'Untracked Sign')

  // R2: hydrateSkinMarks converges cleanly for both persisted tailor() [RACE-A] and unpersisted applySkin(paradePack) [RACE-B].
  const savedA = new Map()
  const apiA = { local: (k, d) => (savedA.has(k) ? savedA.get(k) : d), save: (k, v) => savedA.set(k, v) }
  apiA.skin = skin(apiA)
  apiA.palette = apiA.skin.palette
  const hotelA = floor(apiA)
  const baseA = new WeakMap(hotelA.objects.map((o) => [o, o.label]))
  let explicitA = false
  apiA.applySkin = (next) => {
    if (applySkinState({ api: apiA, next, hotel: hotelA, baseLabels: baseA }).applied) explicitA = true
  }
  assert.equal(tailor(apiA, 'theme', 'frost'), true)
  const chromeA = hydrateSkinMarks({ api: apiA, module: marks, explicitSkinApplied: explicitA })
  assert.equal(apiA.skin.id, 'frost')
  assert.equal(apiA.palette.wood, '#345375')
  assert.equal(hotelA.objects.find((o) => o.kind === 'bar').label, 'Frost bar')
  assert.equal(chromeA.badgeBg, '#152a45')
  assert.equal(marks.getActiveTheme().themeId, 'winter_festival')
  assert.ok(Object.keys(apiA.skin.overrides).length > 0)

  const savedB = new Map()
  const apiB = { local: (k, d) => (savedB.has(k) ? savedB.get(k) : d), save: (k, v) => savedB.set(k, v) }
  apiB.skin = skin(apiB)
  apiB.palette = apiB.skin.palette
  const hotelB = floor(apiB)
  const baseB = new WeakMap(hotelB.objects.map((o) => [o, o.label]))
  const paradePack = { id: 'parade', palette: { wood: '#713146' }, labels: { bar: 'Lantern bar' } }
  const appliedB = applySkinState({ api: apiB, next: paradePack, hotel: hotelB, baseLabels: baseB }).applied
  assert.equal(appliedB, true)
  const chromeB = hydrateSkinMarks({ api: apiB, module: marks, explicitSkinApplied: true })
  assert.equal(apiB.skin.id, 'parade')
  assert.equal(apiB.palette.wood, '#713146')
  assert.equal(hotelB.objects.find((o) => o.kind === 'bar').label, 'Lantern bar')
  assert.equal(chromeB.badgeBg, '#331c42')
  assert.equal(marks.getActiveTheme().themeId, 'spring_parade')
  assert.ok(Object.keys(apiB.skin.overrides).length > 0)
  marks.setActiveTheme('default')

  // Verify visualSignature and marks.mjs loader wiring stay connected (no location.reload in applySkin).
  const src = readFileSync(new URL('./main.mjs', import.meta.url), 'utf8')
  assert.doesNotMatch(src, /applySkin:\s*\(\)\s*=>\s*location\.reload/)
  assert.match(src, /api\.marks=module/)
  assert.match(src, /api\.skin\?\.id\?\?''/)
  assert.match(src, /chrome\?\.badgeBg\?\?''/)
})
