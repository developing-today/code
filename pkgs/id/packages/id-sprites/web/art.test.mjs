// Run with node --test web/art.test.mjs.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { art, palettes } from './art.mjs'

const byName = new Map(art.map(a => [a.name, a]))

test('palette and raster oracles: unambiguous 5-bit swatches, 24x24 row-major pixels and integer durations', t => {
  assert.equal(byName.size,art.length)
  assert.ok(art.length >= 330)
  assert.ok(Object.keys(palettes).length >= 8)
  for(const palette of Object.values(palettes)) {
    assert.equal(palette.length,32)
    assert.equal(new Set(palette).size,32)
    for(const ink of palette) assert.match(ink,/^#[0-9a-f]{6}$/)
  }
  const allowed = new Set(['',...palettes.grove])
  let frames = 0, animated = 0
  for(const sprite of art) {
    assert.match(sprite.name,/^[a-z]+\/[a-z0-9-]+$/)
    assert.match(sprite.slot,/^[a-z0-9-]+$/)
    assert.equal(sprite.width,24)
    assert.equal(sprite.height,24)
    assert.ok(sprite.tags.length)
    assert.ok(sprite.frames.length)
    for(const {ms,pixels} of sprite.frames) {
      assert.ok(Number.isInteger(ms) && ms>=20 && ms<=10000)
      assert.equal(pixels.length,sprite.width*sprite.height)
      assert.ok(pixels.some(Boolean),sprite.name)
      assert.ok(pixels.every(p=>allowed.has(p)),sprite.name)
      frames++
    }
    if(sprite.frames.length > 1) {
      const first = sprite.frames[0].pixels
      assert.ok(sprite.frames.some(f=>f.pixels.some((p,i)=>p!==first[i])),sprite.name)
      animated++
    }
  }
  t.diagnostic(art.length+' originals including '+animated+' animated, '+frames+' frames')
})

test('variant oracle: all replacements in the scout set preserve geometry and timing',()=>{
  const scout=byName.get('hero/scout')
  const variants=art.filter(a=>a.variantOf)
  assert.ok(variants.length>=4)
  for(const a of variants) {
    const base=byName.get(a.variantOf)
    assert.equal(a.slot,base.slot)
    assert.equal(a.width,base.width)
    assert.equal(a.height,base.height)
    assert.deepEqual(a.frames.map(f=>f.ms),base.frames.map(f=>f.ms))
    assert.notDeepEqual(a.frames,base.frames)
  }
  assert.deepEqual(scout.frames.map(f=>f.ms),Array(8).fill(110))
})

test('tile oracle: each set spans all NESW masks, and paths reach exactly the claimed edges',()=>{
  const sets=new Map()
  for(const a of art.filter(a=>a.tileset)) {
    if(!sets.has(a.tileset)) sets.set(a.tileset,new Set())
    const masks=sets.get(a.tileset)
    assert.ok(!masks.has(a.mask))
    masks.add(a.mask)
    assert.equal(a.slot,a.name.split('/')[0]+'-'+a.mask)
    if(a.name.startsWith('path/')) {
      const p=a.frames[0].pixels
      const sides=[i=>i,i=>i*24+23,i=>23*24+i,i=>i*24]
      const actual=sides.reduce((bits,offset,index)=>
        bits|(Array.from({length:24},(_,i)=>p[offset(i)]).some(Boolean)?1<<index:0),0)
      assert.equal(actual,a.mask,a.name)
    }
  }
  assert.ok(sets.size>=13)
  for(const masks of sets.values()) assert.deepEqual([...masks].sort((a,b)=>a-b),Array.from({length:16},(_,i)=>i))
})
