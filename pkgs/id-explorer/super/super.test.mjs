import test from 'node:test'
import assert from 'node:assert/strict'
import {
  resolvePlayerIdentity,
  shouldDrawWarehouse,
  seatActivity,
  trimChessHistory,
  computeOffscreenIndicator,
  CHAT_CHANNELS,
  parseChatChannel,
  canHearMessage,
  makeChatEntry,
  parseGotoTarget,visibleWaypoint,
  locateCabinetByGameId,
  createChatTimestamps,
} from './main.mjs'
import { isReplayCapable, replayOverlayURL } from './cabinet.mjs'
import { alcoholStage } from './atmosphere.mjs'
import { encodePage, decodeReplay, owner, pageName, sample } from './history.mjs'
import { tableStart, chessStart } from './backroom.mjs'

test('identity oracle • signed-in alias/avatar overrides stale unedited local name while keeping explicit edits', () => {
  const actor = { id: 'u-' + 'a'.repeat(32), alias: 'OHai', avatar: 'p2:ohai' }
  const res1 = resolvePlayerIdentity({
    scope: actor.id,
    actor,
    savedName: 'Dusky Pine 5525',
    savedNameEdited: false,
    defaultName: 'Fallback 1234',
    defaultAvatar: 'p2:guest',
  })
  assert.equal(res1.name, 'OHai')
  assert.equal(res1.avatar, 'p2:ohai')

  const res2 = resolvePlayerIdentity({
    scope: actor.id,
    actor,
    savedName: 'Captain OHai',
    savedNameEdited: true,
    defaultName: 'Fallback 1234',
    defaultAvatar: 'p2:guest',
  })
  assert.equal(res2.name, 'Captain OHai')
  assert.equal(res2.avatar, 'p2:ohai')

  const guest = resolvePlayerIdentity({
    scope: 'guest',
    actor: null,
    savedName: 'Dusky Pine 5525',
    savedNameEdited: false,
    defaultName: 'Fallback 1234',
    defaultAvatar: 'p2:guest',
  })
  assert.equal(guest.name, 'Dusky Pine 5525')
  assert.equal(guest.avatar, 'p2:guest')
})

test('warehouse isolation oracle • tube.draw only allowed in warehouse or backroom north corridor', () => {
  assert.equal(shouldDrawWarehouse({ x: 0, y: 180 }), true)
  assert.equal(shouldDrawWarehouse({ x: 1000, y: -50 }), true)
  assert.equal(shouldDrawWarehouse({ x: 0, y: 220 }), true)
  assert.equal(shouldDrawWarehouse({ x: -72, y: 779 }), true)
  assert.equal(shouldDrawWarehouse({ x: 72, y: 400 }), true)
  assert.equal(shouldDrawWarehouse({ x: 0, y: 780 }), false)
  assert.equal(shouldDrawWarehouse({ x: -73, y: 500 }), false)
  assert.equal(shouldDrawWarehouse({ x: 73, y: 500 }), false)
  assert.equal(shouldDrawWarehouse({ x: -550, y: 2950 }), false)
  assert.equal(shouldDrawWarehouse({ x: 550, y: 1540 }), false)
  assert.equal(shouldDrawWarehouse({ x: 2480, y: 770 }), false)
})

test('seat activity oracle • chess and crt chairs expose direct modal activity, plain chairs return null', () => {
  assert.deepEqual(seatActivity({ kind: 'chair', activity: 'chess' }), { kind: 'chess', label: 'Chess' })
  assert.deepEqual(seatActivity({ kind: 'chair', activity: 'crt' }), { kind: 'crt', label: 'Computer' })
  assert.equal(seatActivity({ kind: 'chair' }), null)
  assert.equal(seatActivity(null), null)
})

test('dual chess trim oracle • trims oldest history turns while preserving latest turns under 7500 bytes', () => {
  const table = tableStart()
  table.history = Array.from({ length: 180 }, (_, i) => ({
    actor: 'u-' + 'a'.repeat(32),
    at: 1700000000000 + i,
    kind: 'move',
    mode: 'chess',
    move: [i % 64, (i + 1) % 64],
  }))
  const rawBytes = new TextEncoder().encode(JSON.stringify(table)).length
  assert.ok(rawBytes > 7500)
  const trimmed = trimChessHistory(table, 7500)
  const trimmedBytes = new TextEncoder().encode(JSON.stringify(trimmed)).length
  assert.ok(trimmedBytes <= 7500)
  assert.deepEqual(trimmed.history.at(-1), table.history.at(-1))
  assert.ok(trimmed.history.length > 0 && trimmed.history.length < table.history.length)
  assert.deepEqual(trimChessHistory(chessStart(), 7500), chessStart())
})

test('chat channel oracle • prefix parsing, facing cone/radius, whisper no-bubble, and offscreen edge indicators', () => {
  assert.deepEqual(parseChatChannel('hello world'), { channel: 'say', text: 'hello world', explicit: false, prefixed: false })
  assert.deepEqual(parseChatChannel('/g hi all'), { channel: 'global', text: 'hi all', explicit: true, prefixed: true })
  assert.deepEqual(parseChatChannel('/r room only'), { channel: 'room', text: 'room only', explicit: true, prefixed: true })
  assert.deepEqual(parseChatChannel('/y hey over there'), { channel: 'yell', text: 'hey over there', explicit: true, prefixed: true })
  assert.deepEqual(parseChatChannel('/w psst'), { channel: 'whisper', text: 'psst', explicit: true, prefixed: true })
  assert.equal(CHAT_CHANNELS.whisper.bubble, false)
  assert.equal(CHAT_CHANNELS.say.bubble, true)
  assert.equal(CHAT_CHANNELS.yell.bubble, true)

  const roomFn = (x, y) => (x < 0 ? 'West' : 'East')
  const sp = { id: 'a', x: 0, y: 0, face: 1 }
  assert.equal(canHearMessage(sp, { id: 'b', x: 250, y: 0 }, 'say'), true)
  assert.equal(canHearMessage(sp, { id: 'b', x: -250, y: 0 }, 'say'), false)
  assert.equal(canHearMessage(sp, { id: 'b', x: -60, y: 0 }, 'say'), true) // close proximity
  assert.equal(canHearMessage(sp, { id: 'b', x: 700, y: 0 }, 'say'), false)
  assert.equal(canHearMessage(sp, { id: 'b', x: 700, y: 0 }, 'yell'), true)
  assert.equal(canHearMessage(sp, { id: 'b', x: 100, y: 0 }, 'whisper'), true)
  assert.equal(canHearMessage(sp, { id: 'b', x: 200, y: 0 }, 'whisper'), false)
  assert.equal(canHearMessage({ id: 'a', x: -10, y: 0 }, { id: 'b', x: 10, y: 0 }, 'room', { room: roomFn }), false)
  assert.equal(canHearMessage({ id: 'a', x: 10, y: 0 }, { id: 'b', x: 5000, y: 0 }, 'room', { room: roomFn }), true)
  assert.equal(canHearMessage({ id: 'a', x: -10, y: 0 }, { id: 'b', x: 5000, y: 0 }, 'global', { room: roomFn }), true)
  assert.equal(canHearMessage(sp, { id: 'a', x: 9999, y: 9999 }, 'whisper'), true)
  assert.equal(canHearMessage({ id: 'a', x: 0, y: 0, facing: 'n' }, { id: 'b', x: 0, y: -200 }, 'say'), true)
  assert.equal(canHearMessage({ id: 'a', x: 0, y: 0, facing: 'n' }, { id: 'b', x: 0, y: 200 }, 'say'), false)

  assert.equal(computeOffscreenIndicator({ x: 100, y: 100 }, 0, 0, 600, 400), null)
  const right = computeOffscreenIndicator({ x: 600, y: 0 }, 0, 0, 600, 400, 26)
  assert.equal(right.side, 'right')
  assert.ok(right.x > 250 && right.x < 300)
  const top = computeOffscreenIndicator({ x: 0, y: -500 }, 0, 0, 600, 400, 26)
  assert.equal(top.side, 'top')
  assert.ok(top.y < -150 && top.y > -200)

  const entryWithChannel = makeChatEntry({ id: 'u-1', name: 'Fox', text: 'psst', seq: 1, proof: 'p', timingKey: 'k', channel: 'whisper' })
  assert.equal(entryWithChannel.channel, 'whisper')
})

test('alcohol visual progression oracle • moderate boost, heavy blur/sway, reduced-motion calm badge', () => {
  const sober = alcoholStage(0, false)
  assert.equal(sober.tier, 'sober')
  assert.equal(sober.saturate, 1)
  assert.equal(sober.blurPx, 0)

  const mod = alcoholStage(0.28, false)
  assert.equal(mod.tier, 'moderate')
  assert.ok(mod.saturate > 1.15 && mod.brightness > 1)
  assert.equal(mod.blurPx, 0)
  assert.equal(mod.swayX, 0)

  const heavy = alcoholStage(0.85, false)
  assert.equal(heavy.tier, 'heavy')
  assert.ok(heavy.blurPx > 0.6 && heavy.swayX > 0 && heavy.swayY > 0)

  const reduced = alcoholStage(0.85, true)
  assert.equal(reduced.saturate, 1)
  assert.equal(reduced.brightness, 1)
  assert.equal(reduced.blurPx, 0)
  assert.equal(reduced.swayX, 0)
  assert.match(reduced.badge, /Steady view/)
})

test('history allowlist & same-origin parent oracle • dragWalk/gamepad prefs survive replay and same-origin iframe resolves account', async (t) => {
  const p = { x: 10, y: 20 }
  const prefs = {
    dragWalk: true,
    gamepadDeadzone: 0.25,
    gamepadSensitivity: 1.25,
    gamepadAction: 2,
    gamepadJump: 0,
    gamepadRun: 7,
  }
  const events = [
    sample('settings', prefs, p, 1, 1000, true),
    sample('settings', { gamepadAction: 99, gamepadDeadzone: 0.99 }, p, 2, 1001, true),
  ]
  const bytes = encodePage({ run: 'pad', events })
  const restored = decodeReplay(bytes, pageName('pad', events))
  assert.deepEqual(restored.frames[0].controls, prefs)
  assert.deepEqual(restored.frames[1].controls, prefs)

  const orig = ['location', 'window', 'fetch'].map((k) => [k, Object.getOwnPropertyDescriptor(globalThis, k)])
  t.after(() => {
    for (const [k, d] of orig) {
      if (d) Object.defineProperty(globalThis, k, d)
      else delete globalThis[k]
    }
  })
  const acct = 'u-' + '1'.repeat(64)
  globalThis.location = { search: '', origin: 'https://hotel.example' }
  globalThis.fetch = async () => ({ ok: true, json: async () => ({ account: acct }) })

  // Same-origin Launchpad iframe resolves account
  globalThis.window = { parent: { location: { origin: 'https://hotel.example' } } }
  assert.equal(await owner(), acct)

  // Cross-origin iframe throws on parent.location access -> falls back to guest
  const crossParent = {}
  Object.defineProperty(crossParent, 'location', { get() { throw new Error('cross-origin') } })
  globalThis.window = { parent: crossParent }
  assert.equal(await owner(), 'guest')

  // Mismatched origin iframe -> falls back to guest
  globalThis.window = { parent: { location: { origin: 'https://evil.example' } } }
  assert.equal(await owner(), 'guest')
})

test('goto deep-link oracle • parseGotoTarget validates safe IDs and locateCabinetByGameId prefers Arcade, falls back to Warehouse, and excludes secrets', () => {
  assert.equal(parseGotoTarget('?goto=asteroids'), 'asteroids')
  assert.equal(parseGotoTarget('?foo=1&goto=%20Sky-Courier%20'), 'sky-courier')
  assert.equal(parseGotoTarget(new URLSearchParams('goto=bricks')), 'bricks')
  assert.equal(parseGotoTarget('?goto='), null)
  assert.equal(parseGotoTarget(''), null)
  assert.equal(parseGotoTarget(null), null)
  for (const bad of ['../secret', 'a/b', 'has space', '__proto__', 'constructor', 'prototype', 'super', 'bad?query']) {
    assert.equal(parseGotoTarget(`?goto=${encodeURIComponent(bad)}`), null, `expected null for ${bad}`)
  }

  const hotelObjects = [
    { kind: 'cabinet', x: -1110, y: 1450, w: 62, h: 48, slot: 0, label: 'Bricks', game: { id: 'bricks', title: 'Bricks' } },
    { kind: 'cabinet', x: 550, y: 1200, w: 62, h: 48, slot: 99, label: 'Secret Backroom', game: { id: 'backroom-cab', title: 'Backroom Cab' } },
    { kind: 'cabinet', x: 2700, y: 400, w: 62, h: 48, slot: 98, label: 'Locked Office', game: { id: 'office-cab', title: 'Office Cab' } },
    { kind: 'cabinet', x: -900, y: 1000, w: 62, h: 48, secret: true, label: 'Hidden', game: { id: 'hidden-cab', title: 'Hidden Cab' } },
    { kind: 'locked', x: 2800, y: 585, w: 72, h: 14, label: 'Locked', game: { id: 'locked-door', title: 'Locked Door' } },
  ]
  const warehouseCatalog = [
    { id: 'bricks', title: 'Bricks' },
    ...Array.from({ length: 24 }, (_, i) => ({ id: `pad-${i}`, title: `Pad ${i}` })),
    { id: 'sokoban', title: 'Sokoban' },
    { id: 'hidden-wh', title: 'Hidden Warehouse', hidden: true },
  ]

  // Arcade match is preferred over Warehouse when present in both.
  const arc = locateCabinetByGameId('bricks', hotelObjects, warehouseCatalog)
  assert.ok(arc)
  assert.equal(arc.zone, 'arcade')
  assert.equal(arc.x, -1110)
  assert.equal(arc.y, 1450)
  assert.equal(arc.hint, 'Cabinet: Bricks · Arcade')

  // Warehouse fallback computes station and world coordinates.
  const wh = locateCabinetByGameId('sokoban', hotelObjects, warehouseCatalog)
  assert.ok(wh)
  assert.equal(wh.zone, 'warehouse')
  assert.equal(visibleWaypoint(wh,{y:2500}),false)
  assert.equal(visibleWaypoint(wh,{y:220}),false)
  assert.equal(visibleWaypoint(wh,{y:219}),true)
  assert.equal(visibleWaypoint(arc,{y:2500}),true)
  assert.ok(wh.station && Number.isFinite(wh.station.x) && Number.isFinite(wh.station.y))
  assert.ok(Number.isFinite(wh.x) && Number.isFinite(wh.y))
  assert.equal(wh.hint, `Warehouse ${wh.station.x}.${wh.station.y}`)

  // Pre-materialized warehouse object is also supported.
  const whObj = locateCabinetByGameId('custom-wh', [], [
    { kind: 'cabinet', station: { x: 1, y: 0 }, x: 1800, y: -300, game: { id: 'custom-wh', title: 'Custom WH' } },
  ])
  assert.ok(whObj)
  assert.equal(whObj.zone, 'warehouse')
  assert.equal(whObj.hint, 'Warehouse 1.0')
  assert.equal(whObj.x, 1800)
  assert.equal(whObj.y, -300)

  // Secret rooms, locked doors, hidden games, and invalid IDs never expose waypoints.
  for (const forbidden of ['backroom-cab', 'office-cab', 'hidden-cab', 'locked-door', 'hidden-wh', 'missing', '__proto__', 'super']) {
    assert.equal(locateCabinetByGameId(forbidden, hotelObjects, warehouseCatalog), null, `must exclude ${forbidden}`)
  }
})

test('cabinet replay oracle • Watch all runs URL only emitted for replay-capable non-pool games', () => {
  assert.equal(isReplayCapable({ id: 'rally' }), true)
  assert.equal(replayOverlayURL({ id: 'rally' }), '/try/player/replays/?app=rally&overlay=1')
  assert.equal(isReplayCapable({ id: 'driftline', hasReplayOverlay: true }), true)
  assert.equal(replayOverlayURL({ id: 'driftline', hasReplayOverlay: true }), '/try/player/replays/?app=driftline&overlay=1')
  assert.equal(isReplayCapable({ id: 'bricks', verified: true }), true)
  assert.equal(isReplayCapable({ id: 'pool', hasReplayOverlay: true }), false)
  assert.equal(replayOverlayURL({ id: 'super-backroom-pool', verified: true }), null)
  assert.equal(isReplayCapable({ id: 'notes' }), false)
  assert.equal(replayOverlayURL({ id: 'notes' }), null)
})

test('chatTiming oracle • discard() removes failed submits without corrupting prior entries (#28182)', () => {
  const timing = createChatTimestamps(() => 100)
  timing.markSubmit('ok-1', 10)
  timing.markEcho('ok-1', 35)
  timing.markSubmit('failed-2', 50)
  assert.equal(timing.latest()?.key, 'failed-2')
  timing.discard('failed-2')
  assert.equal(timing.get('failed-2'), null)
  assert.equal(timing.latest()?.key, 'ok-1')
  assert.equal(timing.summary()?.submitToEchoMs, 25)
  timing.discard('missing')
  assert.equal(timing.latest()?.key, 'ok-1')
})
