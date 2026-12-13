import test from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtemp, writeFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { webcrypto } from 'node:crypto'
import { graphPlan } from './graph.mjs'
import { Library, diff, encode } from './assets.mjs'

globalThis.crypto ??= webcrypto
const script = fileURLToPath(new URL('./materialize.mjs', import.meta.url))
const run = (...args) => spawnSync(process.execPath, [script, ...args],
  { encoding: 'utf8', timeout: 15000, maxBuffer: 8 << 20 })

test('materializer refuses invalid flags before any source access', () => {
  // Oracle: an unavailable path and unpinned HTTPS URL still produce usage exit 2.
  for (const args of [
    ['--file', 'does-not-exist', '--oops'],
    ['--file', 'does-not-exist', '--file', 'second'],
    ['--url', 'https://example.invalid/asset.json'],
    ['--graph', 'hero/ember', '--id', 'id', '--store', '/store'],
    ['--plan', 'does-not-exist', '--pin'],
    ['--file', 'does-not-exist', '--plan', 'does-not-exist'],
  ]) {
    const out = run('--as', 'user/bird', ...args)
    assert.equal(out.status, 2, out.stderr)
    assert.equal(out.stdout, '')
  }
})

test('a proposal and an IDSP1 file materialize to identical Roc input', async () => {
  // Oracle: both outputs equal the hand-edited source, byte for byte.
  const dir = await mkdtemp(join(tmpdir(), 'sprite-materialize-'))
  try {
    const base = new Library().get('hero/scout')
    const edited = structuredClone(base)
    edited.name = 'user/bird'
    edited.frames[0].pixels[0] = '#79d2c1'
    const change = new TextEncoder().encode(JSON.stringify(await diff(base, edited)))
    const plan = await graphPlan('custom/bird', change)
    const planFile = join(dir, 'plan.json')
    const diffFile = join(dir, 'edit.json')
    await writeFile(planFile, JSON.stringify(plan))
    await writeFile(diffFile, change)
    for (const args of [['--plan', planFile], ['--file', diffFile]]) {
      const result = run('--as', edited.name, ...args, '--pin', plan.operations[1].label)
      assert.equal(result.status, 0, result.stderr)
      assert.equal(result.stdout, new TextDecoder().decode(encode(edited)))
    }
    const bad = run('--as', edited.name, '--plan', planFile, '--pin', '0'.repeat(64))
    assert.equal(bad.status, 1)
    assert.equal(bad.stdout, '')
  } finally {
    await rm(dir, { force: true, recursive: true })
  }
})
