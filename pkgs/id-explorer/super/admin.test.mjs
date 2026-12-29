import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { ADMIN_ZONES, openAdminMenu } from './admin.mjs'
import { verifyGoogle, verifyGoogleClaims } from '../src/google.mjs'

function makeNode(tag, text = '') {
  const node = {
    tagName: tag.toUpperCase(),
    textContent: text,
    className: '',
    value: '',
    type: '',
    selected: false,
    placeholder: '',
    maxLength: 0,
    children: [],
    attrs: {},
    onclick: null,
    append(...items) { this.children.push(...items) },
    replaceChildren(...items) { this.children = [...items] },
    setAttribute(k, v) { this.attrs[k] = v },
  }
  return node
}

function collectText(node, out = []) {
  if (!node) return out
  if (typeof node === 'string') { out.push(node); return out }
  if (node.textContent) out.push(node.textContent)
  for (const child of node.children ?? []) collectText(child, out)
  return out
}

test('admin.mjs contains no inline <style> tags and defines safe teleport zones', () => {
  const src = readFileSync(new URL('./admin.mjs', import.meta.url), 'utf8')
  assert.doesNotMatch(src, /<style\b/i)
  for (const zone of ['Reception', 'Atrium', 'Arcade', 'Bar', 'Hall', 'Den', 'Backroom', 'Warehouse']) {
    assert.ok(Number.isFinite(ADMIN_ZONES[zone].x) && Number.isFinite(ADMIN_ZONES[zone].y))
  }
})

test('openAdminMenu blocks non-admins and renders full controls for admins', async t => {
  const prevDoc = globalThis.document
  globalThis.document = { createElement: tag => makeNode(tag) }
  t.after(() => { globalThis.document = prevDoc })

  const deniedPanel = makeNode('div')
  openAdminMenu({
    panel: () => deniedPanel,
    admin: { isAdmin: () => false, isOwner: () => false, request: async () => ({ error: 'denied' }) },
    read: (_k, f) => f,
  })
  assert.match(collectText(deniedPanel).join(' '), /restricted/i)

  const sent = []
  const adminPanel = makeNode('div')
  const peerId = 'u-' + 'b'.repeat(32)
  openAdminMenu({
    panel: () => adminPanel,
    player: { id: 'u-' + 'a'.repeat(32), x: -550, y: 2950 },
    people: () => [{ id: peerId, name: 'Bob', x: 1000, y: 3000 }],
    room: () => 'Hall',
    read: (_k, f) => f,
    onClose: () => {},
    admin: {
      isAdmin: () => true,
      isOwner: () => true,
      request: async cmd => {
        sent.push(cmd)
        if (cmd.op === 'group-list') return { ok: true, members: [{ actor: 'u-' + 'a'.repeat(32), role: 'admin' }] }
        return { ok: true }
      },
    },
  })
  const text = collectText(adminPanel).join(' ')
  for (const heading of ['Teleport', 'Gates & Doors', 'Music & Audio', 'World & Room Toggles', 'Admins group', 'Add to admins']) {
    assert.ok(text.includes(heading), `expected section/control "${heading}"`)
  }
  await new Promise(r => setImmediate(r))
  assert.ok(sent.some(c => c.op === 'group-list'), 'should load admins group list')
})

test('verifyGoogleClaims extracts verified lowercase email while verifyGoogle still returns sub', async t => {
  const { publicKey, privateKey } = await crypto.subtle.generateKey(
    { name: 'RSASSA-PKCS1-v1_5', modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: 'SHA-256' },
    true,
    ['sign', 'verify'],
  )
  const jwk = await crypto.subtle.exportKey('jwk', publicKey)
  jwk.kid = 'k-admin-test'; jwk.alg = 'RS256'; jwk.use = 'sig'
  const origFetch = globalThis.fetch
  globalThis.fetch = async () => new Response(JSON.stringify({ keys: [jwk] }), { status: 200, headers: { 'content-type': 'application/json' } })
  t.after(() => { globalThis.fetch = origFetch })

  const b64u = bytes => Buffer.from(bytes).toString('base64url')
  const clientId = '123456789-test.apps.googleusercontent.com'
  const nonce = 'nonce_1234567890_abcdef'
  const now = Math.floor(Date.now() / 1000)
  const sign = async extra => {
    const header = b64u(JSON.stringify({ alg: 'RS256', kid: 'k-admin-test' }))
    const payload = b64u(JSON.stringify({
      iss: 'https://accounts.google.com', aud: clientId, azp: clientId,
      sub: 'sub-drewry-1', nonce, iat: now - 5, exp: now + 3600, ...extra,
    }))
    const sig = await crypto.subtle.sign({ name: 'RSASSA-PKCS1-v1_5' }, privateKey, new TextEncoder().encode(`${header}.${payload}`))
    return `${header}.${payload}.${b64u(new Uint8Array(sig))}`
  }

  const verifiedTok = await sign({ email: 'DrewryPope@Gmail.com', email_verified: true })
  const claims = await verifyGoogleClaims(verifiedTok, clientId, nonce)
  assert.deepEqual(claims, { sub: 'sub-drewry-1', email: 'drewrypope@gmail.com' })
  assert.equal(await verifyGoogle(verifiedTok, clientId, nonce), 'sub-drewry-1')

  const unverifiedTok = await sign({ email: 'DrewryPope@Gmail.com', email_verified: false })
  const unverified = await verifyGoogleClaims(unverifiedTok, clientId, nonce)
  assert.deepEqual(unverified, { sub: 'sub-drewry-1', email: null })
})

test('wardrobe skin() and marks chrome() handle harvest_moon, arcade_anniversary, and unknown overrides safely', async () => {
  const { skin } = await import('./wardrobe.mjs')
  const { chrome, THEME_PRESETS } = await import('./marks.mjs')
  const api = { local: (_k, d) => d, read: (_k, d) => d }
  for (const override of ['harvest_moon', 'arcade_anniversary', 'unknown-override']) {
    const s = skin(api, override)
    assert.ok(s && typeof s.id === 'string' && s.palette && Array.isArray(s.neon), `valid skin for ${override}`)
  }
  assert.equal(skin(api, 'harvest_moon').themeId, 'harvest_moon')
  assert.equal(skin(api, 'arcade_anniversary').themeId, 'arcade_anniversary')
  assert.deepEqual(chrome('harvest_moon'), THEME_PRESETS.harvest_moon.uiChrome)
  assert.deepEqual(chrome('arcade_anniversary'), THEME_PRESETS.arcade_anniversary.uiChrome)
})

function findAll(node, pred, out = []) {
  if (!node || typeof node === 'string') return out
  if (pred(node)) out.push(node)
  for (const child of node.children ?? []) findAll(child, pred, out)
  return out
}

function deferred() {
  let resolve, reject
  const promise = new Promise((res, rej) => { resolve = res; reject = rej })
  return { promise, resolve, reject }
}

test('oracle: openAdminMenu does not mutate idInput or memberBox after panel closes during group-add or group-remove', async t => {
  const prevDoc = globalThis.document
  globalThis.document = { createElement: tag => makeNode(tag) }
  t.after(() => { globalThis.document = prevDoc })

  const uA = 'u-' + 'a'.repeat(32)
  const uB = 'u-' + 'b'.repeat(32)
  const uC = 'u-' + 'c'.repeat(32)

  // Case 1: group-add resolves after panel closes
  {
    let closeCb = null
    let pendingAdd = null
    const panel = makeNode('div')
    openAdminMenu({
      panel: () => panel,
      player: { id: uA, x: 0, y: 0 },
      people: () => [],
      read: (_k, f) => f,
      onClose: cb => { closeCb = cb },
      admin: {
        isAdmin: () => true,
        isOwner: () => true,
        request: cmd => {
          if (cmd.op === 'group-list') return Promise.resolve({ ok: true, members: [{ actor: uA, role: 'admin' }] })
          if (cmd.op === 'group-add') { pendingAdd = deferred(); return pendingAdd.promise }
          return Promise.resolve({ ok: true })
        },
      },
    })
    await new Promise(r => setImmediate(r))
    const memberBox = findAll(panel, n => n.className === 'admin-members')[0]
    const idInput = findAll(panel, n => n.tagName === 'INPUT' && n.placeholder === 'Hotel ID (u-...)')[0]
    const addBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Add to admins')[0]
    assert.equal(memberBox.children.length, 1)

    idInput.value = uC
    const clickDone = addBtn.onclick()
    await new Promise(r => setImmediate(r))
    assert.ok(pendingAdd, 'group-add request should be in-flight')

    closeCb()
    pendingAdd.resolve({ ok: true, members: [{ actor: uA, role: 'admin' }, { actor: uC, role: 'member' }] })
    await clickDone

    assert.equal(idInput.value, uC, 'idInput.value must not be cleared after panel close')
    assert.equal(memberBox.children.length, 1, 'memberBox must not be mutated after panel close')
  }

  // Case 2: group-remove resolves after panel closes
  {
    let closeCb = null
    let pendingRemove = null
    const panel = makeNode('div')
    openAdminMenu({
      panel: () => panel,
      player: { id: uA, x: 0, y: 0 },
      people: () => [],
      read: (_k, f) => f,
      onClose: cb => { closeCb = cb },
      admin: {
        isAdmin: () => true,
        isOwner: () => true,
        request: cmd => {
          if (cmd.op === 'group-list') {
            return Promise.resolve({ ok: true, members: [{ actor: uA, role: 'admin' }, { actor: uB, role: 'member' }] })
          }
          if (cmd.op === 'group-remove') { pendingRemove = deferred(); return pendingRemove.promise }
          return Promise.resolve({ ok: true })
        },
      },
    })
    await new Promise(r => setImmediate(r))
    const memberBox = findAll(panel, n => n.className === 'admin-members')[0]
    const removeBtns = findAll(memberBox, n => n.tagName === 'BUTTON' && n.textContent === 'Remove')
    assert.equal(memberBox.children.length, 2)
    assert.equal(removeBtns.length, 2)

    const clickDone = removeBtns[1].onclick()
    await new Promise(r => setImmediate(r))
    assert.ok(pendingRemove, 'group-remove request should be in-flight')

    closeCb()
    pendingRemove.resolve({ ok: true, members: [{ actor: uA, role: 'admin' }] })
    await clickDone

    assert.equal(memberBox.children.length, 2, 'memberBox must not shrink after panel close')
  }
})

test('oracle: rapid concurrent patchFlags and read-modify-write clicks read fresh post-previous-request state', async t => {
  const prevDoc = globalThis.document
  globalThis.document = { createElement: tag => makeNode(tag) }
  t.after(() => { globalThis.document = prevDoc })

  const store = {
    adminFlags: { lightsOff: {}, timeOverride: 'auto', weatherOverride: 'auto', themeOverride: '' },
    arcade: false,
    fridge: { open: false },
    festival: [0, 1, 2],
  }
  const pending = []
  const sent = []
  const panel = makeNode('div')
  openAdminMenu({
    panel: () => panel,
    player: { id: 'u-' + 'a'.repeat(32), x: 0, y: 0 },
    people: () => [],
    read: (k, f) => (k in store ? store[k] : f),
    onClose: () => {},
    admin: {
      isAdmin: () => true,
      isOwner: () => true,
      request: cmd => {
        sent.push(cmd)
        if (cmd.op === 'group-list') return Promise.resolve({ ok: true, members: [] })
        const gate = deferred()
        pending.push({ cmd, gate })
        return gate.promise
      },
    },
  })
  await new Promise(r => setImmediate(r))

  // Locate Arcade lights: OFF and Den lights: OFF buttons
  const rows = findAll(panel, n => n.className === 'admin-row')
  const arcadeRow = rows.find(r => r.children[0]?.textContent === 'Arcade lights:')
  const denRow = rows.find(r => r.children[0]?.textContent === 'Den lights:')
  const arcadeOff = findAll(arcadeRow, n => n.tagName === 'BUTTON' && n.textContent === 'OFF')[0]
  const denOff = findAll(denRow, n => n.tagName === 'BUTTON' && n.textContent === 'OFF')[0]

  // Rapidly trigger both before request 1 settles
  const p1 = arcadeOff.onclick()
  const p2 = denOff.onclick()
  await new Promise(r => setImmediate(r))
  assert.equal(pending.length, 1, 'second patchFlags must wait in reqChain until first finishes')
  assert.equal(pending[0].cmd.value.lightsOff.arcade, 'off')

  // Apply and resolve request 1; request 2 should now build against updated store
  store[pending[0].cmd.key] = pending[0].cmd.value
  pending[0].gate.resolve({ ok: true })
  await new Promise(r => setImmediate(r))
  assert.equal(pending.length, 2, 'second patchFlags should dispatch after first resolves')

  store[pending[1].cmd.key] = pending[1].cmd.value
  pending[1].gate.resolve({ ok: true })
  await Promise.all([p1, p2])

  assert.equal(store.adminFlags.lightsOff.arcade, 'off', 'arcade light flag must not be clobbered')
  assert.equal(store.adminFlags.lightsOff.den, 'off', 'den light flag must be applied')

  // Rapid double-click on gate toggle should flip false -> true -> false (not send true twice)
  const arcadeGateBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent.startsWith('Arcade shutter:'))[0]
  const g1 = arcadeGateBtn.onclick()
  const g2 = arcadeGateBtn.onclick()
  await new Promise(r => setImmediate(r))
  assert.equal(pending.length, 3)
  assert.equal(pending[2].cmd.value, true)
  store.arcade = pending[2].cmd.value
  pending[2].gate.resolve({ ok: true })
  await new Promise(r => setImmediate(r))
  assert.equal(pending.length, 4)
  assert.equal(pending[3].cmd.value, false, 'second rapid gate click must read fresh state')
  store.arcade = pending[3].cmd.value
  pending[3].gate.resolve({ ok: true })
  await Promise.all([g1, g2])

  // Rapid double-click on Toggle Fridge should flip false -> true -> false
  const fridgeBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Toggle Fridge')[0]
  fridgeBtn.onclick()
  fridgeBtn.onclick()
  await new Promise(r => setImmediate(r))
  assert.equal(pending.length, 5)
  assert.deepEqual(pending[4].cmd.value, { open: true })
  store.fridge = pending[4].cmd.value
  pending[4].gate.resolve({ ok: true })
  await new Promise(r => setImmediate(r))
  assert.equal(pending.length, 6)
  assert.deepEqual(pending[5].cmd.value, { open: false })
  store.fridge = pending[5].cmd.value
  pending[5].gate.resolve({ ok: true })
  await new Promise(r => setImmediate(r))

  // Set festival queued behind another request reads latest slots [1] and [2] at dispatch time
  const festRow = rows.find(r => findAll(r, n => n.tagName === 'BUTTON' && n.textContent === 'Set festival').length)
  const festSelect = findAll(festRow, n => n.tagName === 'SELECT')[0]
  const setFestBtn = findAll(festRow, n => n.tagName === 'BUTTON' && n.textContent === 'Set festival')[0]
  fridgeBtn.onclick() // hold chain open
  festSelect.value = '2'
  setFestBtn.onclick()
  await new Promise(r => setImmediate(r))
  assert.equal(pending.length, 7)
  // Simulate concurrent update to festival[1..2] before queued Set festival runs
  store.festival = [0, 42, 99]
  pending[6].gate.resolve({ ok: true })
  await new Promise(r => setImmediate(r))
  assert.equal(pending.length, 8)
  assert.deepEqual(pending[7].cmd.value, [2, 42, 99])
  pending[7].gate.resolve({ ok: true })
  await new Promise(r => setImmediate(r))
})

test('oracle: bulk Open/Close all gates serialize on reqChain without stale reads, interleaving, or post-close DOM mutations', async t => {
  const prevDoc = globalThis.document
  const ALL_GATE_KEYS = [
    'arcade', 'arcadeAlarm', 'den', 'denAlarm', 'breakroom',
    'rails1', 'gate1w', 'gate1s', 'gate1e',
    'rails2', 'gate2w', 'gate2s', 'gate2e',
  ]
  const NON_ALARM_KEYS = ALL_GATE_KEYS.filter(k => !k.endsWith('Alarm'))

  const makeGateStore = (overrides = {}) => {
    const store = Object.fromEntries(ALL_GATE_KEYS.map(k => [k, false]))
    return Object.assign(store, overrides)
  }

  const flush = () => new Promise(r => setImmediate(r))

  // Case A: single gate close in-flight + immediate Open all gates
  {
    globalThis.document = { createElement: tag => makeNode(tag) }
    t.after(() => { globalThis.document = prevDoc })

    const store = makeGateStore()
    const pending = []
    const dispatched = []
    const panel = makeNode('div')
    openAdminMenu({
      panel: () => panel,
      player: { id: 'u-' + 'a'.repeat(32), x: 0, y: 0 },
      people: () => [],
      read: (k, f) => (k in store ? store[k] : f),
      onClose: () => {},
      admin: {
        isAdmin: () => true,
        isOwner: () => true,
        request: cmd => {
          if (cmd.op === 'group-list') return Promise.resolve({ ok: true, members: [] })
          dispatched.push([cmd.key, cmd.value])
          const gate = deferred()
          pending.push({ cmd, gate })
          return gate.promise
        },
      },
    })
    await flush()

    const status = findAll(panel, n => n.className === 'admin-status')[0]
    const arcadeBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent.startsWith('Arcade shutter:'))[0]
    const openAllBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Open all gates')[0]

    const pSingle = arcadeBtn.onclick()
    const pBulk = openAllBtn.onclick()
    await flush()

    assert.equal(pending.length, 1, 'Open all gates must wait behind pending Arcade shutter toggle')
    assert.deepEqual(dispatched, [['arcade', true]])
    assert.notEqual(status.textContent, 'All gates opened.', 'must not prematurely report All gates opened')

    // Resolve request 1 (closes arcade) -> Open all gates must now see arcade === true and open it
    store[pending[0].cmd.key] = pending[0].cmd.value
    pending[0].gate.resolve({ ok: true })
    await flush()

    assert.equal(pending.length, 2, 'Open all gates must dispatch open request after reading fresh arcade === true')
    assert.deepEqual(dispatched, [['arcade', true], ['arcade', false]])

    store[pending[1].cmd.key] = pending[1].cmd.value
    pending[1].gate.resolve({ ok: true })
    await Promise.all([pSingle, pBulk])

    assert.equal(store.arcade, false, 'arcade gate must end OPEN (false)')
    assert.equal(arcadeBtn.textContent, 'Arcade shutter: open')
    assert.equal(status.textContent, 'All gates opened.')
  }

  // Case B: Open all gates in-flight + immediate Close all gates (zero interleaving)
  {
    globalThis.document = { createElement: tag => makeNode(tag) }
    const store = makeGateStore({ arcade: true, den: true })
    const pending = []
    const dispatched = []
    let inFlight = 0
    let maxInFlight = 0
    const panel = makeNode('div')
    openAdminMenu({
      panel: () => panel,
      player: { id: 'u-' + 'a'.repeat(32), x: 0, y: 0 },
      people: () => [],
      read: (k, f) => (k in store ? store[k] : f),
      onClose: () => {},
      admin: {
        isAdmin: () => true,
        isOwner: () => true,
        request: cmd => {
          if (cmd.op === 'group-list') return Promise.resolve({ ok: true, members: [] })
          inFlight++
          if (inFlight > maxInFlight) maxInFlight = inFlight
          dispatched.push([cmd.key, cmd.value])
          const gate = deferred()
          pending.push({ cmd, gate })
          return gate.promise.finally(() => { inFlight-- })
        },
      },
    })
    await flush()

    const status = findAll(panel, n => n.className === 'admin-status')[0]
    const arcadeBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent.startsWith('Arcade shutter:'))[0]
    const openAllBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Open all gates')[0]
    const closeAllBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Close all gates')[0]

    const pOpen = openAllBtn.onclick()
    const pClose = closeAllBtn.onclick()

    // Drain FIFO until both bulk operations settle
    let idx = 0
    for (let step = 0; step < 30; step++) {
      await flush()
      if (idx < pending.length) {
        const cur = pending[idx++]
        store[cur.cmd.key] = cur.cmd.value
        cur.gate.resolve({ ok: true })
      } else {
        break
      }
    }
    await Promise.all([pOpen, pClose])

    assert.equal(maxInFlight, 1, 'never more than one admin request in flight at a time')
    // First 2 ops must be the opens (arcade, den), followed strictly by all 11 non-alarm closes
    const expected = [
      ['arcade', false],
      ['den', false],
      ...NON_ALARM_KEYS.map(k => [k, true]),
    ]
    assert.deepEqual(dispatched, expected, 'Open all gates must finish completely before Close all gates starts')
    for (const k of NON_ALARM_KEYS) {
      assert.equal(store[k], true, `gate ${k} must end CLOSED (true)`)
    }
    assert.equal(store.arcadeAlarm, false, 'arcadeAlarm must remain untouched by Close all gates')
    assert.equal(store.denAlarm, false, 'denAlarm must remain untouched by Close all gates')
    assert.equal(arcadeBtn.textContent, 'Arcade shutter: CLOSED')
    assert.equal(status.textContent, 'All gates closed.')
  }

  // Case C: Closing panel mid-bulk-loop halts remaining requests and performs zero post-close DOM mutations
  {
    let trackMutations = false
    const postCloseMutations = []
    const makeTrackedNode = tag => {
      const raw = makeNode(tag)
      return new Proxy(raw, {
        set(target, prop, value) {
          if (trackMutations) postCloseMutations.push(`set:${String(prop)}=${String(value)}`)
          target[prop] = value
          return true
        },
        get(target, prop) {
          if (prop === 'append' || prop === 'replaceChildren' || prop === 'setAttribute') {
            return (...args) => {
              if (trackMutations) postCloseMutations.push(`call:${String(prop)}`)
              return target[prop](...args)
            }
          }
          return target[prop]
        },
      })
    }
    globalThis.document = { createElement: tag => makeTrackedNode(tag) }

    const store = makeGateStore()
    const pending = []
    let closeCb = null
    const panel = makeTrackedNode('div')
    openAdminMenu({
      panel: () => panel,
      player: { id: 'u-' + 'a'.repeat(32), x: 0, y: 0 },
      people: () => [],
      read: (k, f) => (k in store ? store[k] : f),
      onClose: cb => { closeCb = cb },
      admin: {
        isAdmin: () => true,
        isOwner: () => true,
        request: cmd => {
          if (cmd.op === 'group-list') return Promise.resolve({ ok: true, members: [] })
          const gate = deferred()
          pending.push({ cmd, gate })
          return gate.promise
        },
      },
    })
    await flush()

    const closeAllBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Close all gates')[0]
    const pClose = closeAllBtn.onclick()
    await flush()
    assert.equal(pending.length, 1, 'first gate close should be in-flight')

    closeCb()
    trackMutations = true
    store[pending[0].cmd.key] = pending[0].cmd.value
    pending[0].gate.resolve({ ok: true })
    await pClose
    await flush()

    assert.equal(pending.length, 1, 'closing panel mid-bulk must halt remaining gate requests')
    assert.deepEqual(postCloseMutations, [], 'must perform zero DOM mutations after panel close')
  }

  // Bonus check: mid-bulk error aborts cleanly without claiming All gates closed.
  {
    globalThis.document = { createElement: tag => makeNode(tag) }
    const store = makeGateStore()
    const pending = []
    const panel = makeNode('div')
    openAdminMenu({
      panel: () => panel,
      player: { id: 'u-' + 'a'.repeat(32), x: 0, y: 0 },
      people: () => [],
      read: (k, f) => (k in store ? store[k] : f),
      onClose: () => {},
      admin: {
        isAdmin: () => true,
        isOwner: () => true,
        request: cmd => {
          if (cmd.op === 'group-list') return Promise.resolve({ ok: true, members: [] })
          const gate = deferred()
          pending.push({ cmd, gate })
          return gate.promise
        },
      },
    })
    await flush()

    const status = findAll(panel, n => n.className === 'admin-status')[0]
    const arcadeBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent.startsWith('Arcade shutter:'))[0]
    const closeAllBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Close all gates')[0]
    const pClose = closeAllBtn.onclick()
    await flush()
    assert.equal(pending.length, 1)
    store[pending[0].cmd.key] = pending[0].cmd.value
    pending[0].gate.resolve({ ok: true })
    await flush()
    assert.equal(pending.length, 2)
    pending[1].gate.resolve({ error: 'Gate jammed' })
    await pClose

    assert.equal(pending.length, 2, 'must stop bulk loop on error')
    assert.equal(arcadeBtn.textContent, 'Arcade shutter: CLOSED', 'should refresh buttons for gates completed before error')
    assert.equal(status.textContent, 'Gate jammed', 'must preserve error status instead of claiming All gates closed.')
  }
})

test('oracle: persistent api.read throw on a gate key sets Admin request failed, updates healthy buttons, keeps reqChain alive, and causes zero unhandled rejections', async t => {
  const prevDoc = globalThis.document
  globalThis.document = { createElement: tag => makeNode(tag) }
  const unhandled = []
  const onUnhandled = err => unhandled.push(err)
  process.on('unhandledRejection', onUnhandled)
  t.after(() => {
    process.off('unhandledRejection', onUnhandled)
    globalThis.document = prevDoc
  })

  const flush = () => new Promise(r => setImmediate(r))
  const ALL_GATE_KEYS = [
    'arcade', 'arcadeAlarm', 'den', 'denAlarm', 'breakroom',
    'rails1', 'gate1w', 'gate1s', 'gate1e',
    'rails2', 'gate2w', 'gate2s', 'gate2e',
  ]

  // Case 1: Close all gates with persistent api.read throw on 'den'
  {
    const store = Object.assign(Object.fromEntries(ALL_GATE_KEYS.map(k => [k, false])), { fridge: { open: false } })
    let corruptDen = false
    const pending = []
    const panel = makeNode('div')
    openAdminMenu({
      panel: () => panel,
      player: { id: 'u-' + 'a'.repeat(32), x: 0, y: 0 },
      people: () => [],
      read: (k, f) => {
        if (corruptDen && k === 'den') throw new Error('corrupt den slot')
        return k in store ? store[k] : f
      },
      onClose: () => {},
      admin: {
        isAdmin: () => true,
        isOwner: () => true,
        request: cmd => {
          if (cmd.op === 'group-list') return Promise.resolve({ ok: true, members: [] })
          const gate = deferred()
          pending.push({ cmd, gate })
          return gate.promise
        },
      },
    })
    await flush()

    const status = findAll(panel, n => n.className === 'admin-status')[0]
    const arcadeBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent.startsWith('Arcade shutter:'))[0]
    const closeAllBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Close all gates')[0]
    const fridgeBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent === 'Toggle Fridge')[0]

    corruptDen = true
    const pClose = closeAllBtn.onclick()
    await flush()
    assert.equal(pending.length, 1, 'gate 1 (arcade) should dispatch before corrupt den key')
    store[pending[0].cmd.key] = pending[0].cmd.value
    pending[0].gate.resolve({ ok: true })
    await assert.doesNotReject(pClose, 'Close all gates must resolve cleanly on persistent api.read throw')

    assert.equal(status.textContent, 'Admin request failed.')
    assert.equal(arcadeBtn.textContent, 'Arcade shutter: CLOSED', 'healthy gate buttons must still refresh')

    // reqChain must remain operational for subsequent actions
    fridgeBtn.onclick()
    await flush()
    assert.equal(pending.length, 2, 'subsequent queued request must still dispatch')
    assert.equal(pending[1].cmd.key, 'fridge')
    store.fridge = pending[1].cmd.value
    pending[1].gate.resolve({ ok: true })
    await flush()
    assert.equal(status.textContent, 'Fridge opened.')
  }

  // Case 2: Single-gate toggle onclick with persistent api.read throw on 'arcade' (unawaited DOM click)
  {
    const store = Object.fromEntries(ALL_GATE_KEYS.map(k => [k, false]))
    let corruptArcade = false
    const panel = makeNode('div')
    openAdminMenu({
      panel: () => panel,
      player: { id: 'u-' + 'a'.repeat(32), x: 0, y: 0 },
      people: () => [],
      read: (k, f) => {
        if (corruptArcade && k === 'arcade') throw new Error('corrupt arcade slot')
        return k in store ? store[k] : f
      },
      onClose: () => {},
      admin: {
        isAdmin: () => true,
        isOwner: () => true,
        request: cmd => {
          if (cmd.op === 'group-list') return Promise.resolve({ ok: true, members: [] })
          return Promise.resolve({ ok: true })
        },
      },
    })
    await flush()

    const status = findAll(panel, n => n.className === 'admin-status')[0]
    const arcadeBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent.startsWith('Arcade shutter:'))[0]
    const denBtn = findAll(panel, n => n.tagName === 'BUTTON' && n.textContent.startsWith('Den shutter:'))[0]

    corruptArcade = true
    store.den = true
    arcadeBtn.onclick() // intentionally unawaited, simulating real DOM click
    await flush()
    await flush()

    assert.equal(status.textContent, 'Admin request failed.')
    assert.equal(denBtn.textContent, 'Den shutter: CLOSED', 'healthy gate buttons must still refresh on single-gate failure')
    assert.deepEqual(unhandled, [], 'must not emit unhandledRejection')
  }
})
