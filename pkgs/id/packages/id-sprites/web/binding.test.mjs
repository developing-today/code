import assert from 'node:assert/strict'
import { createHash,webcrypto } from 'node:crypto'
import { test } from 'node:test'
import { art } from './art.mjs'
import { bindSprite, quantizeSprite, resolveThemeManifest, slotCompatibility } from './binding.mjs'

globalThis.crypto ??= webcrypto
const id = 'content/raw-blake3-256.'+'a'.repeat(64)
const sprite = {
  name:'user/ember',slot:'effect',width:3,height:1,
  frames:[{ms:110,pixels:['#ffc94d','#0000007f','#15182fff']},{ms:50,pixels:['','#ffc94c','#ffc94c80']}]
}
const request = {key:sprite.name,slot:sprite.slot,width:3,height:1,frames:2}
const digest = item => createHash('sha256').update(JSON.stringify(item)).digest('hex')
const sha256 = digest(sprite)
const catalog = {resolve:async () => ({id,sprite})}

// Oracle: fixed samples lie one blue unit from Grove gold or precisely
// on the dark ink. Alpha 127 is clear and 128 is opaque. The two SHA-256
// values are calculated independently by Node over canonical documents.
test('Roc binding distinguishes source and ink-mapped hashes and preserves time',async () => {
  const indexed = {...sprite,frames:[
    {ms:110,pixels:['#ffc94c','','#15182f']},
    {ms:50,pixels:['','#ffc94c','#ffc94c']}
  ]}
  for (const key of [sprite.name,id,sha256,'sha256:'+sha256]) {
    const reply = await bindSprite(catalog,{...request,key})
    assert.deepEqual(reply,{key,id,sha256,asset:{...sprite,hash:digest(indexed),frames:[
      {ms:110,pixels:[13,0,1]}, {ms:50,pixels:[0,13,13]}
    ]}})
  }
  assert.equal(digest(sprite),sha256)
})

// Oracle: all built-in frames already use exactly the Grove palette.
test('Roc conversion leaves every stock pixel and duration unchanged',() => {
  for (const item of art) assert.deepEqual(quantizeSprite(item).frames,item.frames,item.name)
})

test('bad references and invalid geometry fail before any catalog calls',async () => {
  const noReads = {resolve:() => assert.fail('unexpected catalog call')}
  for (const patch of [{key:'../unsafe'},{key:'sha256:abc'},{key:'content/raw-blake3-256.xyz'},
    {width:0},{height:513},{frames:121},{slot:''}]) {
    await assert.rejects(bindSprite(noReads,{...request,...patch}),/Invalid sprite/)
  }
})

test('a different name, graph ID, hash or contract cannot fulfill the request',async () => {
  for (const patch of [{key:'user/other'},{key:id.replace(/a$/,'b')},{key:'0'.repeat(64)},
    {width:2},{height:2},{frames:1},{slot:'hero'}]) {
    await assert.rejects(bindSprite(catalog,{...request,...patch}),/Wrong sprite|Incompatible/)
  }
})

test('oracle: slotCompatibility and resolveThemeManifest validate dimensions and preserve fallbacks', async () => {
  const wrong = { ...sprite, width: 2, frames: [{ ms: 110, pixels: ['', ''] }] }
  assert.deepEqual(slotCompatibility([request], [sprite]), [{ slot: 'effect', compatible: true, reason: null }])
  assert.deepEqual(slotCompatibility([request], [wrong]), [{ slot: 'effect', compatible: false, reason: 'Dimension mismatch' }])
  assert.deepEqual(slotCompatibility([request], []), [{ slot: 'effect', compatible: false, reason: 'Missing candidate' }])

  const pack = await resolveThemeManifest(catalog, {
    theme_id: 'winter-fair',
    base_theme: 'tide',
    item_names: { mote: 'Snowflake' },
    slot_overrides: { effect: sprite.name, hero: 'user/missing' },
  }, [request, { key: 'hero/scout', slot: 'hero', width: 24, height: 24, frames: 8 }])
  assert.equal(pack.theme_id, 'winter-fair')
  assert.equal(pack.base_theme, 'tide')
  assert.equal(pack.item_names.mote, 'Snowflake')
  assert.equal(pack.resolved.effect.asset.name, sprite.name)
  assert.match(pack.skipped.hero, /Wrong sprite|Incompatible/)
})
