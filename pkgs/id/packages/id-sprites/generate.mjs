// Usage: node generate.mjs [--include NAME]... [--add ASSET.json]...
//                         [--patch NAME=PATCH.json]... [--quantize]
// stdout is Gallery.roc. Unknown, positional and valueless args are errors.
// Parse the entire command before loading the catalog or reading any files.
import { createHash, webcrypto } from 'node:crypto'
import { readFileSync } from 'node:fs'

const fail = message => { throw Error(message) }
const usage = message => {
  console.error(message)
  process.exit(2)
}
const args = process.argv.slice(2)
const included = new Set()
const extra = []
const patches = []
let quantize = false
for (let i = 0; i < args.length; i++) {
  const flag = args[i]
  if (flag === '--quantize') {
    quantize = true
    continue
  }
  if (!['--include', '--add', '--patch'].includes(flag)) usage('Unknown argument: ' + flag)
  const value = args[++i]
  if (!value || value.startsWith('-')) usage('Missing value for ' + flag)
  if (flag === '--add') extra.push(value)
  else if (flag === '--include') included.add(value)
  else {
    const sep = value.indexOf('=')
    if (sep < 1 || sep === value.length - 1) usage('Expected --patch NAME=FILE, got ' + value)
    patches.push([value.slice(0,sep), value.slice(sep+1)])
  }
}

globalThis.crypto ??= webcrypto
const { art, palettes } = await import('./web/art.mjs')
const { applyDiff, encode, validate } = await import('./web/assets.mjs')
const all = [...art]
for (const path of extra) {
  const data = JSON.parse(readFileSync(path, 'utf8'))
  if (Array.isArray(data)) all.push(...data)
  else all.push(data)
}
for (const [name, path] of patches) {
  const patch = JSON.parse(readFileSync(path, 'utf8'))
  const base = all.find(asset => asset.name === patch.base)
  if (!base) fail('Missing base for ' + name)
  all.push(await applyDiff(base, patch, name))
}

const quote = JSON.stringify
const rgb = hex => {
  if (typeof hex !== 'string' || !/^#[a-fA-F0-9]{6}$/.test(hex)) fail('Invalid color: ' + hex)
  return [1, 3, 5].map(offset => parseInt(hex.slice(offset, offset + 2), 16))
}
function nearest(color, choices) {
  let best = 0, distance = Infinity
  choices.forEach((candidate, index) => {
    const d = candidate.reduce((total, channel, i) => total + (channel - color[i]) ** 2, 0)
    if (d < distance) { distance = d; best = index }
  })
  return best
}
const themes = Object.keys(palettes)
const grove = palettes.grove.map(rgb)
for (const theme of themes) {
  if (!/^[a-z0-9-]+$/.test(theme)) fail('Invalid theme ' + theme)
  if (palettes[theme].length !== 32) fail('Expected 32 colors in ' + theme)
  palettes[theme].forEach(rgb)
}
const codes = new Map(palettes.grove.map((color, i) => [color.toLowerCase(), i + 1]))
if (codes.size !== 32) fail('Grove palette has ambiguous colors')
codes.set('', 0)
function indexFor(color, name) {
  if (typeof color !== 'string') fail('Invalid pixel in ' + name)
  const exact = codes.get(color.toLowerCase())
  if (exact !== undefined) return exact
  if (!quantize) fail(name + ' uses ' + color + ' outside grove. Supply --quantize for nearest colors.')
  if (color.length === 9 && parseInt(color.slice(7), 16) < 128) return 0
  const channels = rgb(color.slice(0,7))
  const code = nearest(channels, grove) + 1
  codes.set(color.toLowerCase(), code)
  return code
}

// Match the xterm palette exposed by ID's screen/1 renderer. Avoid entries
// 0–15, which are terminal-specific. Zero is reserved for transparent ink.
const xterm = []
const levels = [0, 95, 135, 175, 215, 255]
for (const r of levels) for (const g of levels) for (const b of levels) xterm.push([r, g, b])
for (let step = 8; step < 239; step += 10) xterm.push([step, step, step])
const ansi = palette => [0, ...palette.map(color => 16 + nearest(rgb(color), xterm))]
const names = new Set()
const groups = new Map()
const records = []
const hashes = []
for (const { name, slot, width, height, frames } of all) {
  if (included.size && !included.has(name)) continue
  // validate also restricts names/slots to literal-safe characters.
  validate({name, slot, width, height, frames})
  if (names.has(name)) fail('Duplicate asset ' + name)
  names.add(name)
  const encoded = []
  const source = frames.map(({ ms, pixels }) => {
    const indexes = pixels.map(color => indexFor(color, name))
    // ASCII 48..80 avoids quotes, escapes, interpolation and UTF-8 conversion.
    const data = indexes.map(index => String.fromCharCode(index + 48)).join('')
    encoded.push('                { ms: ' + ms + ', data: ' + quote(data) + ' },')
    return { ms, pixels: indexes.map((index, i) =>
      index === 0 ? '' : palettes.grove[index - 1].toLowerCase() === pixels[i].toLowerCase()
        ? pixels[i] : palettes.grove[index - 1]) }
  })
  const hash = createHash('sha256').update(encode({ name, slot, width, height, frames: source })).digest('hex')
  hashes.push('        ' + quote(hash) + ' => ' + quote(name))
  if (!groups.has(slot)) groups.set(slot, [])
  groups.get(slot).push(name)
  records.push([
    '        ' + quote(name) + ' => Ok({',
    '            slot: ' + quote(slot) + ', hash: ' + quote(hash) + ',',
    '            width: ' + width + ', height: ' + height + ',',
    '            frames: [',
    ...encoded,
    '            ],',
    '        })',
  ].join('\n'))
}
for (const name of included) if (!names.has(name)) fail('Missing requested asset ' + name)
if (names.size === 0) fail('Empty catalog')
function paletteArms(render) {
  return [
    ...themes.filter(t => t !== 'grove').map(t => '        ' + quote(t) + ' => ' + quote(render(palettes[t]))),
    '        _ => ' + quote(render(palettes.grove)),
  ]
}

console.log([
  '# Generated by node generate.mjs. Edit web/art.mjs or pass --add, then regenerate.',
  'Gallery := {}.{',
  '    names : List(Str)',
  '    names = [',
  ...Array.from(names, name => '        ' + quote(name) + ','),
  '    ]',
  '',
  '    themes : List(Str)',
  '    themes = ' + quote(themes),
  '',
  '    palette : Str -> List(Str)',
  '    palette = |theme| match theme {',
  ...paletteArms(colors => ['', ...colors]),
  '    }',
  '',
  '    ansi : Str -> List(U8)',
  '    ansi = |theme| match theme {',
  ...paletteArms(ansi),
  '    }',
  '',
  '    for_slot : Str -> List(Str)',
  '    for_slot = |slot| match slot {',
  ...Array.from(groups, ([key, members]) => '        ' + quote(key) + ' => ' + quote(members)),
  '        _ => []',
  '    }',
  '',
  '    by_hash : Str -> Str',
  '    by_hash = |digest| match digest {',
  ...hashes,
  '        _ => ""',
  '    }',
  '',
  '    lookup : Str -> Try({ slot : Str, hash : Str, width : U64, height : U64, frames : List({ ms : U64, data : Str }) }, [Missing])',
  '    lookup = |name| match name {',
  ...records,
  '        _ => Err(Missing)',
  '    }',
  '}',
].join('\n'))
