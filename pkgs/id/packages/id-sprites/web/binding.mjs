// Bridge for Sprites.Request / Sprites.Reply. The catalog owns I/O and
// verifies the graph descriptor and blob before conversion to indexed ink.
import { palettes } from './art.mjs'
import { hashOf } from './assets.mjs'
import { check, checkSlotCompatible, hex, isPlainObject, range, validName, validate } from './codec.mjs'

const graphId = /^content\/raw-blake3-256\.[0-9a-f]{64}$/
const ink = ['', ...palettes.grove]
const indexes = new Map(ink.map((color, i) => [color, i]))
const channels = color => [1,3,5].map(offset => parseInt(color.slice(offset, offset+2), 16))
const colors = palettes.grove.map(channels)

// Same deterministic nearest RGB rule and first-match tie break as the
// offline generator. Per-sprite memoization bounds the life of user colors.
export function quantizeSprite(sprite) {
  const {name,slot,width,height,frames} = validate(sprite)
  const cache = new Map(indexes)
  function nearest(color) {
    const key = color.toLowerCase()
    if (cache.has(key)) return ink[cache.get(key)]
    if (key.length === 9 && parseInt(key.slice(7),16) < 128) return ''
    const [r,g,b] = channels(key)
    let best = 0, distance = Infinity
    for (const [i,[x,y,z]] of colors.entries()) {
      const d = (r-x)**2 + (g-y)**2 + (b-z)**2
      if (d < distance) { distance=d; best=i+1 }
    }
    cache.set(key,best)
    return ink[best]
  }
  return {name,slot,width,height,frames:frames.map(({ms,pixels}) => ({ms,pixels:pixels.map(nearest)}))}
}

export async function bindSprite(catalog, request) {
  check(isPlainObject(request), 'Invalid sprite request')
  const {key,slot,width,height,frames} = request
  check(typeof key === 'string' && key.length <= 240,'Invalid sprite key')
  const pin = key.replace(/^sha256:/,'')
  const byId = key.startsWith('content/raw-blake3-256.')
  const byHash = key.startsWith('sha256:') || hex.test(key)
  check(byId ? graphId.test(key) : byHash ? hex.test(pin) : validName(key),'Invalid sprite key')
  check(validName(slot) && range(width,1,512) && range(height,1,512) &&
    range(frames,1,120) && width * height * frames <= 600000,'Invalid sprite request')
  const {id,sprite} = await catalog.resolve(key)
  validate(sprite)
  check(graphId.test(id) && (byId ? key === id : byHash || key === sprite.name),'Wrong sprite revision')
  check(sprite.slot === slot && sprite.width === width && sprite.height === height &&
    sprite.frames.length === frames,'Incompatible sprite')
  const indexed = quantizeSprite(sprite)
  const [sha256,hash] = await Promise.all([hashOf(sprite),hashOf(indexed)])
  if (byHash) check(sha256 === pin,'Wrong sprite SHA-256')
  const asset = {...indexed,hash,frames:indexed.frames.map(({ms,pixels}) =>
    ({ms,pixels:pixels.map(color => indexes.get(color))}))}
  return {key,id,sha256,asset}
}

export function slotCompatibility(requests, candidates) {
  check(Array.isArray(requests) && Array.isArray(candidates), 'Expected request and candidate arrays')
  const bySlot = new Map(candidates.map(item => [item?.slot, item]))
  return requests.map(spec => {
    const candidate = bySlot.get(spec?.slot)
    if (!candidate) return { slot: spec?.slot ?? '', compatible: false, reason: 'Missing candidate' }
    const result = checkSlotCompatible(spec, candidate)
    return { slot: spec.slot, compatible: result.ok, reason: result.reason }
  })
}

const setOwn = (target, key, value) => {
  Object.defineProperty(target, key, { value, enumerable: true, writable: true, configurable: true })
}

export async function resolveThemeManifest(catalog, manifest, baseSlots) {
  check(isPlainObject(manifest), 'Invalid theme manifest')
  check(typeof manifest.theme_id === 'string' && validName(manifest.theme_id), 'Invalid theme_id')
  const overrides = isPlainObject(manifest.slot_overrides) ? manifest.slot_overrides : {}
  const resolved = {}
  const skipped = {}
  for (const spec of baseSlots) {
    const key = Object.hasOwn(overrides, spec.slot) ? overrides[spec.slot] : undefined
    if (!key) continue
    try {
      setOwn(resolved, spec.slot, await bindSprite(catalog, { ...spec, key }))
    } catch (error) {
      setOwn(skipped, spec.slot, error.message)
    }
  }
  return {
    theme_id: manifest.theme_id,
    base_theme: typeof manifest.base_theme === 'string' && Object.hasOwn(palettes, manifest.base_theme)
      ? manifest.base_theme : 'grove',
    item_names: isPlainObject(manifest.item_names) ? { ...manifest.item_names } : {},
    resolved,
    skipped,
  }
}
