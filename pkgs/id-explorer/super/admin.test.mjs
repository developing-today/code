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

