import { strict as assert } from 'node:assert'
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { art, palettes } from './art.mjs'
import { encode } from './assets.mjs'

const generator = fileURLToPath(new URL('../generate.mjs', import.meta.url))
const digest = item => createHash('sha256').update(encode(item)).digest('hex')
const generate = (...args) => execFileSync(process.execPath, [generator, ...args], {
  encoding: 'utf8', maxBuffer: 12 * 1024 * 1024
})
const reject = (...args) => spawnSync(process.execPath, [generator, ...args], { encoding: 'utf8' })
function file(t, name, content) {
  const dir = mkdtempSync(join(tmpdir(), 'id-sprites-'))
  t.after(() => rmSync(dir, {recursive:true, force:true}))
  const path = join(dir, name)
  writeFileSync(path, JSON.stringify(content))
  return path
}

// Oracle: decode every generated frame back to the exact art and SHA-256.
// The reference decoder implements only the documented byte offset of 48.
test('Roc stock gallery preserves every source pixel, revision and timing', () => {
  const text = generate()
  const blocks = text.split(' => Ok({').slice(1)
  assert.equal(blocks.length, art.length)
  const colors = ['', ...palettes.grove]
  art.forEach((asset, index) => {
    const block = blocks[index]
    assert.ok(block.includes('hash: "' + digest(asset) + '"'), asset.name)
    const cells = [...block.matchAll(/\{ ms: (\d+), data: "([0-P]+)" \}/g)]
    assert.equal(cells.length, asset.frames.length, asset.name)
    cells.forEach(([, ms, data], frame) => {
      assert.equal(Number(ms), asset.frames[frame].ms)
      assert.deepEqual([...data].map(ch => colors[ch.charCodeAt(0)-48]), asset.frames[frame].pixels, asset.name)
    })
  })
})

// Oracle: a patch with one changed pixel must have exactly its edited digest.
// Negative controls cover base pinning and source literal injection.
test('generate selection, patch verification and indexed upload', t => {
  const source = {name:'local/dot', slot:'icon', width:2, height:1,
    frames:[{ms:120, pixels:[palettes.grove[0], '']}]}
  const base = file(t, 'base.json', source)
  const patch = {v:'IDSP1', base:source.name, hash:digest(source),
    frames:[{source:0, ms:80, edits:[[1,2]]}]}
  const name = 'local/pair'
  const diff = file(t, 'diff.json', patch)
  const output = generate('--include', name, '--add', base, '--patch', name+'='+diff)
  assert.ok(output.includes('data: "12"'))
  assert.ok(output.includes(digest({...source, name, frames:[{ms:80,pixels:palettes.grove.slice(0,2)}]})))
  assert.ok(!output.includes('hero/scout'))
  const wrong = file(t, 'wrong.json', {...patch, hash:'0'.repeat(64)})
  assert.match(reject('--add', base, '--patch', name+'='+wrong).stderr, /revision/)
  const unsafe = file(t, 'bad.json', {...source, name:'x" => Err(Missing)'})
  assert.match(reject('--add', unsafe).stderr, /name/)
  const rgba = file(t, 'rgba.json', {...source, frames:[{ms:120,pixels:['#1010107f', palettes.grove[0]+'ff']}]})
  assert.match(reject('--include', source.name,'--add',rgba).stderr, /quantize/)
  assert.ok(generate('--include',source.name,'--add',rgba,'--quantize').includes('data: "01"'))
})

test('generator rejects unaccounted input before I/O', () => {
  for (const args of [['--add', 'missing', '--bad'], ['--include'], ['--patch','bad'], ['typo']]) {
    const result = reject(...args)
    assert.equal(result.status, 2)
    assert.equal(result.stdout, '')
    assert.ok(!result.stderr.includes('ENOENT'))
  }
})
