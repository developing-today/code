import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createSuperCommandHost } from './command-host.mjs'

function harness(overrides = {}) {
  const store = new Map(), profile = new Map()
  const preferences = { chatButton: 'bottom', tapWalk: true }
  let persisted = 0
  const host = createSuperCommandHost({
    storage: { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, v) },
    local: (k, fallback) => profile.has(k) ? profile.get(k) : fallback,
    save: (k, v) => { profile.set(k, v); return true },
    preferences,
    persist: () => { persisted++ },
    user: () => 'u-me',
    superUsers: ['u-drewry'],
    grants: [{ user: 'u-mod', tier: 'mod', scope: 'game', target: 'rain-diver' }],
    ...overrides,
  })
  return { host, store, profile, preferences, persisted: () => persisted }
}

test('plain chat and channel prefixes stay chat', () => {
  const { host } = harness()
  for (const line of ['hello', '/g hello all', '/c cabinet hi', '/w psst', '/say hi'])
    assert.equal(host.route(line, { user: 'u-me' }).chat, true, line)
})

test('slash and @ commands route to the bus, output not chat', () => {
  const { host } = harness()
  const r = host.route('/whoami', { user: 'u-drewry' })
  assert.equal(r.chat, false)
  assert.match(r.text, /u-drewry · super/)
  assert.equal(host.route('@whoami', { user: 'u-me' }).chat, false)
  assert.match(host.route('/nope', { user: 'u-me' }).text, /unknown command/)
})

test('/set chat-position moves the chat button preference, validated', () => {
  const h = harness()
  assert.equal(h.host.route('/set chat-position top', { user: 'u-me' }).ok, true)
  assert.equal(h.preferences.chatButton, 'top')
  assert.equal(h.persisted(), 1)
  assert.match(h.host.route('/get chat-position', { user: 'u-me' }).text, /top/)
  const bad = h.host.route('/set chat-position sideways', { user: 'u-me' })
  assert.equal(bad.ok, false)
  assert.equal(h.preferences.chatButton, 'top')
})

test('aliases persist in storage and carry across scopes', () => {
  const h = harness()
  h.host.route('/alias set hi /whoami', { user: 'u-me' })
  assert.match(h.host.route('/hi', { user: 'u-me', scope: 'game', target: 'rain-diver' }).text, /u-me/)
  // Fresh host over the same storage: alias still there.
  const again = harness({ storage: { getItem: k => h.store.get(k) ?? null, setItem: (k, v) => h.store.set(k, v) } })
  assert.match(again.host.route('@hi', { user: 'u-me' }).text, /u-me/)
})

test('game mod mutes/blocks only in their cabinet; effects recorded', () => {
  const h = harness()
  const inCabinet = { user: 'u-mod', scope: 'game', target: 'rain-diver' }
  assert.equal(h.host.route('/mute u-troll', inCabinet).ok, true)
  assert.equal(h.profile.get('mute.u-troll'), true)
  assert.equal(h.host.route('/block msg-1', inCabinet).ok, true)
  assert.equal(h.profile.get('blockedMessages')[0].message, 'msg-1')
  assert.equal(h.host.route('/mute u-troll', { user: 'u-mod', scope: 'game', target: 'other' }).ok, false)
  assert.equal(h.host.route('/mute u-troll', { user: 'u-mod', scope: 'super' }).ok, false)
  assert.equal(h.host.route('/mute u-troll', { user: 'u-me', scope: 'game', target: 'rain-diver' }).ok, false)
})

test('super-user grants a cabinet mod from the super world', () => {
  const { host } = harness()
  assert.equal(host.route('/grant u-new mod game rain-diver', { user: 'u-drewry' }).ok, true)
  assert.equal(host.route('/mute u-troll', { user: 'u-new', scope: 'game', target: 'rain-diver' }).ok, true)
  assert.equal(host.route('/grant u-x mod game rain-diver', { user: 'u-me' }).ok, false)
})

test('cabinet settings are mod-gated and stored per cabinet', () => {
  const h = harness()
  const inCabinet = { user: 'u-mod', scope: 'game', target: 'rain-diver' }
  assert.equal(h.host.route('/set @rain-diver motd hello', inCabinet).ok, true)
  assert.equal(h.profile.get('commandSettings')['rain-diver:motd'], 'hello')
  assert.equal(h.host.route('/set @rain-diver motd nope', { user: 'u-me', scope: 'game', target: 'rain-diver' }).ok, false)
})
