import { test } from 'node:test'
import assert from 'node:assert/strict'
import { catalog } from './play.mjs'
import { cabinetURL } from './cabinet.mjs'
import { selectGames, arcadeRefresh } from './curation.mjs'
import { floor } from './floor.mjs'
import { warehouse, drawWarehouseItem, WAREHOUSE_W, WAREHOUSE_H } from './tube.mjs'
import { SuperWorld } from './world.mjs'
import { locateCabinetByGameId } from './main.mjs'
import {
  createPlacementState,
  placeNextCabinet,
  moveCabinetManual,
  getFamilyAccentColor,
  worldToStation,
} from './warehouse-placement.mjs'

test('F5 oracle • web-published apps, cartridges, and safe external https:// URLs pass while XSS/unsafe URLs are rejected', () => {
  const listings = [
    { id: 'repo-game', namespace: 'id', title: 'Repo Game', launch: '/try/player/?app=repo-game', category: 'game', surface: 'screen' },
    { id: 'web-game', namespace: 'u-abc123', origin: 'web', title: 'Web Game', launch: 'https://arcade.example.org/play', category: 'game', surface: 'screen' },
    { id: 'group-cart', namespace: 'g-team1', origin: 'web', title: 'Group NES Cart', kind: 'cartridge', systemId: 'nes', category: 'game' },
    { id: 'pkg-app', namespace: 'u-abc123', origin: 'web', title: 'Package App', package: true },
    { id: 'xss-web', namespace: 'u-abc123', title: 'XSS', launch: 'javascript:alert(1)' },
    { id: 'data-web', namespace: 'u-abc123', title: 'Data', launch: 'data:text/html,<h1>x</h1>' },
    { id: 'http-web', namespace: 'u-abc123', title: 'HTTP', launch: 'http://insecure.example.org/app' },
    { id: 'creds-web', namespace: 'u-abc123', title: 'Creds', launch: 'https://user:pass@example.org/app' },
    { id: 'repo-cross', namespace: 'id', title: 'Repo Cross', launch: 'https://elsewhere.example.org/app' },
    { id: 'hidden-web', namespace: 'u-abc123', title: 'Hidden', launch: 'https://ok.example.org/app', hidden: true },
  ]
  const built = catalog(listings)
  const ids = built.map(g => g.id)
  assert.ok(ids.includes('repo-game'))
  assert.ok(ids.includes('web-game'))
  assert.ok(ids.includes('group-cart'))
  assert.ok(ids.includes('pkg-app'))
  for (const rejected of ['xss-web', 'data-web', 'http-web', 'creds-web', 'repo-cross', 'hidden-web']) {
    assert.ok(!ids.includes(rejected), `expected ${rejected} to be rejected`)
  }
  const cart = built.find(g => g.id === 'group-cart')
  assert.equal(cart.launch, '/try/system/?system=nes&cartridge=group-cart')
  const pkg = built.find(g => g.id === 'pkg-app')
  assert.equal(pkg.launch, '/try/store/?app=pkg-app')

  // cabinetURL oracle
  const origin = 'https://launchpad.example.org'
  const webUrl = cabinetURL({ id: 'web-game', namespace: 'u-abc123', launch: 'https://arcade.example.org/play?level=2' }, origin)
  assert.equal(webUrl?.href, 'https://arcade.example.org/play?level=2')
  assert.equal(cabinetURL({ id: 'unscoped', launch: 'https://arcade.example.org/play' }, origin), null)
  assert.equal(cabinetURL({ id: 'repo', namespace: 'id', launch: 'https://arcade.example.org/play' }, origin), null)
  assert.equal(cabinetURL({ id: 'web-http', namespace: 'u-abc123', launch: 'http://arcade.example.org/play' }, origin), null)
  assert.equal(cabinetURL({ id: 'web-js', namespace: 'u-abc123', launch: 'javascript:alert(1)' }, origin), null)
  assert.equal(cabinetURL({ id: 'web-creds', namespace: 'u-abc123', launch: 'https://a:b@arcade.example.org/' }, origin), null)

  // curation.mjs selectGames accepts web-published https:// game
  const curated = selectGames(built, ['web-game'])
  assert.ok(curated.some(g => g.id === 'web-game'), 'web-published https:// game should be eligible for curation')
})

test('F6 oracle • removing or hiding a pinned app does not shift registryIndex of downstream cabinets', () => {
  const baseListings = [
    { id: 'driftline', namespace: 'id', title: 'Driftline', launch: '/try/live/' },
    { id: 'asteroids', namespace: 'id', title: 'Asteroids', launch: '/try/player/?app=asteroids' },
    { id: 'bricks', namespace: 'id', title: 'Bricks', launch: '/try/player/?app=bricks' },
    { id: 'chess', namespace: 'id', title: 'Chess', launch: '/try/player/?app=chess' },
  ]
  const full = catalog(baseListings)
  const bricksBefore = full.find(g => g.id === 'bricks')
  const chessBefore = full.find(g => g.id === 'chess')
  assert.ok(Number.isInteger(bricksBefore.registryIndex))
  assert.ok(Number.isInteger(chessBefore.registryIndex))

  // Hide asteroids (upstream of bricks and chess)
  const withHidden = catalog(baseListings.map(x => x.id === 'asteroids' ? { ...x, hidden: true } : x))
  assert.equal(withHidden.find(g => g.id === 'asteroids'), undefined)
  assert.equal(withHidden.find(g => g.id === 'bricks').registryIndex, bricksBefore.registryIndex)
  assert.equal(withHidden.find(g => g.id === 'chess').registryIndex, chessBefore.registryIndex)
})

test('F7 oracle • tube.mjs renders persisted placements by physical worldPos station, supports non-slot offsets, sparse props, carried hiding, and family accents', () => {
  let state = createPlacementState()
  const r1 = placeNextCabinet(state, { id: 'nes-hero', title: 'NES Hero', kind: 'cartridge', vmFamily: 'nes', origin: 'repo' }, { timestamp: '2026-01-01T00:00:00.000Z' })
  state = r1.state
  const r2 = placeNextCabinet(state, { id: 'web-indie', title: 'Web Indie', kind: 'roc', origin: 'web' }, { timestamp: '2026-01-01T00:00:01.000Z' })
  state = r2.state

  // Manually drop nes-hero across a station boundary to station (2, 1) at a non-slot worldPos
  const targetWx = 2 * WAREHOUSE_W + 310
  const targetWy = -1 * WAREHOUSE_H - 220
  const moved = moveCabinetManual(state, 'nes-hero', {
    worldPos: { x: targetWx, y: targetWy },
    actor: 'admin',
    reason: 'admin-pickup-drop',
    timestamp: '2026-01-01T00:00:02.000Z',
  })
  state = moved.state

  // Verify original slot was preserved even though physical worldPos moved to (2, 1)
  assert.deepEqual(moved.placement.slot, r1.placement.slot)
  assert.deepEqual(worldToStation(moved.placement.worldPos.x, moved.placement.worldPos.y), { x: 2, y: 1 })

  const placements = Object.values(state.placements)
  const wh = warehouse({
    player: { x: targetWx, y: targetWy, name: 'Admin' },
    catalog: [
      { id: 'nes-hero', title: 'NES Hero', kind: 'cartridge', vmFamily: 'nes', origin: 'repo' },
      { id: 'web-indie', title: 'Web Indie', kind: 'roc', origin: 'web' },
    ],
    cabinetPlacements: placements,
    people: () => [],
    local: (_k, d) => d,
    save: () => {},
    online: () => true,
    say: () => {},
    sound: () => {},
    launch: () => {},
    close: () => {},
    onClose: () => {},
    panel: () => ({}),
  })

  const objsAtTarget = wh.objects(targetWx, targetWy)
  const nesCab = objsAtTarget.find(o => o.kind === 'cabinet' && o.game?.id === 'nes-hero')
  assert.ok(nesCab, 'shifted cabinet must render at its physical worldPos station (2, 1)')
  assert.equal(nesCab.x, targetWx)
  assert.equal(nesCab.y, targetWy)
  assert.equal(nesCab.familyAccent, getFamilyAccentColor({ kind: 'cartridge', vmFamily: 'nes', origin: 'repo' }))
  assert.ok(Math.abs(nesCab.slotOffset.dx) > 1 || Math.abs(nesCab.slotOffset.dy) > 1)

  // Verify drawWarehouseItem paints the family accent and amber offset pip without throwing
  const fills = []
  const fakeCtx = {
    save() {}, restore() {}, translate() {}, beginPath() {}, ellipse() {}, fill() {},
    set fillStyle(v) { this._fs = v }, get fillStyle() { return this._fs },
    fillRect(x, y, w, h) { fills.push({ x, y, w, h, color: this._fs }) },
    fillText() {},
  }
  drawWarehouseItem(fakeCtx, nesCab)
  assert.ok(fills.some(f => f.color === nesCab.familyAccent), 'must paint family accent color')
  assert.ok(fills.some(f => f.color === '#ffbe55'), 'must paint amber indicator pip for unsynced non-slot cabinet')

  // Hiding carried cabinet via setCarried
  wh.setCarried(new Map([['u-admin', 'nes-hero']]))
  const afterCarry = wh.objects(targetWx, targetWy)
  assert.equal(afterCarry.find(o => o.kind === 'cabinet' && o.game?.id === 'nes-hero'), undefined)

  // Restoring after carry cleared
  wh.setCarried(new Map())
  const afterDrop = wh.objects(targetWx, targetWy)
  assert.ok(afterDrop.find(o => o.kind === 'cabinet' && o.game?.id === 'nes-hero'))
})

test('F8 & F9 SuperWorld DO oracle • dedicated SQLite tables (>8 KiB), admin-only WS ops, pickup->drop->sync-registration, disconnect cleanup, shuffle, and custom 24-slot Arcade layout', async t => {
  const sqlite = await import('node:sqlite').catch(() => null)
  if (!sqlite) return t.skip('Requires built-in sqlite')
  const db = new sqlite.DatabaseSync(':memory:')
  t.after(() => db.close())

  const sql = { exec: (query, ...args) => db.prepare(query).all(...args) }
  const visitors = []
  const ctx = { storage: { sql, transactionSync: fn => fn() }, getWebSockets: () => visitors }
  const world = new SuperWorld(ctx)

  function makeSocket(player, { rootAdmin = false } = {}) {
    let data = { player, user: player.id, tokens: 35, at: Date.now(), ...(rootAdmin ? { rootAdmin: true } : {}) }
    const ws = {
      packets: [],
      readyState: 1,
      deserializeAttachment: () => structuredClone(data),
      serializeAttachment: x => { data = structuredClone(x) },
      send: x => ws.packets.push(JSON.parse(x)),
      close() { this.readyState = 3 },
    }
    visitors.push(ws)
    return ws
  }

  const adminId = 'u-' + 'a'.repeat(32)
  const guestId = 'u-' + 'b'.repeat(32)
  const adminWs = makeSocket({ x: 0, y: 0, id: adminId }, { rootAdmin: true })
  const guestWs = makeSocket({ x: 50, y: 0, id: guestId }, { rootAdmin: false })

  let reqId = 1
  async function sendAdmin(ws, payload) {
    const request = reqId++
    await world.webSocketMessage(ws, JSON.stringify({ type: 'admin', request, ...payload }))
    return ws.packets.find(m => m.type === 'admin' && m.request === request)
  }

  // 1. Non-admin is strictly rejected on every warehouse/arcade admin op
  for (const op of ['cabinet-list', 'cabinet-pickup', 'cabinet-drop', 'cabinet-sync-registration', 'warehouse-shuffle', 'arcade-layout-set']) {
    const denied = await sendAdmin(guestWs, { op, cabinetId: 'bricks', x: 0, y: 0 })
    assert.equal(denied.error, 'Admin access required', `non-admin must be rejected on ${op}`)
  }

  // 2. Bulk seed > 8 KiB of placements via /internal/cabinets/sync (proving dedicated SQLite table bypasses 8 KiB fixtures cap)
  let seedState = createPlacementState()
  for (let i = 0; i < 60; i++) {
    const kind = i % 3 === 0 ? 'cartridge' : 'roc'
    const vmFamily = kind === 'cartridge' ? (i % 2 === 0 ? 'nes' : 'gb') : null
    const res = placeNextCabinet(seedState, {
      id: `game-${i}`,
      title: `Game ${i}`,
      kind,
      vmFamily,
      origin: i % 5 === 0 ? 'web' : 'repo',
    }, { timestamp: '2026-01-01T00:00:00.000Z' })
    seedState = res.state
  }
  const bulkList = Object.values(seedState.placements)
  assert.ok(JSON.stringify(bulkList).length > 8192, 'test dataset must exceed 8 KiB fixtures cap')
  const syncRes = await world.fetch(new Request('https://super.internal/internal/cabinets/sync', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ placements: bulkList }),
  }))
  assert.equal(syncRes.status, 200)
  const syncBody = await syncRes.json()
  assert.equal(syncBody.ok, true)
  assert.equal(syncBody.count, 60)
  assert.equal(db.prepare('SELECT COUNT(*) AS n FROM fixtures').get().n, 0, 'placements must NEVER be stored in fixtures table')

  // 3. Pickup -> Drop (keeping original slot) -> Sync Registration (bit-exact worldPos preserved)
  const targetId = 'game-0'
  const origSlot = seedState.placements[targetId].slot

  const pickRes = await sendAdmin(adminWs, { op: 'cabinet-pickup', cabinetId: targetId })
  assert.equal(pickRes.ok, true)
  assert.ok(guestWs.packets.some(m => m.type === 'cabinet-carry' && m.actor === adminId && m.cabinetId === targetId))

  const nullDrop = await sendAdmin(adminWs, { op: 'cabinet-drop', cabinetId: targetId, x: null, y: null })
  assert.equal(nullDrop.error, 'Drop coordinates must be inside the Warehouse', 'cabinet-drop must reject null coordinates instead of coercing to 0')
  const emptyStrDrop = await sendAdmin(adminWs, { op: 'cabinet-drop', cabinetId: targetId, x: '', y: '' })
  assert.equal(emptyStrDrop.error, 'Drop coordinates must be inside the Warehouse', 'cabinet-drop must reject empty-string coordinates instead of coercing to 0')

  const dropX = 2 * WAREHOUSE_W + 412.5
  const dropY = -1 * WAREHOUSE_H - 275.25
  const dropRes = await sendAdmin(adminWs, { op: 'cabinet-drop', cabinetId: targetId, x: dropX, y: dropY })
  assert.equal(dropRes.ok, true)
  assert.deepEqual(dropRes.placement.slot, origSlot, 'cabinet-drop must keep original slot until Sync Registration')
  assert.deepEqual(dropRes.placement.worldPos, { x: dropX, y: dropY })
  assert.equal(dropRes.historyEntry.reason, 'admin-pickup-drop')
  assert.ok(guestWs.packets.some(m => m.type === 'cabinet-update' && m.placement.id === targetId && m.clearedCarry === adminId))

  const regRes = await sendAdmin(adminWs, { op: 'cabinet-sync-registration', cabinetId: targetId })
  assert.equal(regRes.ok, true)
  assert.equal(regRes.placement.worldPos.x, dropX, 'sync-registration must preserve worldPos.x bit-for-bit')
  assert.equal(regRes.placement.worldPos.y, dropY, 'sync-registration must preserve worldPos.y bit-for-bit')
  assert.equal(regRes.placement.slot.x, 2, 'sync-registration should assign closest valid slot in station (2, 1)')
  assert.equal(regRes.placement.slot.y, 1)
  assert.equal(regRes.historyEntry.reason, 'sync-registration')

  // 4. History ledger records both admin-pickup-drop and sync-registration
  const histRes = await sendAdmin(adminWs, { op: 'cabinet-history', cabinetId: targetId })
  assert.equal(histRes.ok, true)
  assert.deepEqual(histRes.history.map(h => h.reason), ['admin-pickup-drop', 'sync-registration'])

  // 5. Disconnect carry cleanup
  const pick2 = await sendAdmin(adminWs, { op: 'cabinet-pickup', cabinetId: 'game-1' })
  assert.equal(pick2.ok, true)
  const adminWs2 = makeSocket({ x: 0, y: 0, id: 'u-' + 'c'.repeat(32) }, { rootAdmin: true })
  world.webSocketClose(adminWs, 1001)
  assert.ok(guestWs.packets.some(m => m.type === 'cabinet-carry' && m.actor === adminId && m.cabinetId === null), 'disconnect must clear carry and broadcast')

  // 6. Shuffle warehouse
  const shufRes = await sendAdmin(adminWs2, { op: 'warehouse-shuffle', mode: 'nudge', cycles: 1, seed: 'test-seed' })
  assert.equal(shufRes.ok, true)
  assert.equal(shufRes.count, 60)

  // 7. Custom 24-slot Arcade layout persists across DO restart and applies in curation.mjs + floor.mjs
  const customSlots = new Array(24).fill(null)
  customSlots[0] = 'chess'
  customSlots[5] = 'bricks'
  const layoutRes = await sendAdmin(adminWs2, { op: 'arcade-layout-set', slots: customSlots })
  assert.equal(layoutRes.ok, true)
  assert.equal(layoutRes.slots[0], 'chess')
  assert.equal(layoutRes.slots[5], 'bricks')
  assert.ok(guestWs.packets.some(m => m.type === 'arcade-layout' && m.slots[0] === 'chess'))

  // Restart SuperWorld on same SQLite DB and verify persistence
  const restarted = new SuperWorld(ctx)
  assert.equal(restarted._listCabinetPlacements().length, 60)
  assert.equal(restarted._getArcadeLayout()[0], 'chess')
  assert.equal(restarted._getArcadeLayout()[5], 'bricks')

  // Verify curation.mjs + floor.mjs apply custom 24-slot ordering without duplicates
  const extraGames = ['extra-a', 'extra-b', 'extra-c'].map(id => ({
    namespace: 'id', surface: 'screen', category: 'game', id, title: id, launch: `/try/player/?app=${id}`,
  }))
  const cat = [...catalog([]), ...extraGames]
  const selected = selectGames(cat, null, [], customSlots)
  assert.equal(selected.length, 24)
  assert.equal(selected[0].id, 'chess')
  assert.equal(selected[5].id, 'bricks')
  assert.equal(new Set(selected.map(g => g.id)).size, 24)

  const fl = floor({ catalog: cat, arcadeLayout: customSlots })
  const arcadeCabs = fl.objects.filter(o => o.kind === 'cabinet')
  assert.equal(arcadeCabs.length, 24)
  assert.equal(arcadeCabs.find(o => o.slot === 0).game.id, 'chess')
  assert.equal(arcadeCabs.find(o => o.slot === 5).game.id, 'bricks')

  let liveLayout = null
  const refresh = arcadeRefresh({ catalog: cat, objects: arcadeCabs, read: () => null, readArcadeLayout: () => liveLayout }, [])
  assert.equal(refresh(), true)
  assert.equal(arcadeCabs.find(o => o.slot === 0).game.id, 'rally')
  liveLayout = customSlots
  assert.equal(refresh(), true)
  assert.equal(arcadeCabs.find(o => o.slot === 0).game.id, 'chess')
  assert.equal(arcadeCabs.find(o => o.slot === 5).game.id, 'bricks')

  // 8. Cross-admin cabinet-drop clears another admin's carry entry and broadcasts release
  const adminAId = 'u-' + 'd'.repeat(32)
  const adminAWs = makeSocket({ x: 0, y: 0, id: adminAId }, { rootAdmin: true })
  const pickCross = await sendAdmin(adminAWs, { op: 'cabinet-pickup', cabinetId: 'game-2' })
  assert.equal(pickCross.ok, true)
  assert.equal(world.carriedCabinets.get(adminAId)?.cabinetId, 'game-2')
  const dropCross = await sendAdmin(adminWs2, { op: 'cabinet-drop', cabinetId: 'game-2', x: WAREHOUSE_W + 100, y: -120 })
  assert.equal(dropCross.ok, true)
  assert.equal(world.carriedCabinets.has(adminAId), false, 'cross-admin drop must clear original holder carry entry')
  assert.ok(
    guestWs.packets.some(m => m.type === 'cabinet-carry' && m.actor === adminAId && m.cabinetId === null),
    'cross-admin drop must broadcast carry release for original holder',
  )

  // 9. warehouse-reroll attaches prevSlot / prevWorldPos / prevSlotOffset from prior placements
  const beforeReroll = world._listCabinetPlacements().find(p => p.id === 'game-2')
  assert.ok(beforeReroll)
  const rerollRes = await sendAdmin(adminWs2, { op: 'warehouse-reroll', seed: 'reroll-iter2' })
  assert.equal(rerollRes.ok, true)
  assert.equal(rerollRes.count, 60)
  const rerollHist = await sendAdmin(adminWs2, { op: 'cabinet-history', cabinetId: 'game-2' })
  assert.equal(rerollHist.ok, true)
  const lastRerollEntry = rerollHist.history.at(-1)
  assert.equal(lastRerollEntry.reason, 'reroll')
  assert.deepEqual(lastRerollEntry.prevSlot, beforeReroll.slot)
  assert.deepEqual(lastRerollEntry.prevWorldPos, beforeReroll.worldPos)
  assert.deepEqual(lastRerollEntry.prevSlotOffset, beforeReroll.slotOffset)
})

test('Iter 2 regression • locateCabinetByGameId locates real catalog() apps/cartridges and honors persisted cabinetPlacement', () => {
  const persistedWorldPos = { x: 2 * WAREHOUSE_W + 310.5, y: -1 * WAREHOUSE_H - 185.25 }
  const expectedStation = worldToStation(persistedWorldPos.x, persistedWorldPos.y)
  const persistedPlacement = {
    id: 'my-web-game',
    slot: { x: 0, y: 0, slotIndex: 7 },
    worldPos: persistedWorldPos,
    slotOffset: { dx: 310.5, dy: -185.25 },
  }

  const cat = catalog([
    {
      id: 'sokoban',
      title: 'Sokoban',
      namespace: 'id',
      kind: 'app',
      launch: '/try/player/?app=sokoban',
    },
    {
      id: 'my-web-game',
      title: 'My Web Game',
      namespace: 'u-abc',
      origin: 'web',
      kind: 'app',
      launch: 'https://example.com/play',
      cabinetPlacement: persistedPlacement,
    },
    {
      id: 'my-nes-cart',
      title: 'My NES Cart',
      namespace: 'u-abc',
      origin: 'web',
      kind: 'cartridge',
      systemId: 'nes',
    },
  ])

  const repoTarget = locateCabinetByGameId('sokoban', [], cat)
  assert.ok(repoTarget, 'real catalog() repo kind:app entry must be located')
  assert.equal(repoTarget.zone, 'warehouse')
  assert.equal(repoTarget.gameId, 'sokoban')

  const webTarget = locateCabinetByGameId('my-web-game', [], cat)
  assert.ok(webTarget, 'real catalog() web kind:app entry must be located')
  assert.equal(webTarget.zone, 'warehouse')
  assert.equal(webTarget.x, persistedWorldPos.x)
  assert.equal(webTarget.y, persistedWorldPos.y)
  assert.deepEqual(webTarget.station, expectedStation)
  assert.equal(webTarget.slot, 7)
  assert.equal(webTarget.hint, `Warehouse ${expectedStation.x}.${expectedStation.y}`)

  const cartTarget = locateCabinetByGameId('my-nes-cart', [], cat)
  assert.ok(cartTarget, 'real catalog() kind:cartridge entry must be located')
  assert.equal(cartTarget.zone, 'warehouse')
  assert.equal(cartTarget.gameId, 'my-nes-cart')

  // External placements map/array fallback also works when entry lacks inline cabinetPlacement
  const cartPlacement = {
    id: 'my-nes-cart',
    slot: { x: 1, y: 2, slotIndex: 11 },
    worldPos: { x: 1 * WAREHOUSE_W + 90, y: -2 * WAREHOUSE_H - 60 },
    slotOffset: { dx: 0, dy: 0 },
  }
  const cartWithExternal = locateCabinetByGameId('my-nes-cart', [], cat, [cartPlacement])
  assert.ok(cartWithExternal)
  assert.equal(cartWithExternal.x, cartPlacement.worldPos.x)
  assert.equal(cartWithExternal.y, cartPlacement.worldPos.y)
  assert.deepEqual(cartWithExternal.station, worldToStation(cartPlacement.worldPos.x, cartPlacement.worldPos.y))
  assert.equal(cartWithExternal.slot, 11)

  // Non-game structural warehouse props are still excluded
  for (const propKind of ['shelf', 'crate', 'tube', 'iris', 'terminal']) {
    assert.equal(
      locateCabinetByGameId(`prop-${propKind}`, [], [{ id: `prop-${propKind}`, kind: propKind }]),
      null,
      `non-game kind "${propKind}" must be skipped`,
    )
  }
})

test('Iter 2 security oracle • cabinetURL, catalog(), and curation.mjs block all traversal, userinfo, control-char, and non-https vectors', () => {
  const origin = 'https://example.test'
  const devOrigin = 'http://localhost:8787'
  const vectors = [
    '/try/../admin',
    '/try/player/../../admin',
    '/try/player/%2e%2e/%2e%2e/admin',
    '/try/player/%2e%2e%2f%2e%2e%2fadmin',
    '/try/player/%2E%2E%2Fadmin',
    '/try/player/%2e%2e/admin',
    '/try/player/.%2e/admin',
    '/try/player/%2e./admin',
    '/try/player/%2E%2E/admin',
    '/try/player/%2e%2e/store/',
    '/try/player/%2e%2e/system/',
    '/try/player/%2e%2e/player/?app=sokoban',
    '/try/player/%252e%252e/admin',
    '/try/player/%0aLocation:x',
    'http://evil.com/app',
    'https://@evil.com/app',
    'https://user:pass@evil.com/app',
    'https:@evil.com/app',
    'https:evil.com/app',
    'https://evil.com/app\nLocation:x',
    'https://evil.com/app\r\nX-Injected:1',
    'https://evil.com/app\\path',
    'javascript:alert(1)',
    'data:text/html,x',
    '//evil.com/app',
  ]

  for (const [idx, launch] of vectors.entries()) {
    const id = launch.includes('?app=sokoban') ? 'sokoban' : `bad-vec-${idx}`
    // Test both repo (namespace: 'id') and web-published (namespace: 'u-abc', origin: 'web')
    const repoGame = { id, title: 'Bad Repo', namespace: 'id', category: 'game', surface: 'screen', launch }
    const webGame = { id, title: 'Bad Web', namespace: 'u-abc', origin: 'web', category: 'game', surface: 'screen', launch }

    assert.equal(cabinetURL(repoGame, origin), null, `cabinetURL(repo, https) must reject ${JSON.stringify(launch)}`)
    assert.equal(cabinetURL(webGame, origin), null, `cabinetURL(web, https) must reject ${JSON.stringify(launch)}`)
    assert.equal(cabinetURL(repoGame, devOrigin), null, `cabinetURL(repo, http://localhost:8787) must reject ${JSON.stringify(launch)}`)
    assert.equal(cabinetURL(webGame, devOrigin), null, `cabinetURL(web, http://localhost:8787) must reject ${JSON.stringify(launch)}`)

    const catRepo = catalog([repoGame])
    assert.equal(catRepo.find(x => x.id === id), undefined, `catalog(repo) must reject ${JSON.stringify(launch)}`)
    const catWeb = catalog([webGame])
    assert.equal(catWeb.find(x => x.id === id), undefined, `catalog(web) must reject ${JSON.stringify(launch)}`)

    const curRepo = selectGames([repoGame], [id])
    assert.equal(curRepo.find(x => x.id === id), undefined, `curation(repo) must reject ${JSON.stringify(launch)}`)
    const curWeb = selectGames([webGame], [id])
    assert.equal(curWeb.find(x => x.id === id), undefined, `curation(web) must reject ${JSON.stringify(launch)}`)
  }

  // cabinetURL must also block absolute same-origin URLs outside /try/ or with encoded dot-segments (even for web-published apps)
  for (const absLaunch of [
    'https://example.test/admin',
    'https://example.test/try/player/%2e%2e/admin',
    'https://example.test/try/player/%252e%252e/admin',
  ]) {
    assert.equal(
      cabinetURL({ id: 'same-origin-admin', namespace: 'u-abc', origin: 'web', launch: absLaunch }, origin),
      null,
      `cabinetURL must reject same-origin ${JSON.stringify(absLaunch)}`,
    )
  }

  // Positive sanity checks: valid same-origin /try/player/ and valid external https:// still pass
  assert.ok(cabinetURL({ id: 'ok-repo', namespace: 'id', launch: '/try/player/?app=ok-repo' }, origin))
  assert.ok(cabinetURL({ id: 'ok-web', namespace: 'u-abc', origin: 'web', launch: 'https://good.example.org/play' }, origin))
})

test('G6 oracle: fresh SuperWorld DO lazily hydrates from Catalog DO on pickup/hello and writes back drop/sync/arcade-layout', async (t) => {
  const { DatabaseSync } = await import('node:sqlite')
  const { Catalog } = await import('../src/catalog.mjs')
  const { catalogDb } = await import('../test/catalog-db.mjs')

  const catDb = catalogDb()
  t.after(catDb.close)
  const seeds = [
    { id: 'flight', name: 'Flight', namespace: 'id', kind: 'app', programKind: 'roc-world', platforms: ['Web'], version: '1.0.0' },
    { id: 'bricks', name: 'Bricks', namespace: 'id', kind: 'app', programKind: 'roc-world', platforms: ['Web'], version: '1.0.0' },
    { id: 'sokoban', name: 'Sokoban', namespace: 'id', kind: 'app', programKind: 'roc-world', platforms: ['Web'], version: '1.0.0' },
  ]
  const cat = new Catalog(catDb.sql, seeds)
  cat.setArcadeLayout({ id: 'u-' + 'd'.repeat(64), admin: true, guest: false }, { slots: ['flight', null, 'bricks'] })

  const writebacks = []
  let stateReads = 0
  const pendingTasks = []

  const storeStub = {
    async fetch(req) {
      const url = new URL(req.url)
      if (url.pathname === '/internal/warehouse/state' && req.method === 'GET') {
        stateReads++
        return Response.json({
          ok: true,
          placements: cat.listPlacements().placements,
          arcadeLayout: cat.getArcadeLayout().slots,
        })
      }
      if (url.pathname === '/internal/warehouse/writeback' && req.method === 'POST') {
        const body = await req.json()
        writebacks.push(body)
        if (body.kind === 'arcade-layout') {
          return Response.json(cat.applyExternalArcadeLayout(body.slots, body.actor))
        }
        if (body.kind === 'placements') {
          return Response.json(cat.applyExternalPlacements(body.placements, { history: body.history, replace: body.replace }))
        }
      }
      return new Response('Not found', { status: 404 })
    },
  }

  const env = {
    STORE: {
      idFromName: (name) => name,
      get: () => storeStub,
    },
  }

  const db = new DatabaseSync(':memory:')
  const sql = {
    exec: (q, ...args) => {
      const stmt = db.prepare(q)
      return /^\s*(select|pragma|with)\b/i.test(q) ? stmt.all(...args) : (stmt.run(...args), [])
    },
  }
  const visitors = []
  const ctx = {
    storage: { sql, transactionSync: (fn) => fn() },
    getWebSockets: () => visitors,
    waitUntil: (p) => pendingTasks.push(p),
  }
  const world = new SuperWorld(ctx, env)

  function makeSocket(player, { rootAdmin = false } = {}) {
    let data = { player, user: player.id, tokens: 35, at: Date.now(), ...(rootAdmin ? { rootAdmin: true } : {}) }
    const ws = {
      packets: [],
      readyState: 1,
      deserializeAttachment: () => structuredClone(data),
      serializeAttachment: (x) => { data = structuredClone(x) },
      send: (x) => ws.packets.push(JSON.parse(x)),
      close() { this.readyState = 3 },
    }
    visitors.push(ws)
    return ws
  }

  const adminId = 'u-' + 'c'.repeat(32)
  const adminWs = makeSocket({ x: 0, y: 0, id: adminId }, { rootAdmin: true })

  let reqId = 1
  async function sendAdmin(ws, payload) {
    const request = reqId++
    await world.webSocketMessage(ws, JSON.stringify({ type: 'admin', request, ...payload }))
    return ws.packets.find((m) => m.type === 'admin' && m.request === request)
  }

  // 1. Fresh SuperWorld DO has 0 rows in super_cabinet_placements initially
  assert.equal(db.prepare('SELECT COUNT(*) AS n FROM super_cabinet_placements').get().n, 0)

  // 2. cabinet-pickup on fresh DO lazily hydrates from Catalog DO and SUCCEEDS (never "Cabinet not found")
  const pickRes = await sendAdmin(adminWs, { op: 'cabinet-pickup', cabinetId: 'flight' })
  assert.equal(pickRes.ok, true, 'cabinet-pickup must hydrate from Catalog DO instead of failing with Cabinet not found')
  assert.equal(stateReads, 1, 'should hydrate once from Catalog DO')
  assert.equal(db.prepare('SELECT COUNT(*) AS n FROM super_cabinet_placements').get().n, 3)

  // 3. In-world cabinet-drop writes back to Catalog DO
  const dropX = 2 * WAREHOUSE_W + 310.5
  const dropY = -1 * WAREHOUSE_H - 180.25
  const dropRes = await sendAdmin(adminWs, { op: 'cabinet-drop', cabinetId: 'flight', x: dropX, y: dropY })
  assert.equal(dropRes.ok, true)
  await Promise.all(pendingTasks.splice(0))

  const catAfterDrop = cat.getPlacement('flight')
  assert.deepEqual(catAfterDrop.worldPos, { x: dropX, y: dropY }, 'Catalog DO must reflect in-world cabinet-drop')
  const histAfterDrop = cat.cabinetHistory('flight').history
  assert.equal(histAfterDrop[histAfterDrop.length - 1].reason, 'admin-pickup-drop')

  // 4. In-world cabinet-sync-registration writes back to Catalog DO preserving worldPos bit-for-bit
  const syncRes = await sendAdmin(adminWs, { op: 'cabinet-sync-registration', cabinetId: 'flight' })
  assert.equal(syncRes.ok, true)
  await Promise.all(pendingTasks.splice(0))

  const catAfterSync = cat.getPlacement('flight')
  assert.equal(catAfterSync.worldPos.x, dropX)
  assert.equal(catAfterSync.worldPos.y, dropY)
  assert.equal(catAfterSync.slot.x, 2)
  assert.equal(catAfterSync.slot.y, 1)
  const histAfterSync = cat.cabinetHistory('flight').history
  assert.equal(histAfterSync[histAfterSync.length - 1].reason, 'sync-registration')

  // 5. In-world arcade-layout-set writes back to Catalog DO
  const arcRes = await sendAdmin(adminWs, { op: 'arcade-layout-set', slots: ['sokoban', 'flight', null] })
  assert.equal(arcRes.ok, true)
  await Promise.all(pendingTasks.splice(0))
  assert.equal(cat.getArcadeLayout().slots[0], 'sokoban')
  assert.equal(cat.getArcadeLayout().slots[1], 'flight')
  assert.equal(cat.getArcadeLayout().slots[2], null)

  // 6. Forward sync with replace=true replaces SuperWorld placements and broadcasts cabinet-sync
  const replaceRes = await world.fetch(new Request('https://super.internal/internal/cabinets/sync', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ placements: [catAfterSync], replace: true }),
  }))
  assert.equal(replaceRes.status, 200)
  const replaceBody = await replaceRes.json()
  assert.equal(replaceBody.count, 1)
  assert.ok(adminWs.packets.some((m) => m.type === 'cabinet-sync' && m.placements.length === 1))
})

test('F16 oracle • SuperWorld /internal/cabinets/sync mirrors website history into super_cabinet_history with monotonic cabinet_seq, idempotent dedup, and zero writeback loop', async (t) => {
  const sqlite = await import('node:sqlite').catch(() => null)
  if (!sqlite) return t.skip('Requires built-in sqlite')
  const db = new sqlite.DatabaseSync(':memory:')
  t.after(() => db.close())

  let writebacks = 0
  const sql = { exec: (q, ...args) => db.prepare(q).all(...args) }
  const world = new SuperWorld(
    { storage: { sql, transactionSync: (fn) => fn() }, getWebSockets: () => [] },
    {
      STORE: {
        idFromName: (n) => n,
        get: () => ({
          async fetch() {
            writebacks += 1
            return Response.json({ ok: true })
          },
        }),
      },
    },
  )

  const placement = {
    id: 'bricks',
    title: 'Bricks',
    slot: { x: 1, y: 0, slotIndex: 2 },
    worldPos: { x: 2200, y: -100 },
    slotOffset: { dx: 0, dy: 0 },
    kind: 'roc',
    origin: 'repo',
    placedAt: '2026-06-01T00:00:00.000Z',
  }
  const h1 = {
    id: 'bricks',
    seq: 1,
    timestamp: '2026-06-01T00:00:00.000Z',
    actor: 'system:seed',
    reason: 'auto',
    prevSlot: null,
    nextSlot: { x: 1, y: 0, slotIndex: 2 },
    prevWorldPos: null,
    nextWorldPos: { x: 2200, y: -100 },
    prevSlotOffset: null,
    nextSlotOffset: { dx: 0, dy: 0 },
  }
  const h2 = {
    cabinetId: 'bricks',
    timestamp: '2026-06-01T00:05:00.000Z',
    actor: 'u-admin',
    reason: 'admin-move',
    prevSlot: { x: 1, y: 0, slotIndex: 2 },
    nextSlot: { x: 1, y: 0, slotIndex: 2 },
    prevWorld: { x: 2200, y: -100 },
    nextWorld: { x: 2350, y: -140 },
    prevSlotOffset: { dx: 0, dy: 0 },
    nextSlotOffset: { dx: 150, dy: -40 },
  }

  const r1 = await world.fetch(new Request('https://super.internal/internal/cabinets/sync', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ placements: [placement], history: [h1, h2] }),
  }))
  assert.equal(r1.status, 200)
  const b1 = await r1.json()
  assert.equal(b1.historyInserted, 2)
  assert.equal(writebacks, 0)

  const hist1 = world._listCabinetHistory('bricks')
  assert.equal(hist1.length, 2)
  assert.equal(hist1[0].seq, 1)
  assert.equal(hist1[1].seq, 2)
  assert.equal(hist1[1].reason, 'admin-move')
  assert.deepEqual(hist1[1].nextWorldPos, { x: 2350, y: -140 })

  // Retry with overlapping + 1 new entry -> only the new entry inserts with seq=3
  const h3 = {
    id: 'bricks',
    timestamp: '2026-06-01T00:10:00.000Z',
    actor: 'u-admin',
    reason: 'sync-registration',
    prevSlot: { x: 1, y: 0, slotIndex: 2 },
    nextSlot: { x: 1, y: 0, slotIndex: 3 },
    prevWorldPos: { x: 2350, y: -140 },
    nextWorldPos: { x: 2350, y: -140 },
    prevSlotOffset: { dx: 150, dy: -40 },
    nextSlotOffset: { dx: 10, dy: -5 },
  }
  const r2 = await world.fetch(new Request('https://super.internal/internal/cabinets/sync', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ placements: [placement], history: [h1, h2, h3] }),
  }))
  assert.equal(r2.status, 200)
  const b2 = await r2.json()
  assert.equal(b2.historyInserted, 1)
  assert.equal(writebacks, 0)

  const hist2 = world._listCabinetHistory('bricks')
  assert.equal(hist2.length, 3)
  assert.deepEqual(hist2.map((e) => e.seq), [1, 2, 3])
  assert.equal(hist2[2].reason, 'sync-registration')
})



