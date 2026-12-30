import assert from 'node:assert/strict'
import test from 'node:test'
import { createAliasStore, createCommandBus, createTierStore, parseCommand } from './commands.mjs'

const memoryStorage = () => {
  const map = new Map()
  return { get: k => map.get(k) ?? null, set: (k, v) => map.set(k, v) }
}
const memorySettings = () => {
  const map = new Map()
  return {
    get: (owner, key) => map.get(`${owner}:${key}`),
    set: (owner, key, value) => map.set(`${owner}:${key}`, value),
  }
}
const setup = () => {
  const storage = memoryStorage()
  const aliases = createAliasStore(storage)
  const settings = memorySettings()
  const moderationCalls = []
  const moderation = {
    mute: call => (moderationCalls.push(['mute', call]), { ok: true }),
    block: call => (moderationCalls.push(['block', call]), { ok: true }),
  }
  const bus = createCommandBus({ aliases, settings, moderation, superUsers: ['drewry'] })
  return { bus, aliases, settings, storage, moderationCalls }
}

test('slash and @ triggers parse; plain chat is not a command', () => {
  assert.equal(parseCommand('hello'), null)
  assert.deepEqual(parseCommand('/Mute Bob').name, 'mute')
  assert.deepEqual(parseCommand('@whoami').trigger, '@')
  const { bus } = setup()
  assert.equal(bus.run('just chatting', { user: 'amy' }).chat, true)
  assert.match(bus.run('/nope', { user: 'amy' }).error, /unknown command/)
})

test('permission denial: plain user cannot mute, block, or grant', () => {
  const { bus, moderationCalls } = setup()
  const ctx = { user: 'amy', scope: 'game', target: 'rain-driver' }
  assert.match(bus.run('/mute bob', ctx).error, /permission denied.*needs mod/)
  assert.match(bus.run('/block msg-1', ctx).error, /permission denied/)
  assert.match(bus.run('/grant amy mod game rain-driver', ctx).error, /permission denied.*needs super/)
  assert.deepEqual(moderationCalls, [])
})

test('scope: a game mod acts in their cabinet only, never super/graph or another cabinet', () => {
  const { bus, moderationCalls } = setup()
  assert.equal(bus.run('/grant mia mod game rain-driver', { user: 'drewry' }).ok, true)
  assert.equal(bus.run('/mute bob', { user: 'mia', scope: 'game', target: 'rain-driver' }).ok, true)
  assert.match(bus.run('/mute bob', { user: 'mia', scope: 'game', target: 'forums' }).error, /permission denied/)
  assert.match(bus.run('/mute bob', { user: 'mia', scope: 'super' }).error, /permission denied/)
  assert.match(bus.run('/grant bob mod super', { user: 'mia', scope: 'game', target: 'rain-driver' }).error, /permission denied/)
  assert.equal(moderationCalls.length, 1)
  assert.equal(moderationCalls[0][1].target, 'rain-driver')
})

test('super-user runs graph commands from inside a game; revoke removes the grant', () => {
  const { bus } = setup()
  const inGame = { user: 'drewry', scope: 'game', target: 'rain-driver' }
  assert.match(bus.run('/whoami', inGame).lines[0], /drewry · super/)
  assert.equal(bus.run('/grant mia mod super', inGame).ok, true)
  assert.equal(bus.run('/mute bob', { user: 'mia', scope: 'super' }).ok, true)
  assert.equal(bus.run('/revoke mia super', inGame).removed, 1)
  assert.match(bus.run('/mute bob', { user: 'mia', scope: 'super' }).error, /permission denied/)
})

test('aliases persist per user and carry across cabinets', () => {
  const { bus, storage } = setup()
  const cabinetA = { user: 'amy', scope: 'game', target: 'rain-driver' }
  const cabinetB = { user: 'amy', scope: 'game', target: 'forums' }
  assert.equal(bus.run('/alias set hi /whoami', cabinetA).ok, true)
  assert.match(bus.run('/hi', cabinetB).lines[0], /amy · user/)
  // A fresh bus over the same storage (new session/device sync) sees it.
  const bus2 = createCommandBus({ aliases: createAliasStore(storage) })
  assert.match(bus2.run('@hi', cabinetB).lines[0], /amy/)
  // Another user does not inherit amy's aliases.
  assert.match(bus.run('/hi', { user: 'bob', scope: 'game', target: 'forums' }).error, /unknown command/)
  assert.equal(bus.run('/alias unset hi', cabinetA).removed, true)
  assert.match(bus.run('/hi', cabinetA).error, /unknown command/)
})

test('alias chains expand with appended args and cycles terminate', () => {
  const { bus } = setup()
  const ctx = { user: 'amy', scope: 'game', target: 'rain-driver' }
  bus.run('/alias set theme /set theme', ctx)
  bus.run('/alias set dark /theme dark', ctx)
  assert.match(bus.run('/dark', ctx).lines[0], /amy theme = dark/)
  bus.run('/alias set loop /loop', ctx)
  assert.match(bus.run('/loop', ctx).error, /unknown command/)
})

test('settings: own settings for everyone, cabinet settings need mod', () => {
  const { bus, settings } = setup()
  const ctx = { user: 'amy', scope: 'game', target: 'rain-driver' }
  assert.equal(bus.run('/set chat-position bottom', ctx).ok, true)
  assert.match(bus.run('/get chat-position', ctx).lines[0], /bottom/)
  assert.match(bus.run('/set @rain-driver rain on', ctx).error, /permission denied/)
  bus.run('/grant amy mod game rain-driver', { user: 'drewry' })
  assert.equal(bus.run('/set @rain-driver rain on', ctx).ok, true)
  assert.equal(settings.get('rain-driver', 'rain'), 'on')
})

test('help only lists commands the caller may run', () => {
  const { bus } = setup()
  const userHelp = bus.run('/help', { user: 'amy' }).lines.join('\n')
  assert.match(userHelp, /\/whoami/)
  assert.doesNotMatch(userHelp, /\/grant/)
  const superHelp = bus.run('/help', { user: 'drewry' }).lines.join('\n')
  assert.match(superHelp, /\/grant/)
})

test('tier store rejects malformed grants', () => {
  const tiers = createTierStore()
  assert.equal(tiers.grant({ user: 'x', tier: 'admin', scope: 'graph' }).ok, false)
  assert.equal(tiers.grant({ user: 'x', tier: 'mod', scope: 'game' }).ok, false)
  assert.equal(tiers.tierOf('x', 'graph'), 'user')
})
