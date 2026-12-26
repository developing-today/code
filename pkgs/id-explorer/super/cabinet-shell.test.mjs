import test from 'node:test'
import assert from 'node:assert/strict'
import {
  createBackCapture, railDock, railTopRatio, normalizeRailPrefs, cabinetBack,
} from './cabinet.mjs'

// Oracle: Drewry's shell spec — app captures at least the first Back, the
// launchpad takes over by the second/third so no app can trap the user;
// Back exits the cabinet, never un-fullscreens Super (cabinetBack only
// closes the cabinet; fullscreen state is untouched by this path).
test('back capture: unarmed Back goes to launchpad', () => {
  const capture = createBackCapture()
  assert.equal(capture.press(), 'launchpad')
})

test('back capture: armed app gets first Back, launchpad regains by third', () => {
  const capture = createBackCapture()
  capture.arm()
  assert.equal(capture.press(), 'app')
  // Greedy app re-arms immediately with no user gesture in between.
  capture.arm()
  assert.equal(capture.press(), 'app')
  capture.arm()
  assert.equal(capture.press(), 'launchpad')
})

test('back capture: a user gesture resets the consecutive cap', () => {
  const capture = createBackCapture()
  capture.arm(); assert.equal(capture.press(), 'app')
  capture.arm(); assert.equal(capture.press(), 'app')
  capture.gesture()
  capture.arm(); assert.equal(capture.press(), 'app')
})

test('back capture: disarm returns Back to launchpad', () => {
  const capture = createBackCapture()
  capture.arm()
  capture.disarm()
  assert.equal(capture.press(), 'launchpad')
})

function fakeHost() {
  const host = new EventTarget()
  const original = {room: 'hotel'}
  const stack = [original]
  host.history = {
    get state() { return stack.at(-1) },
    pushState(s) { stack.push(s) },
    replaceState(s) { stack[stack.length - 1] = s },
    back() {
      if (stack.length > 1) stack.pop()
      host.dispatchEvent(new Event('popstate'))
    },
  }
  host.document = {hidden: false}
  return {host, original, stack}
}

test('cabinetBack: captured Back notifies app and keeps cabinet open; next Backs exit', () => {
  const {host, original} = fakeHost()
  const capture = createBackCapture()
  let closed = 0, appBacks = 0, release
  const api = {
    onClose(fn) { release = fn },
    close() { closed++; release?.() },
  }
  cabinetBack(api, host, {capture, onAppBack: () => appBacks++})
  // App opens its options and arms capture.
  capture.arm()
  host.history.back()
  assert.equal(appBacks, 1)
  assert.equal(closed, 0)
  // App closed its options and disarmed: Back exits the cabinet.
  host.history.back()
  assert.equal(closed, 1)
  assert.equal(host.history.state, original)
})

test('cabinetBack: greedy re-arming app cannot trap the user', () => {
  const {host} = fakeHost()
  const capture = createBackCapture()
  let closed = 0, release
  const api = {
    onClose(fn) { release = fn },
    close() { closed++; release?.() },
  }
  cabinetBack(api, host, {
    capture,
    onAppBack: () => capture.arm(), // re-arm instantly, every time
  })
  capture.arm()
  host.history.back()
  host.history.back()
  assert.equal(closed, 0)
  host.history.back()
  assert.equal(closed, 1)
})

test('rail dock/top/prefs helpers clamp and default safely', () => {
  assert.equal(railDock(10, 400), 'left')
  assert.equal(railDock(390, 400), 'right')
  assert.equal(railDock(NaN, 400), 'right')
  assert.equal(railTopRatio(300, 1000), .3)
  assert.equal(railTopRatio(-50, 1000), .04)
  assert.equal(railTopRatio(5000, 1000), .9)
  assert.equal(railTopRatio(10, 0), .3)
  assert.deepEqual(normalizeRailPrefs(null), {side: 'right', top: .3})
  assert.deepEqual(normalizeRailPrefs({side: 'left', top: .55}), {side: 'left', top: .55})
  assert.deepEqual(normalizeRailPrefs({side: 'up', top: 99}), {side: 'right', top: .9})
  assert.deepEqual(normalizeRailPrefs('junk'), {side: 'right', top: .3})
})
