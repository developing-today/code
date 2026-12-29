// Usage: node test-hosts.mjs after building program, web and stdio.
// Oracles: browser patch reader/writer, sparse-map model and native host parity.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { webcrypto } from 'node:crypto'
import { WebWasmApp } from '../../examples/roc-web-wasm/web/runtime.mjs'
import { art, palettes } from '../../packages/id-sprites/web/art.mjs'
import { applyDiff, diff, hashOf } from '../../packages/id-sprites/web/assets.mjs'

if (process.argv.length !== 2) throw Error('Usage: node test-hosts.mjs')
globalThis.crypto ??= webcrypto
const file = name => new URL(name, import.meta.url)
const app = await WebWasmApp.instantiate(await readFile(file('web/sprite-studio-web.wasm')))
const { instance } = await WebAssembly.instantiate(await readFile(file('program/sprite-studio.wasm')), {})
const exports = Object.fromEntries(Object.entries(instance.exports).map(([k, v]) => [k.replace(/^plaza_/, 'web_'), v]))
const world = new WebWasmApp(exports, exports.web_init(0n))
const send = cmd => app.update(1, cmd)
const state = () => JSON.parse(app.snapshot())
const scout = art.find(a => a.name === 'hero/scout')
const inks = ['', ...palettes.grove]
const initial = app.snapshot()
assert.equal(state().hash, await hashOf(scout))
assert.ok(state().frames.every(f => !f.edits.length))
assert.equal(JSON.parse(app.view()).kind, 'screen')

function resume() {
  world.restore(app.snapshot())
  assert.equal(world.snapshot(), app.snapshot())
  assert.deepEqual(world.records(), app.records())
  assert.equal(world.view(), app.view())
  app.restore(world.snapshot())
}

const commands = ['open hero/scout', 'dot 0 0 17', 'dupe', 'delay 80', 'flip']
commands.forEach(send)
const patch = state()
assert.equal(patch.frames[1].source, 0)
assert.equal(patch.frames[1].ms, 80)
const painted = await applyDiff(scout, patch)
assert.equal(painted.frames[0].pixels[0], inks[17])
assert.equal(painted.frames[1].pixels[23], inks[17])
send('undo')
assert.equal(app.records().pixel, 17)
send('redo')
assert.deepEqual(state(), patch)
resume()

// Native text-host output must be accepted by the same browser runtime.
const transcript = execFileSync(fileURLToPath(file('stdio/sprite-studio-stdio')), [], {
  input: [...commands, 'export', ''].join('\n'),
  timeout: 25000, encoding: 'utf8'
})
assert.ok(!transcript.includes('\x1b'))
assert.deepEqual(JSON.parse(transcript.trim().split('\n').at(-1)), patch)

const frog = art.find(a => a.name === 'creature/frog')
const original = structuredClone(frog)
original.frames[0].pixels[1] = inks[12]
const webPatch = await diff(frog, original)
send('import ' + JSON.stringify(webPatch))
assert.equal(state().base, frog.name)
assert.deepEqual((await applyDiff(frog, state())).frames, original.frames)
resume()

// All malformed patches must leave the current work untouched.
for (const override of [
  { hash: '0'.repeat(64) }, { v: 'IDSP2' }, { frames: [] }, { frame: 999 }, { x: 24 },
  ...[{ ms: 19 }, { source: 99 }, { edits: [[1, 22], [1, 3]] }, { edits: [[576, 1]] },
    { edits: [[1, 99]] }].map(bad => ({ frames: [{ ...webPatch.frames[0], ...bad }] })),
]) {
  const before = app.snapshot()
  send('import ' + JSON.stringify({ ...webPatch, ...override }))
  assert.equal(app.snapshot(), before)
}

send('blank')
send('delay 70')
send('dupe')
send('delay 40')
send('frame 0')
send('play')
assert.ok(app.wants().subscribe.includes('time.tick:50'))
for (let tick = 1; tick <= 33; tick++) {
  app.update(0, JSON.stringify({ cap: 'time.tick', interval: 50, now: tick * 50 }))
  const t = tick * 50 % 110
  assert.equal(app.records().frame, +(t >= 70))
  assert.equal(app.records().phase, t >= 70 ? t - 70 : t)
}
resume()
send('stop')
assert.deepEqual(app.wants().subscribe, [])
send('delete')
send('delete')
assert.equal(app.records().count, 1)

app.restore(initial)
const model = scout.frames[0].pixels.slice()
let seed = 7
const random = n => (seed = (Math.imul(1664525, seed) + 1013904223) >>> 0) % n
for (let i = 1; i <= 128; i++) {
  const x = random(24), y = random(24), ink = random(33)
  model[y * 24 + x] = inks[ink]
  send(['dot', x, y, ink].join(' '))
  assert.equal(app.records().pixel, ink)
  if (i % 32 === 0) {
    resume()
    assert.deepEqual((await applyDiff(scout, state())).frames[0].pixels, model)
  }
}
console.log('Verified Sprite Studio on native stdio, world and web, including 128 edits, playback and bidirectional patches.')
