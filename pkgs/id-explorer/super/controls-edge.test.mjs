import test from 'node:test'
import assert from 'node:assert/strict'
import {defaults, pollGamepad, tapTarget} from './controls.mjs'

test('tapTarget commits tap when setPointerCapture is missing or throws', () => {
  const committed = []
  const canvas = {
    setPointerCapture() {
      const err = new Error('Pointer is not active')
      err.name = 'InvalidStateError'
      throw err
    },
  }
  tapTarget(canvas, () => true, target => committed.push(target), e => ({x: e.clientX, y: e.clientY}))
  canvas.onpointerdown({isPrimary: true, button: 0, pointerId: 7, clientX: 20, clientY: 30})
  canvas.onpointerup({pointerId: 7, clientX: 22, clientY: 31})
  assert.deepEqual(committed, [{x: 20, y: 30}])

  const noCaptureCanvas = {}
  const committed2 = []
  tapTarget(noCaptureCanvas, () => true, target => committed2.push(target))
  noCaptureCanvas.onpointerdown({isPrimary: true, button: 0, pointerId: 9, clientX: 5, clientY: 5})
  noCaptureCanvas.onpointerup({pointerId: 9, clientX: 5, clientY: 5})
  assert.equal(committed2.length, 1)
})

test('pollGamepad accepts array-like FrozenArray axes and GamepadButtonList objects', () => {
  const arrayLikePad = {
    connected: true,
    axes: {0: 1, 1: 0, length: 2},
    buttons: {
      0: {pressed: true, value: 1},
      1: {pressed: false, value: 0},
      5: {pressed: true, value: 1},
      length: 6,
    },
  }
  const out = pollGamepad(defaults, () => [arrayLikePad])
  assert.ok(out.x > 0.99, `expected full right stick input, got ${out.x}`)
  assert.equal(out.y, 0)
  assert.equal(out.action, true)
  assert.equal(out.jump, false)
  assert.equal(out.fast, true)
  assert.equal(out.sprint, true)
})
