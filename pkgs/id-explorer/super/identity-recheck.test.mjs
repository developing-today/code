import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createIdentityWatcher, isIdentityStorageKey } from './history.mjs'

const ACCT_A = 'u-aaa'
const ACCT_B = 'u-bbb'
const ACCT_C = 'u-ccc'
const ACCT_HEX = 'u-' + 'a'.repeat(64)

function makeDeferred() {
  let resolve, reject
  const promise = new Promise((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

function makeTwoTabFixture({ initialScope = ACCT_A, minIntervalMs = 5000 } = {}) {
  let clock = 10000
  let serverScope = initialScope
  let serverFailure = null
  const tabA = new EventTarget()
  const tabB = new EventTarget()
  const docB = new EventTarget()
  docB.hidden = false
  const events = {
    scopeChanges: [],
    transientErrors: [],
    stateChanges: [],
    probeReasons: [],
    activeProbes: 0,
    maxActiveProbes: 0,
  }
  let nextProbeOverride = null

  const watcherB = createIdentityWatcher({
    initialScope,
    minIntervalMs,
    now: () => clock,
    probe: async (reason) => {
      events.probeReasons.push(reason)
      events.activeProbes += 1
      if (events.activeProbes > events.maxActiveProbes) events.maxActiveProbes = events.activeProbes
      try {
        if (nextProbeOverride) {
          const fn = nextProbeOverride
          nextProbeOverride = null
          return await fn(reason)
        }
        if (serverFailure !== null) {
          if (typeof serverFailure === 'function') return await serverFailure(reason)
          throw serverFailure
        }
        return { ok: true, scope: serverScope }
      } finally {
        events.activeProbes -= 1
      }
    },
    onScopeChange: (e) => events.scopeChanges.push(e),
    onTransientError: (e) => events.transientErrors.push(e),
    onStateChange: (s) => events.stateChanges.push(s),
  })

  const listeners = []
  const on = (target, type, fn) => {
    target.addEventListener(type, fn)
    listeners.push([target, type, fn])
  }
  on(docB, 'visibilitychange', () => {
    if (!docB.hidden) void watcherB.check('visibility')
  })
  on(tabB, 'focus', () => {
    void watcherB.check('focus')
  })
  on(tabB, 'online', () => {
    void watcherB.check('online')
  })
  on(tabB, 'storage', (e) => {
    void watcherB.notifyStorage(e.key)
  })

  // Tab A writes a storage key; browser propagates storage event to Tab B.
  function broadcastFromTabA(key, newValue = 'marker') {
    const ev = Object.assign(new Event('storage'), { key, newValue })
    tabB.dispatchEvent(ev)
  }

  function advance(ms) {
    clock += ms
  }

  function cleanup() {
    for (const [target, type, fn] of listeners.splice(0)) {
      target.removeEventListener(type, fn)
    }
    watcherB.dispose()
  }

  return {
    tabA,
    tabB,
    docB,
    watcherB,
    events,
    advance,
    broadcastFromTabA,
    setServerScope: (s) => { serverScope = s },
    setServerFailure: (err) => { serverFailure = err },
    overrideNextProbe: (fn) => { nextProbeOverride = fn },
    cleanup,
  }
}

test('oracle: logout (u-aaa -> guest) locks private controls and reports scope change', async (t) => {
  const fx = makeTwoTabFixture({ initialScope: ACCT_A })
  t.after(fx.cleanup)

  fx.setServerScope('guest')
  const res = await fx.watcherB.check('focus')
  assert.equal(res.changed, true)
  assert.equal(res.from, ACCT_A)
  assert.equal(res.to, 'guest')
  assert.equal(res.locked, true)
  assert.equal(fx.watcherB.state().scope, 'guest')
  assert.equal(fx.watcherB.state().status, 'changed')
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  assert.deepEqual(fx.events.scopeChanges, [{ from: ACCT_A, to: 'guest', reason: 'focus' }])
  assert.equal(fx.watcherB.metrics().probes, 1)
  assert.equal(fx.watcherB.metrics().scopeChanges, 1)

  // A subsequent matching probe must never unlock an already-invalidated tab.
  fx.advance(10000)
  const res2 = await fx.watcherB.check('focus')
  assert.equal(res2.changed, false)
  assert.equal(res2.locked, true)
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  assert.equal(fx.watcherB.state().status, 'changed')
})

test('oracle: account replacement (u-aaa -> u-bbb) invalidates old scope on recheck', async (t) => {
  const fx = makeTwoTabFixture({ initialScope: ACCT_A })
  t.after(fx.cleanup)

  fx.setServerScope(ACCT_B)
  const res = await fx.watcherB.check('visibility')
  assert.equal(res.changed, true)
  assert.equal(res.from, ACCT_A)
  assert.equal(res.to, ACCT_B)
  assert.equal(fx.watcherB.state().scope, ACCT_B)
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  assert.deepEqual(fx.events.scopeChanges, [{ from: ACCT_A, to: ACCT_B, reason: 'visibility' }])
})

test('oracle: guest reconnect (guest -> u-ccc) detects newly signed-in account on online event', async (t) => {
  const fx = makeTwoTabFixture({ initialScope: 'guest' })
  t.after(fx.cleanup)

  // Same guest scope stays unlocked and ok.
  const initial = await fx.watcherB.check('focus')
  assert.equal(initial.changed, false)
  assert.equal(initial.locked, false)
  assert.equal(fx.watcherB.state().scope, 'guest')

  // After cooldown, going online sees u-ccc.
  fx.advance(6000)
  fx.setServerScope(ACCT_C)
  fx.tabB.dispatchEvent(new Event('online'))
  await new Promise((r) => setImmediate(r))
  assert.equal(fx.watcherB.state().scope, ACCT_C)
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  assert.deepEqual(fx.events.scopeChanges, [{ from: 'guest', to: ACCT_C, reason: 'online' }])
})

test('oracle: background/return visibilitychange only probes when tab becomes visible', async (t) => {
  const fx = makeTwoTabFixture({ initialScope: ACCT_A })
  t.after(fx.cleanup)

  fx.docB.hidden = true
  fx.docB.dispatchEvent(new Event('visibilitychange'))
  await new Promise((r) => setImmediate(r))
  assert.equal(fx.watcherB.metrics().probes, 0)

  fx.docB.hidden = false
  fx.docB.dispatchEvent(new Event('visibilitychange'))
  await new Promise((r) => setImmediate(r))
  assert.equal(fx.watcherB.metrics().probes, 1)
  assert.equal(fx.watcherB.state().status, 'ok')
  assert.equal(fx.watcherB.state().privateControlsLocked, false)
  assert.equal(fx.events.scopeChanges.length, 0)
})

test('oracle: transient probe failures (throw, 5xx, timeout, malformed) never falsely log out and keep privateControlsLocked', async (t) => {
  const fx = makeTwoTabFixture({ initialScope: ACCT_A })
  t.after(fx.cleanup)

  // 1) Network throw
  fx.setServerFailure(new TypeError('network down'))
  const r1 = await fx.watcherB.check('focus')
  assert.equal(r1.transient, true)
  assert.equal(r1.locked, true)
  assert.equal(fx.watcherB.state().scope, ACCT_A)
  assert.equal(fx.watcherB.state().status, 'transient')
  assert.equal(fx.watcherB.state().consecutiveFailures, 1)
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  assert.equal(fx.events.scopeChanges.length, 0)

  // 2) HTTP 503 response shape
  fx.advance(6000)
  fx.setServerFailure(async () => ({ ok: false, status: 503 }))
  const r2 = await fx.watcherB.check('online')
  assert.equal(r2.transient, true)
  assert.equal(fx.watcherB.state().scope, ACCT_A)
  assert.equal(fx.watcherB.state().consecutiveFailures, 2)
  assert.equal(fx.watcherB.state().privateControlsLocked, true)

  // 3) Malformed response / timeout
  fx.advance(6000)
  fx.setServerFailure(async () => undefined)
  const r3 = await fx.watcherB.check('visibility')
  assert.equal(r3.transient, true)
  assert.equal(fx.watcherB.state().scope, ACCT_A)
  assert.equal(fx.watcherB.state().consecutiveFailures, 3)
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  assert.equal(fx.events.transientErrors.length, 3)
  assert.equal(fx.watcherB.metrics().transientErrors, 3)

  // 4) Recovery with same scope clears failure count and unlocks controls
  fx.advance(6000)
  fx.setServerFailure(null)
  const r4 = await fx.watcherB.check('online')
  assert.equal(r4.transient, false)
  assert.equal(r4.changed, false)
  assert.equal(r4.locked, false)
  assert.equal(fx.watcherB.state().scope, ACCT_A)
  assert.equal(fx.watcherB.state().status, 'ok')
  assert.equal(fx.watcherB.state().consecutiveFailures, 0)
  assert.equal(fx.watcherB.state().privateControlsLocked, false)
})

test('oracle: two-tab storage broadcast triggers forced serialized check and ignores unrelated keys', async (t) => {
  assert.equal(isIdentityStorageKey('id.launchpad.auth-changed'), true)
  assert.equal(isIdentityStorageKey('super.session.v1'), true)
  assert.equal(isIdentityStorageKey('id.account'), true)
  assert.equal(isIdentityStorageKey('id.identity-state'), true)
  assert.equal(isIdentityStorageKey(null), true)
  assert.equal(isIdentityStorageKey('super.u-aaa.controls'), false)
  assert.equal(isIdentityStorageKey('super.u-aaa.contacts.v1'), false)
  assert.equal(isIdentityStorageKey('id.streamerMode'), false)

  const fx = makeTwoTabFixture({ initialScope: ACCT_A, minIntervalMs: 5000 })
  t.after(fx.cleanup)

  // Initial ok check puts watcher inside cooldown.
  await fx.watcherB.check('focus')
  assert.equal(fx.watcherB.metrics().probes, 1)

  // Unrelated key from Tab A does NOT trigger a probe.
  fx.broadcastFromTabA('super.u-aaa.controls', '{}')
  await new Promise((r) => setImmediate(r))
  assert.equal(fx.watcherB.metrics().probes, 1)
  assert.equal(fx.watcherB.metrics().coalesced, 0)

  // Cross-tab auth-changed key bypasses cooldown and detects logout immediately.
  fx.setServerScope('guest')
  fx.broadcastFromTabA('id.launchpad.auth-changed', 'nonce-1')
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  await new Promise((r) => setImmediate(r))
  assert.equal(fx.watcherB.metrics().probes, 2)
  assert.equal(fx.watcherB.state().scope, 'guest')
  assert.equal(fx.events.scopeChanges.length, 1)
  assert.equal(fx.events.scopeChanges[0].reason, 'storage:id.launchpad.auth-changed')
})

test('oracle: forced storage signal during active probe serializes behind in-flight lock and keeps privateControlsLocked on transient failure', async (t) => {
  const fx = makeTwoTabFixture({ initialScope: ACCT_HEX, minIntervalMs: 5000 })
  t.after(fx.cleanup)

  const firstProbe = makeDeferred()
  const secondProbe = makeDeferred()
  fx.overrideNextProbe(() => firstProbe.promise)

  // Start normal probe before cookie change.
  const p1 = fx.watcherB.check('focus')
  assert.equal(fx.watcherB.metrics().probes, 1)
  assert.equal(fx.watcherB.state().privateControlsLocked, false)

  // While p1 is in flight, Tab A broadcasts logout.
  fx.overrideNextProbe(() => secondProbe.promise)
  const p2 = fx.watcherB.notifyStorage('id.launchpad.auth-changed')

  // Must lock immediately and NOT start a concurrent second probe!
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  assert.equal(fx.watcherB.metrics().probes, 1)
  assert.equal(fx.watcherB.metrics().coalesced, 0)
  assert.equal(fx.events.maxActiveProbes, 1)

  // Stale first probe finishes with old account.
  firstProbe.resolve({ ok: true, scope: ACCT_HEX })
  await p1
  // Follow-up probe runs serially after first settles; simulate transient 503.
  secondProbe.resolve({ ok: false, status: 503 })
  const r2 = await p2
  assert.equal(r2.transient, true)
  assert.equal(fx.events.maxActiveProbes, 1)
  assert.equal(fx.watcherB.metrics().probes, 2)
  // Transient failure during transition MUST keep private controls locked and NOT falsely log out!
  assert.equal(fx.watcherB.state().scope, ACCT_HEX)
  assert.equal(fx.watcherB.state().privateControlsLocked, true)
  assert.equal(fx.events.scopeChanges.length, 0)
})

test('oracle: bounded probe load under 20 rapid triggers (<= 2 probes, accurate coalesced count)', async (t) => {
  // Case 1: 20 rapid ambient triggers while first probe is in flight + cooldown.
  const fx1 = makeTwoTabFixture({ initialScope: ACCT_A, minIntervalMs: 5000 })
  t.after(fx1.cleanup)
  const gate = makeDeferred()
  fx1.overrideNextProbe(() => gate.promise)

  const batch1 = Array.from({ length: 20 }, (_, i) =>
    fx1.watcherB.check(['focus', 'visibility', 'online'][i % 3]),
  )
  assert.equal(fx1.events.maxActiveProbes, 1)
  gate.resolve({ ok: true, scope: ACCT_A })
  await Promise.all(batch1)

  assert.equal(fx1.watcherB.metrics().probes, 1)
  assert.equal(fx1.watcherB.metrics().coalesced, 19)
  assert.equal(fx1.watcherB.metrics().lastProbeAt, 10000)

  // Case 2: 1 ambient trigger + 19 rapid forced storage triggers.
  const fx2 = makeTwoTabFixture({ initialScope: ACCT_A, minIntervalMs: 5000 })
  t.after(fx2.cleanup)
  const gate2 = makeDeferred()
  fx2.overrideNextProbe(() => gate2.promise)

  const batch2 = [
    fx2.watcherB.check('focus'),
    ...Array.from({ length: 19 }, (_, i) => fx2.watcherB.notifyStorage('id.launchpad.auth-changed')),
  ]
  assert.equal(fx2.events.maxActiveProbes, 1)
  fx2.setServerScope(ACCT_B)
  gate2.resolve({ ok: true, scope: ACCT_A })
  await Promise.all(batch2)

  assert.ok(fx2.watcherB.metrics().probes <= 2, `expected <= 2 probes, got ${fx2.watcherB.metrics().probes}`)
  assert.equal(fx2.watcherB.metrics().probes, 2)
  assert.equal(fx2.watcherB.metrics().coalesced, 18)
  assert.equal(fx2.events.maxActiveProbes, 1)
  assert.equal(fx2.watcherB.state().scope, ACCT_B)
})

test('oracle: dispose() stops further probes cleanly and suppresses in-flight callbacks', async (t) => {
  const fx = makeTwoTabFixture({ initialScope: ACCT_A, minIntervalMs: 0 })
  t.after(fx.cleanup)

  const gate = makeDeferred()
  fx.overrideNextProbe(() => gate.promise)
  const pending = fx.watcherB.check('focus')
  assert.equal(fx.watcherB.metrics().probes, 1)

  fx.watcherB.dispose()
  assert.equal(fx.watcherB.state().disposed, true)
  assert.equal(fx.watcherB.state().status, 'disposed')

  // In-flight probe resolves to a different scope after dispose; must be ignored.
  gate.resolve({ ok: true, scope: 'guest' })
  const res = await pending
  assert.equal(res.disposed, true)
  assert.equal(fx.events.scopeChanges.length, 0)
  assert.equal(fx.watcherB.state().scope, ACCT_A)

  // Subsequent checks and storage notifications do not trigger probes.
  const after1 = await fx.watcherB.check('online', { force: true })
  const after2 = await fx.watcherB.notifyStorage('id.launchpad.auth-changed')
  assert.equal(after1.disposed, true)
  assert.equal(after2.disposed, true)
  assert.equal(fx.watcherB.metrics().probes, 1)
})

test('oracle: super/main.mjs wires createIdentityWatcher, protects dataset.identityLocked, and avoids inline <style>', () => {
  const src = readFileSync(new URL('./main.mjs', import.meta.url), 'utf8')
  assert.match(src, /createIdentityWatcher/)
  assert.match(src, /dataset\.identityLocked/)
  assert.match(src, /\/try\/player\/profile/)
  assert.doesNotMatch(src, /\/try\/store\/save-session/)
  assert.match(src, /listen\(document,'visibilitychange'/)
  assert.match(src, /listen\(window,'focus'/)
  assert.match(src, /listen\(window,'online'/)
  assert.match(src, /listen\(window,'storage'/)
  assert.match(src, /disposeIdentityWatcher\(\)/)
  assert.doesNotMatch(src, /<style\b/i)
})

test('short offline foreground lock recovers only after a matching online recheck', async t => {
  for (const owner of [ACCT_A, ACCT_B]) {
    const fx = makeTwoTabFixture()
    t.after(fx.cleanup)
    fx.setServerFailure(new TypeError('offline'))
    assert.equal((await fx.watcherB.check('visibility')).locked, true)
    fx.setServerFailure(null)
    fx.setServerScope(owner)
    const recovery = await fx.watcherB.check('online')
    assert.equal(recovery.changed, owner !== ACCT_A)
    assert.equal(recovery.locked, owner !== ACCT_A)
    assert.deepEqual(fx.events.probeReasons, ['visibility', 'online'])
  }
})

test('reconnect during failing focus serializes a single retry and throttles more failures', async t => {
  const fx = makeTwoTabFixture()
  t.after(fx.cleanup)
  const deferred = makeDeferred()
  fx.overrideNextProbe(() => deferred.promise)
  fx.setServerFailure(new TypeError('still offline'))
  const active = fx.watcherB.check('focus')
  const retries = Array.from({length: 20}, () => fx.watcherB.check('online'))
  deferred.resolve({ok: false, status: 503})
  await Promise.all([active, ...retries])
  assert.equal(fx.watcherB.metrics().coalesced, 19)
  assert.equal((await fx.watcherB.check('online')).locked, true)
  assert.equal(fx.events.maxActiveProbes, 1)
  assert.deepEqual(fx.events.probeReasons, ['focus', 'online'])
})
