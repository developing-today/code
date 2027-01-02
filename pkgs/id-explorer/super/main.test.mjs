import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { applySkinState, bindDialogClose, createSuperBackHandler, fetchBootStore, formatRoomDeniedMessage, hydrateSkinMarks, makeChatEntry, nextShowPad, painterOrderY } from './main.mjs'
import { ROOM_REFUSAL_LABELS } from './places.mjs'
import { floor } from './floor.mjs'
import { near } from './play.mjs'
import { skin, tailor } from './wardrobe.mjs'
import * as marks from './marks.mjs'
import { createAvatarState, stepAvatar } from './engine/physics.mjs'
import { HOTEL_ROOMS, SOCCER_FIELDS, SOCCER_NETS, SOCCER_NET_COLLIDERS } from './engine/topology.mjs'
import { createBall, stepBall } from './engine/soccer-physics.mjs'
import { trajectory } from './atmosphere.mjs'
import { obstacleMap } from './world.mjs'
import { drawWarehouseItem, PIPE_ELBOW_R, PIPE_GLASS_W, PIPE_HEADER_OFFSET } from './tube.mjs'
import { resolveCabinetMediaTiers } from './cabinet.mjs'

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

test('main.mjs bindDialogClose oracle • native close event restores canvas focus without oncancel, avoids double clean/wake, and respects roomClosed/compose', () => {
  const makeHarness = ({ open = true, composeHidden = true, roomClosed = false } = {}) => {
    const listeners = new Map()
    const focusCalls = []
    const deferred = []
    let cleans = 0
    let wakes = 0
    let closes = 0
    let closedFlag = roomClosed
    const dialog = {
      open,
      addEventListener(type, fn) { listeners.set(type, fn) },
      close() { closes++; this.open = false },
    }
    const canvas = { focus(opts) { focusCalls.push(opts) } }
    const compose = { hidden: composeHidden }
    const api = bindDialogClose({
      dialog,
      canvas,
      compose,
      clean: () => cleans++,
      wake: () => wakes++,
      isRoomClosed: () => closedFlag,
      defer: (fn) => deferred.push(fn),
    })
    return {
      api,
      dialog,
      compose,
      focusCalls,
      deferred,
      counts: () => ({ cleans, wakes, closes, focuses: focusCalls.length }),
      fireNativeClose() { dialog.open = false; listeners.get('close')?.() },
      flushDeferred() { while (deferred.length) deferred.shift()() },
      setRoomClosed(v) { closedFlag = v },
    }
  }

  // 1) Native close event bypassing oncancel / close() runs clean(), focuses canvas, calls wake(), and queues refocus.
  const native = makeHarness({ open: true })
  native.fireNativeClose()
  assert.deepEqual(native.counts(), { cleans: 1, wakes: 1, closes: 0, focuses: 1 })
  assert.deepEqual(native.focusCalls[0], { preventScroll: true })
  native.flushDeferred()
  assert.equal(native.focusCalls.length, 2)
  assert.deepEqual(native.focusCalls[1], { preventScroll: true })

  // 2) Explicit close() followed by async close event runs clean() and wake() exactly once.
  const explicit = makeHarness({ open: true })
  explicit.api.close()
  assert.deepEqual(explicit.counts(), { cleans: 1, wakes: 1, closes: 1, focuses: 1 })
  explicit.fireNativeClose()
  assert.deepEqual(explicit.counts(), { cleans: 1, wakes: 1, closes: 1, focuses: 1 })
  explicit.flushDeferred()
  assert.equal(explicit.focusCalls.length, 3)

  // 3) Deferred refocus skips when chat compose is visible or dialog re-opened.
  const openAgain = makeHarness({ open: true })
  openAgain.fireNativeClose()
  openAgain.dialog.open = true
  openAgain.flushDeferred()
  assert.equal(openAgain.focusCalls.length, 1)

  const composing = makeHarness({ open: true, composeHidden: false })
  composing.fireNativeClose()
  composing.flushDeferred()
  assert.equal(composing.focusCalls.length, 0)

  const composingClose = makeHarness({ open: true, composeHidden: false })
  composingClose.api.close()
  composingClose.flushDeferred()
  assert.equal(composingClose.focusCalls.length, 0)

  // 4) roomClosed prevents focusing a hidden canvas both immediately and in deferred task.
  const closedRoom = makeHarness({ open: true, roomClosed: true })
  closedRoom.fireNativeClose()
  closedRoom.flushDeferred()
  assert.deepEqual(closedRoom.counts(), { cleans: 1, wakes: 1, closes: 0, focuses: 0 })

  // 5) Throwing clean() during close() must not poison closeHandled for the next native close.
  let throwClean = true
  const throwListeners = new Map()
  let throwCleans = 0
  let throwWakes = 0
  let throwCloses = 0
  const throwFocuses = []
  const throwDialog = {
    open: true,
    addEventListener(type, fn) { throwListeners.set(type, fn) },
    close() { throwCloses++; this.open = false },
  }
  const throwApi = bindDialogClose({
    dialog: throwDialog,
    canvas: { focus(opts) { throwFocuses.push(opts) } },
    compose: { hidden: true },
    clean: () => {
      throwCleans++
      if (throwClean) throw new Error('clean boom')
    },
    wake: () => throwWakes++,
    defer: () => {},
  })
  assert.throws(() => throwApi.close(), /clean boom/)
  assert.equal(throwDialog.open, true)
  assert.equal(throwCloses, 0)
  throwClean = false
  throwDialog.open = false
  throwListeners.get('close')?.()
  assert.equal(throwCleans, 2)
  assert.equal(throwWakes, 1)
  assert.equal(throwFocuses.length, 1)

  // 6) Double native close event runs clean() and wake() at most once per open cycle,
  //    and re-opening via showModal() starts a fresh cycle.
  const dblListeners = new Map()
  let dblCleans = 0
  let dblWakes = 0
  const dblFocuses = []
  const dblDialog = {
    open: true,
    addEventListener(type, fn) { dblListeners.set(type, fn) },
    showModal() { this.open = true },
    close() { this.open = false },
  }
  bindDialogClose({
    dialog: dblDialog,
    canvas: { focus(opts) { dblFocuses.push(opts) } },
    compose: { hidden: true },
    clean: () => dblCleans++,
    wake: () => dblWakes++,
    defer: () => {},
  })
  dblDialog.open = false
  dblListeners.get('close')?.()
  dblListeners.get('close')?.()
  assert.equal(dblCleans, 1)
  assert.equal(dblWakes, 1)
  assert.equal(dblFocuses.length, 1)
  dblDialog.showModal()
  dblDialog.open = false
  dblListeners.get('close')?.()
  assert.equal(dblCleans, 2)
  assert.equal(dblWakes, 2)
  assert.equal(dblFocuses.length, 2)
})

test('floor.mjs & play.mjs gate oracle • pitch gates use directional labels, tighten near() range to 64px, and paint breakroom open doorway trim', () => {
  const hotel = floor({ read: (k, f) => (k === 'breakroom' ? false : f) })
  const pitchGates = hotel.objects.filter((o) => o.kind === 'gate')
  assert.ok(pitchGates.length >= 3, 'expected at least 3 pitch gates')
  for (const g of pitchGates) {
    assert.notEqual(g.label, 'Gate', `gate ${g.key} must have a directional label`)
    if (g.key.endsWith('w')) assert.equal(g.label, 'West gate')
    if (g.key.endsWith('s')) assert.equal(g.label, 'South gate')
    if (g.key.endsWith('e')) assert.equal(g.label, 'East gate')
  }

  // Inside Arcade pitch directly in front of left goal (-1110, 560): 84px from gate2w edge (y=644) -> no gate prompt.
  const atLeftGoal = near({ x: -1110, y: 560 }, hotel.objects)
  assert.notEqual(atLeftGoal?.key, 'gate2w', 'standing at left goal must not trigger West gate prompt')

  // Walking beside gate2w (-1110, 600): 44px from gate2w edge -> West gate prompt.
  const besideWestGate = near({ x: -1110, y: 600 }, hotel.objects)
  assert.equal(besideWestGate?.key, 'gate2w')
  assert.equal(besideWestGate?.label, 'West gate')

  // Open vertical breakroom shutter (-72, 1310) renders subtle threshold trim instead of drawing nothing.
  const breakroom = hotel.objects.find((o) => o.key === 'breakroom')
  assert.ok(breakroom && breakroom.solid === false)
  const rects = []
  const ctx = {
    fillStyle: '',
    save() {},
    restore() {},
    translate() {},
    fillRect(x, y, w, h) { rects.push({ x, y, w, h, fill: this.fillStyle }) },
  }
  hotel.paint(ctx, breakroom)
  assert.ok(rects.length >= 5, 'open vertical breakroom shutter must render threshold mat and jamb trim')
  assert.ok(rects.some((r) => r.fill === '#ffd99966'), 'expected warm amber doorway threshold accent')
})

test('main.mjs painterOrderY oracle (#28294) • Backroom fridge sorts after South wall so lower closed handle stays unoccluded without shifting colliders', () => {
  const hotel = floor({ read: (_k, f) => f })
  const fridge = hotel.objects.find((o) => o.kind === 'fridge')
  const southWall = hotel.objects.find((o) => o.kind === 'wall' && o.w > o.h && o.y === 1840 && o.x - o.w / 2 < fridge.x && o.x + o.w / 2 > fridge.x)
  assert.ok(fridge && southWall)
  // Collider / walkability geometry stays strictly unchanged.
  assert.equal(fridge.x, 446)
  assert.equal(fridge.y, 1788)
  assert.equal(fridge.w, 76)
  assert.equal(fridge.h, 78)
  // Painter order places South wall before fridge, and Atrium actor south of the wall after both.
  const backroomActor = { id: 'p-br', x: 446, y: 1738 }
  const atriumActor = { id: 'p-at', x: 446, y: 1861 }
  const sorted = [fridge, southWall, backroomActor, atriumActor].sort((a, b) => painterOrderY(a) - painterOrderY(b))
  assert.deepEqual(sorted, [backroomActor, southWall, fridge, atriumActor])
  // Closed fridge handle spans world y=1773..1806, which extends below the South wall rim (1774).
  const rects = []
  const ctx = {
    fillStyle: '',
    save() {},
    restore() {},
    translate() {},
    fillRect(x, y, w, h) { rects.push({ x: fridge.x + x, y: fridge.y + y, w, h, fill: this.fillStyle }) },
  }
  hotel.paint(ctx, fridge)
  const handle = rects.find((r) => r.fill === '#fff0c4' && r.w === 6 && r.h === 33)
  assert.ok(handle, 'expected closed fridge handle')
  assert.ok(handle.y < 1774 && handle.y + handle.h > 1774, 'handle crosses South wall rim line so painterOrderY fix is required')
  assert.ok(painterOrderY(fridge) > painterOrderY(southWall), 'fridge must paint after South wall')
})

test('main.mjs fetchBootStore oracle • bypasses stale pre-auth /try/store/api preload after openDeviceSession or cross-tab sign-in while preserving preload win when signed in', async () => {
  const realId = 'u-' + 'a'.repeat(64)
  const guestActor = { id: 'u-' + '0'.repeat(64), guest: true, admin: false }
  const realActor = { id: realId, guest: false, admin: false }
  const listings = [{ id: 'bricks' }]

  // Chrome serves a preloaded URL from the preload whatever the cache mode, so only
  // a different URL reaches the server. Answer the plain URL with the stale body.
  const fresh = '/try/store/api?session=fresh'

  // 1. Fresh visit: openSession() mints cookie and returns true -> MUST bypass the preload.
  const calls1 = []
  const store1 = await fetchBootStore({
    canAutoSignIn: true,
    openSession: async () => true,
    fetchFn: async (url, opts) => {
      calls1.push({ url, cache: opts?.cache ?? 'default', credentials: opts?.credentials })
      return Response.json(url === fresh ? { actor: realActor, listings } : { actor: guestActor, listings })
    },
  })
  assert.deepEqual(store1.actor, realActor)
  assert.deepEqual(calls1, [{ url: fresh, cache: 'no-store', credentials: 'same-origin' }])

  // 2. Returning signed-in visit: openSession() returns false, preload already has realActor -> zero extra fetches.
  const calls2 = []
  const store2 = await fetchBootStore({
    canAutoSignIn: true,
    openSession: async () => false,
    fetchFn: async (url, opts) => {
      calls2.push({ url, cache: opts?.cache ?? 'default' })
      return Response.json({ actor: realActor, listings })
    },
  })
  assert.deepEqual(store2.actor, realActor)
  assert.deepEqual(calls2, [{ url: '/try/store/api', cache: 'default' }])

  // 3. Cross-tab race: openSession() returns false, preload was guest, /try/player/profile reports realId -> refetch no-store.
  const calls3 = []
  const store3 = await fetchBootStore({
    canAutoSignIn: true,
    openSession: async () => false,
    fetchFn: async (url, opts) => {
      calls3.push({ url, cache: opts?.cache ?? 'default' })
      if (url === '/try/player/profile') return Response.json({ id: realId })
      return Response.json(url === fresh ? { actor: realActor, listings } : { actor: guestActor, listings })
    },
  })
  assert.deepEqual(store3.actor, realActor)
  assert.deepEqual(calls3, [
    { url: '/try/store/api', cache: 'default' },
    { url: '/try/player/profile', cache: 'no-store' },
    { url: fresh, cache: 'no-store' },
  ])

  // 4. Cross-tab race where no-store refetch fails: preserve preload listings and never drop back to guest.
  const store4 = await fetchBootStore({
    canAutoSignIn: true,
    openSession: async () => false,
    fetchFn: async (url, opts) => {
      if (url === '/try/player/profile') return Response.json({ id: realId })
      if (url === fresh) throw new Error('timeout')
      return Response.json({ actor: guestActor, listings })
    },
  })
  assert.deepEqual(store4.actor, { id: realId, guest: false })
  assert.deepEqual(store4.listings, listings)

  // 5. Explicitly signed-out guest: profile returns { id: null } -> stay guest without refetching /try/store/api.
  const calls5 = []
  const store5 = await fetchBootStore({
    canAutoSignIn: true,
    openSession: async () => false,
    fetchFn: async (url, opts) => {
      calls5.push({ url, cache: opts?.cache ?? 'default' })
      if (url === '/try/player/profile') return Response.json({ id: null })
      return Response.json({ actor: guestActor, listings })
    },
  })
  assert.deepEqual(store5.actor, guestActor)
  assert.deepEqual(calls5, [
    { url: '/try/store/api', cache: 'default' },
    { url: '/try/player/profile', cache: 'no-store' },
  ])

  // 6. canAutoSignIn=false (http / framed): single default fetch, no session/profile calls.
  let opened6 = false
  const calls6 = []
  const store6 = await fetchBootStore({
    canAutoSignIn: false,
    openSession: async () => { opened6 = true; return true },
    fetchFn: async (url, opts) => {
      calls6.push({ url, cache: opts?.cache ?? 'default' })
      return Response.json({ actor: guestActor, listings })
    },
  })
  assert.equal(opened6, false)
  assert.deepEqual(store6.actor, guestActor)
  assert.deepEqual(calls6, [{ url: '/try/store/api', cache: 'default' }])
})

test('main.mjs wall occlusion & north chair split oracle • actors sort in front of vertical/horizontal walls and behind north-facing chair backrests', () => {
  const hotel = floor({ read: (_k, f) => f })
  const westWall = hotel.objects.find(o => o.kind === 'wall' && o.x === -1460)
  const eastWall = hotel.objects.find(o => o.kind === 'wall' && o.x === 3072)
  const horizWall = hotel.objects.find(o => o.kind === 'wall' && o.w > o.h && o.y === 2640)
  assert.ok(westWall && eastWall && horizWall)
  for (const py of [300, 1500, 2778, 4500]) {
    const walker = { id: 'p', x: -1440, y: py }
    assert.ok(painterOrderY(walker) > painterOrderY(westWall), `walker at y=${py} must sort after west wall`)
    assert.ok(painterOrderY(walker) > painterOrderY(eastWall), `walker at y=${py} must sort after east wall`)
  }
  assert.ok(painterOrderY({ id: 'n', x: -500, y: 2620 }) > painterOrderY(horizWall))
  assert.ok(painterOrderY({ id: 's', x: -500, y: 2660 }) > painterOrderY(horizWall))

  const chair = hotel.objects.find(o => o.kind === 'chair' && o.facing === 'n')
  assert.ok(chair)
  const base = { ...chair, _chairLayer: 'base', paintY: chair.y - 0.5 }
  const backrest = { ...chair, _chairLayer: 'backrest', paintY: chair.y + 1 }
  const seated = { id: 'sitter', x: chair.x, y: chair.y }
  const order = [backrest, seated, base].sort((a, b) => painterOrderY(a) - painterOrderY(b))
  assert.deepEqual(order, [base, seated, backrest], 'seated actor must draw after cushion base and before south backrest')

  const drawLayer = layer => {
    const rects = []
    const ctx = {
      fillStyle: '',
      save() {}, restore() {}, translate() {},
      fillRect(x, y, w, h) { rects.push({ x, y, w, h, fill: this.fillStyle }) },
    }
    hotel.paint(ctx, chair, { layer })
    return rects
  }
  const baseRects = drawLayer('base')
  const backRects = drawLayer('backrest')
  assert.ok(baseRects.length > 0 && backRects.length > 0)
  assert.ok(backRects.length < drawLayer(undefined).length, 'backrest layer draws only foreground backrest')
})

test('F20 Super HUD #pad-toggle oracle • nextShowPad cycles auto -> on -> off -> auto and button exists in super/index.html', () => {
  assert.equal(nextShowPad('auto'), 'on')
  assert.equal(nextShowPad('on'), 'off')
  assert.equal(nextShowPad('off'), 'auto')
  assert.equal(nextShowPad(undefined), 'on')
  const html = readFileSync(new URL('./index.html', import.meta.url), 'utf8')
  assert.match(html, /<button[^>]*type="button"[^>]*id="pad-toggle"/)
  assert.match(html, /rel="modulepreload"\s+href="\.\.\/player\/virtual-stick\.mjs"/)
})

test('Back oracle • dismiss the top cabinet layer only, then close the game', () => {
  for (const withTools of [false, true]) {
    const stack = ['game', ...(withTools ? ['tools'] : []), 'scores', 'replay']
    const remove = layer => () => assert.equal(stack.pop(), layer)
    const dialog = {
      open: true,
      querySelector(selector) {
        if (selector === '.cabinet-replay-sheet' && stack.includes('replay'))
          return { querySelector: () => ({ click: remove('replay') }) }
        if (selector === '.cabinet-scores' && stack.includes('scores')) return {}
        if (selector.includes('.cabinet-scores-toggle')) return { click: remove('scores') }
        if (selector.includes('.cabinet-tools') && stack.includes('tools'))
          return { click: remove('tools'), focus() {} }
        return null
      },
    }
    const back = createSuperBackHandler({ dialog, closeDialog: remove('game') })
    for (let remaining = stack.length; remaining > 0; remaining--) {
      assert.equal(back(), true)
      assert.equal(stack.length, remaining - 1)
    }
  }
})

test('F2 soccer pitch back wall depth sorting oracle • players north/outside render behind pitch rail, players south/inside render in front', () => {
  const hotel = floor({ read: (_k, f) => f })
  const backWall = hotel.objects.find((o) => o.kind === 'rail' && o.w > o.h && o.y === 1590 && o.x === 2470)
  assert.ok(backWall, 'expected pitch 1 north/back horizontal rail at y=1590')
  assert.equal(painterOrderY(backWall), backWall.y)
  const outsideActor = { id: 'out', x: 2470, y: 1575 }
  const insideActor = { id: 'in', x: 2470, y: 1605 }
  assert.ok(painterOrderY(outsideActor) < painterOrderY(backWall), 'outside/north player must paint behind pitch back wall')
  assert.ok(painterOrderY(insideActor) > painterOrderY(backWall), 'inside/south player must paint in front of pitch back wall')
})

test('F3 overhead tube gating oracle • main.mjs only calls tube.drawOverhead when tube.riding() is true', () => {
  const src = readFileSync(new URL('./main.mjs', import.meta.url), 'utf8')
  const match = src.match(/if\(([^\n]*)\)tube\.drawOverhead\?\.\(ctx,x,y,w,h\)/)
  assert.ok(match, 'expected gated tube.drawOverhead call in main.mjs')
  const cond = match[1].replace(/\s+/g, '')
  assert.equal(cond, 'showWarehouse&&tube.riding()', 'drawOverhead must only run when showWarehouse && tube.riding()')
})

test('W1 R1.01/R1.02 oracle • Pitch C FieldC tile coords, net/net_panel painterOrderY, avatar-vs-net_panel blocking, and soft ball-vs-net bounce', () => {
  // 1. FieldC and net_c_west / net_c_east live inside Arcade (0..18 x 0..22).
  const arcade = HOTEL_ROOMS.Arcade
  const fc = SOCCER_FIELDS.FieldC
  assert.ok(fc.x >= arcade.x && fc.x + fc.w <= arcade.x + arcade.w, 'FieldC x bounds inside Arcade')
  assert.ok(fc.y >= arcade.y && fc.y + fc.h <= arcade.y + arcade.h, 'FieldC y bounds inside Arcade')
  const netCW = SOCCER_NETS.find((n) => n.id === 'net_c_west')
  const netCE = SOCCER_NETS.find((n) => n.id === 'net_c_east')
  assert.ok(netCW && netCE, 'FieldC west & east nets must exist')
  for (const net of [netCW, netCE]) {
    assert.ok(net.x >= arcade.x && net.x + net.w <= arcade.x + arcade.w, `${net.id} x inside Arcade`)
    assert.ok(net.y >= arcade.y && net.y + net.h <= arcade.y + arcade.h, `${net.id} y inside Arcade`)
  }

  // 2. Depth sorting on Pitch C & all pitches: net roof paints OVER inside players; net_panel back paints BEHIND inside players and OVER north/outside players.
  const hotel = floor({ read: (_k, f) => f })
  const netCWest = hotel.objects.find((o) => o.kind === 'net' && o.id === 'net_c_west')
  const backCWest = hotel.objects.find((o) => o.kind === 'net_panel' && o.id === 'net_c_west_back')
  assert.ok(netCWest && backCWest, 'expected Pitch C net and net_panel back in floor objects')
  const insideGoalActor = { id: 'inside', x: netCWest.x, y: netCWest.y }
  const northOutsideActor = { id: 'north', x: backCWest.x, y: backCWest.y - backCWest.h / 2 - 12 }
  const southOutsideActor = { id: 'south', x: netCWest.x, y: netCWest.y + netCWest.h / 2 + 12 }
  assert.ok(painterOrderY(insideGoalActor) < painterOrderY(netCWest), 'net roof/crossbar must sort in front of player inside goal')
  assert.ok(painterOrderY(southOutsideActor) > painterOrderY(netCWest), 'player south of goal must sort in front of net roof')
  assert.ok(painterOrderY(northOutsideActor) < painterOrderY(backCWest), 'player north/outside must sort behind net_panel back')
  assert.ok(painterOrderY(insideGoalActor) > painterOrderY(backCWest), 'player inside goal must sort in front of net_panel back')

  // 3. Server-side obstacleMap blocks avatars walking into net_panel.
  const blocked = obstacleMap((_k, f) => f, hotel.objects)
  assert.equal(blocked({ x: backCWest.x, y: backCWest.y }), true, 'world obstacleMap must block net_panel')

  // 4. Engine physics blocks avatars solidly against net_panel (even when jumping).
  const panel = SOCCER_NET_COLLIDERS.find((c) => c.id === 'net_a_west_back')
  assert.ok(panel, 'expected net_a_west_back collider')
  let avatar = createAvatarState({ x: panel.x + panel.w + 0.36, y: panel.y + panel.h / 2, z: 0 })
  for (let i = 0; i < 30; i++) {
    avatar = stepAvatar(avatar, { dx: -1, dy: 0 }, { getColliders: () => [panel] }, 1 / 60).avatar
  }
  assert.ok(avatar.x >= panel.x + panel.w, 'avatar must not pass through net_panel back')

  // 5. Soccer physics ball collides softly with net mesh (never hard-wall wall_bounce on net_panel).
  const netA = SOCCER_NETS.find((n) => n.id === 'net_a_west')
  let ball = createBall('b1', netA.mouthX + 0.2, netA.y + netA.h / 2, 0.2, {
    room: 'BigRoom',
    vx: -6.0,
    vy: 0,
    vz: 0,
  })
  const allEvents = []
  for (let i = 0; i < 40; i++) {
    const res = stepBall(ball, { getColliders: () => SOCCER_NET_COLLIDERS, getNets: () => SOCCER_NETS }, 1 / 60)
    ball = res.ball
    allEvents.push(...res.events)
  }
  assert.ok(allEvents.some((e) => e.type === 'goal' && e.netId === 'net_a_west'), 'ball must enter goal mouth and score')
  assert.ok(!allEvents.some((e) => e.type === 'wall_bounce' && e.kind === 'net_panel'), 'ball must never hard-wall bounce off net_panel')

  // 6. Atmosphere trajectory excludes net_panel so soft 0.27 damping applies instead of hard 0.78 bounce.
  const netBWest = hotel.objects.find((o) => o.kind === 'net' && o.id === 'net_b_west')
  assert.ok(netBWest, 'expected Pitch B west net')
  const traj = trajectory(
    { x: netBWest.x + netBWest.w / 2 + 12, y: netBWest.y, z: 4, vx: -500, vy: 0, vz: 0 },
    hotel.objects
  )
  const bounced = traj.frames.find((f) => f.vx > 0)
  assert.ok(bounced, 'ball should bounce off soft net back')
  assert.ok(bounced.vx < 220, `expected soft net bounce (~0.27 damping, got vx=${bounced.vx})`)
})

test('W1 R1.03/R1.04/R4.21-R4.23 oracle • tube walking collar, drop westbound bend + fallback, mediaTiers resize, and single terminal hotkey', () => {
  const makeCtx = (withArc = true) => {
    const arcs = [], rects = [], ovals = []
    return {
      arcs, rects, ovals,
      save() {}, restore() {}, translate() {}, rotate() {}, scale() {},
      beginPath() {}, moveTo() {}, lineTo() {}, fill() {}, stroke() {}, fillText() {},
      fillRect(x, y, w, h) { rects.push({ x, y, w, h, fill: this.fillStyle }) },
      ellipse(x, y, rx, ry) { ovals.push({ x, y, rx, ry, fill: this.fillStyle }) },
      ...(withArc ? { arc(cx, cy, r, a0, a1, ccw) { arcs.push({ cx, cy, r, a0, a1, ccw }) } } : {}),
    }
  }
  // Walking (showOverhead: false) suppresses 90-degree ceiling elbow and draws outer #132f4399 riser stroke.
  const walkCtx = makeCtx(true)
  drawWarehouseItem(walkCtx, { kind: 'tube', x: 0, y: 0, w: 64, h: 46 }, { showOverhead: false })
  assert.equal(walkCtx.arcs.length, 0, 'walking tube must not draw floating ceiling elbow')
  assert.ok(walkCtx.rects.some((r) => r.w === PIPE_GLASS_W + 6 && r.fill === '#132f4399'), 'vertical riser must include #132f4399 outer stroke')

  // Drop westbound bend (dir: -1) and non-arc rect fallback.
  const westCtx = makeCtx(true)
  drawWarehouseItem(westCtx, { kind: 'drop', x: 0, y: 124, w: 64, h: 40, dir: -1, station: { x: 1, y: 0 } }, { showOverhead: true })
  assert.ok(westCtx.arcs.some((a) => a.cx === -PIPE_ELBOW_R && a.ccw === true), 'westbound drop must bend left')
  const noArcCtx = makeCtx(false)
  drawWarehouseItem(noArcCtx, { kind: 'drop', x: 0, y: 124, w: 64, h: 40, station: { x: 0, y: 0 } }, { showOverhead: true })
  assert.ok(noArcCtx.rects.some((r) => r.h === PIPE_GLASS_W && r.fill === '#a7ffff24'), 'drop must have non-arc rect fallback')

  // resolveCabinetMediaTiers reads mediaTiers and emits /try/media/resize for screenshot.
  const tiers = resolveCabinetMediaTiers({
    id: 'vault',
    screenshot: '/try/store/screenshots/vault.png',
    mediaTiers: { thumb32: '/try/store/cabinet-icons/vault-32.png' },
  }, 'https://developing.today')
  assert.equal(tiers.thumb32, '/try/store/cabinet-icons/vault-32.png')
  assert.equal(tiers.mid64, '/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fvault.png&w=64')
  assert.equal(tiers.hi128, '/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fvault.png&w=128')

  // Single keydown listener for Uber terminal in main.mjs (no double toggle).
  const mainSrc = readFileSync(new URL('./main.mjs', import.meta.url), 'utf8')
  const hotkeyBindings = mainSrc.match(/__idSuperUberHotkeyBound\s*=\s*true/g) || []
  assert.equal(hotkeyBindings.length, 1, 'main.mjs must bind the Uber terminal hotkey exactly once')
  assert.ok(mainSrc.includes("game.id==='forums'||game.id==='phpbb'"), 'main.mjs must route canonical forums id')
  assert.ok(mainSrc.includes("startPlayerPresence({appId:'super'})"), 'main.mjs must start player presence for super')
  assert.ok(
    mainSrc.includes('demoGif,demoMp4,demoFrames,mediaTiers'),
    'main.mjs must forward demoGif, demoMp4, demoFrames, and mediaTiers from store.listings into Super catalog',
  )
})


