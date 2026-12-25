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

test('oracle (PBT): quantizeSprite idempotency, slotCompatibility, and resolveThemeManifest across 250 seeded cases', async () => {
  let state = 0x13579bdf
  const rand = n => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0
    return (state >>> 8) % n
  }
  const hex2 = n => n.toString(16).padStart(2, '0')
  const dynamicCatalog = {
    async resolve(key) {
      if (key === sprite.name || key === id || key === sha256) return { id, sprite }
      return { id, sprite: { ...sprite, name: key, width: 1, height: 1, frames: [{ ms: 40, pixels: ['#000000'] }] } }
    },
  }

  for (let i = 0; i < 250; i++) {
    const width = 1 + rand(5)
    const height = 1 + rand(4)
    const frameCount = 1 + rand(3)
    const frames = Array.from({ length: frameCount }, () => ({
      ms: 20 + rand(200),
      pixels: Array.from({ length: width * height }, () => {
        const mode = rand(4)
        if (mode === 0) return ''
        const rgb = `#${hex2(rand(256))}${hex2(rand(256))}${hex2(rand(256))}`
        if (mode === 1) return rgb
        const alpha = mode === 2 ? rand(128) : 128 + rand(128)
        return rgb + hex2(alpha)
      }),
    }))
    const candidate = { name: `user/s${i}`, slot: 'effect', width, height, frames }
    const once = quantizeSprite(candidate)
    const twice = quantizeSprite(once)
    assert.deepEqual(twice, once, `quantize idempotency ${i}`)
    for (const [fIdx, frame] of once.frames.entries()) {
      for (const [pIdx, px] of frame.pixels.entries()) {
        const orig = frames[fIdx].pixels[pIdx]
        if (orig === '' || (orig.length === 9 && parseInt(orig.slice(7), 16) < 128)) {
          assert.equal(px, '', `transparent pixel ${i}:${fIdx}:${pIdx}`)
        } else {
          assert.match(px, /^#[0-9a-f]{6}$/)
        }
      }
    }

    const compat = slotCompatibility(
      [{ slot: 'effect', width: 3, height: 1, frames: 2 }],
      [candidate],
    )
    const expectedOk = width === 3 && height === 1 && frameCount === 2
    assert.equal(compat[0].compatible, expectedOk)

    const theme = await resolveThemeManifest(dynamicCatalog, {
      theme_id: `theme-${i}`,
      base_theme: i % 2 === 0 ? 'tide' : 'unknown-palette',
      item_names: i % 3 === 0 ? ['array-not-map'] : { mote: `Gem ${i}` },
      slot_overrides: i % 4 === 0 ? ['bad-overrides'] : {
        effect: i % 5 === 0 ? 'user/mismatch' : sprite.name,
        toString: 'user/evil',
      },
    }, [request])
    assert.equal(theme.base_theme, i % 2 === 0 ? 'tide' : 'grove')
    assert.deepEqual(theme.item_names, i % 3 === 0 ? {} : { mote: `Gem ${i}` })
    if (i % 4 === 0) {
      assert.deepEqual(theme.resolved, {})
    } else if (i % 5 === 0) {
      assert.match(theme.skipped.effect, /Wrong sprite|Incompatible/)
    } else {
      assert.equal(theme.resolved.effect.asset.name, sprite.name)
    }
  }
})

test('oracle: codec and binding refuse prototype keys, boxed Strings, sparse arrays, and non-objects', async () => {
  const { validate } = await import('./codec.mjs')
  for (const baseTheme of ['__proto__', 'constructor', 'toString', 'hasOwnProperty', 'valueOf']) {
    const out = await resolveThemeManifest(catalog, { theme_id: 'fest', base_theme: baseTheme }, [])
    assert.equal(out.base_theme, 'grove', baseTheme)
  }

  const protoOverrides = JSON.parse('{"__proto__":"hero","toString":"user/evil"}')
  const protoResult = await resolveThemeManifest(
    {
      async resolve(key) {
        return {
          id,
          sprite: {
            ...sprite,
            name: key,
            slot: key === 'hero' ? '__proto__' : 'effect',
            width: 2,
            height: 2,
            frames: [{ ms: 100, pixels: ['#15182f', '#fff9e4', '', '#ff000080'] }],
          },
        }
      },
    },
    { theme_id: 'fest', slot_overrides: protoOverrides },
    [
      { slot: '__proto__', width: 2, height: 2, frames: 1 },
      { slot: 'toString', width: 2, height: 2, frames: 1 },
    ],
  )
  assert.equal(Object.getPrototypeOf(protoResult.resolved), Object.prototype)
  assert.equal(Object.hasOwn(protoResult.resolved, '__proto__'), false)
  assert.equal(Object.hasOwn(protoResult.skipped, '__proto__'), true)
  assert.match(protoResult.skipped['__proto__'], /Invalid sprite/)
  assert.equal(Object.hasOwn(protoResult.skipped, 'toString'), true)
  assert.match(protoResult.skipped.toString, /Incompatible|Wrong sprite/)

  const omitToString = await resolveThemeManifest(catalog, { theme_id: 'fest', slot_overrides: {} }, [
    { slot: 'toString', width: 2, height: 2, frames: 1 },
  ])
  assert.deepEqual(omitToString.resolved, {})
  assert.deepEqual(omitToString.skipped, {})

  const boxed = await resolveThemeManifest(
    catalog,
    { theme_id: 'fest', slot_overrides: new String('xy'), item_names: new String('abc') },
    [{ slot: '0', width: 2, height: 2, frames: 1 }],
  )
  assert.deepEqual(boxed.item_names, {})
  assert.deepEqual(boxed.resolved, {})
  assert.deepEqual(boxed.skipped, {})

  const sparse = new Array(4)
  sparse[0] = '#15182f'
  const sparseSprite = { name: 'hero', slot: 'avatar', width: 2, height: 2, frames: [{ ms: 100, pixels: sparse }] }
  assert.throws(() => validate(sparseSprite), /Invalid pixel data/)
  assert.throws(() => quantizeSprite(sparseSprite), /Invalid pixel data/)
  assert.throws(() => validate(null), /Invalid sprite object/)
  assert.throws(() => validate({ ...sparseSprite, frames: [null] }), /Invalid sprite frame/)
  await assert.rejects(() => bindSprite(catalog, null), /Invalid sprite request/)
  await assert.rejects(() => resolveThemeManifest(catalog, new String('x'), []), /Invalid theme manifest/)
})
