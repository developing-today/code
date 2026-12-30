import test from 'node:test'
import assert from 'node:assert/strict'
import { cameraFrame, watchInsets, worldToScreen, screenToWorld } from './camera.mjs'

const mockHotel = {
  bounds: () => null,
}

test('cameraFrame sanitizes degenerate viewport, dpr, dt, and insets without NaN/Infinity', () => {
  const frame = cameraFrame(null, { x: 100, y: 120 }, mockHotel, {
    W: 0,
    H: -50,
    dpr: Number.NaN,
    dt: Number.POSITIVE_INFINITY,
    insets: { top: Number.NaN, bottom: Number.POSITIVE_INFINITY, side: -10 },
  })
  for (const key of ['x', 'y', 'w', 'h', 'cx', 'cy', 'zoom', 'scale', 'dx', 'dy']) {
    assert.ok(Number.isFinite(frame[key]), `expected ${key} to be finite, got ${frame[key]}`)
  }
  assert.ok(frame.scale > 0)
})

test('cameraFrame snaps safely when previous frame contains non-finite coordinates', () => {
  const corruptPrev = { x: Number.NaN, y: 0, w: 800, h: 600, cx: Number.NaN, cy: Number.POSITIVE_INFINITY }
  const frame = cameraFrame(corruptPrev, { x: 42, y: 84 }, mockHotel, { W: 800, H: 600, dpr: 2, dt: 0.016 })
  assert.ok(Number.isFinite(frame.cx))
  assert.ok(Number.isFinite(frame.cy))
  assert.ok(Number.isFinite(frame.dx))
  assert.ok(Number.isFinite(frame.dy))
})

test('worldToScreen and screenToWorld are exact inverses and reject invalid inputs', () => {
  const frame = cameraFrame(null, { x: 320, y: 140 }, mockHotel, { W: 900, H: 600, dpr: 2, dt: 0.016 })
  const screen = worldToScreen(frame, 320, 140)
  assert.ok(screen)
  const back = screenToWorld(frame, screen.x, screen.y)
  assert.ok(back)
  assert.ok(Math.abs(back.x - 320) < 1e-9)
  assert.ok(Math.abs(back.y - 140) < 1e-9)

  assert.equal(worldToScreen(null, 0, 0), null)
  assert.equal(worldToScreen({ scale: 0, dx: 0, dy: 0 }, 1, 2), null)
  assert.equal(worldToScreen(frame, Number.NaN, 0), null)
  assert.equal(screenToWorld(frame, 0, Number.POSITIVE_INFINITY), null)
})

test('watchInsets exposes dispose() and disconnects ResizeObserver cleanly', () => {
  let disconnected = false
  const prevRO = globalThis.ResizeObserver
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {
      disconnected = true
    }
  }
  try {
    const doc = { querySelector: () => ({ getBoundingClientRect: () => ({ height: 0 }) }) }
    const measure = watchInsets(doc)
    assert.equal(typeof measure.dispose, 'function')
    const first = measure(800, 600)
    assert.equal(first.W, 800)
    measure.dispose()
    assert.equal(disconnected, true)
  } finally {
    globalThis.ResizeObserver = prevRO
  }
})
