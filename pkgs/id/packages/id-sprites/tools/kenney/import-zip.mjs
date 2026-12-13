// Offline ZIP reader for the studio. Paths identify in-memory rasters only.
// No archive member ever becomes a filesystem path or an executable URL.
const MiB = 1 << 20
const maxArchive = 256 * MiB
const maxImage = 32 * MiB
const maxTotal = 512 * MiB
const maxEntries = 20000
const utf8 = new TextDecoder('utf-8', { fatal: true })

function zipCheck(ok, message = 'Invalid ZIP directory') {
  if (!ok) throw new Error(message)
}

const crcTable = Uint32Array.from({ length: 256 }, (_, c) => {
  for (let bit = 0; bit < 8; bit++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0)
  return c >>> 0
})

async function extract(entry) {
  const { data, size, method, crc } = entry
  let bytes
  if (method === 0) {
    zipCheck(data.length === size, 'Invalid stored size')
    bytes = data.slice()
  } else {
    zipCheck(method === 8, 'Only stored and deflated images are supported')
    const reader = new Blob([data]).stream().pipeThrough(new DecompressionStream('deflate-raw')).getReader()
    bytes = new Uint8Array(size)
    let offset = 0
    try {
      for (;;) {
        const { value, done } = await reader.read()
        if (done) break
        zipCheck(offset + value.length <= size, 'Inflated size exceeds ZIP declaration')
        bytes.set(value, offset)
        offset += value.length
      }
      zipCheck(offset === size, 'Incomplete ZIP member')
    } finally {
      await reader.cancel()
    }
  }
  let c = 0xffffffff
  for (const b of bytes) c = (c >>> 8) ^ crcTable[(c ^ b) & 255]
  zipCheck((~c >>> 0) === crc, 'ZIP member CRC mismatch')
  return bytes
}

function directory(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  const u16 = i => view.getUint16(i, true)
  const u32 = i => view.getUint32(i, true)
  const records = []
  const names = new Set()
  let end = bytes.length - 22
  const first = Math.max(end - 65535, 0)
  while (end >= first && (u32(end) !== 0x06054b50 || end + 22 + u16(end + 20) !== bytes.length)) end--
  zipCheck(end >= first, 'Missing ZIP directory')
  const count = u16(end + 10)
  zipCheck(!u32(end + 4) && u16(end + 8) === count && count && count <= maxEntries,
    'Empty, oversized or split ZIP')
  let cursor = u32(end + 16)
  zipCheck(cursor + u32(end + 12) === end)
  let total = 0
  for (let i = 0; i < count; i++) {
    zipCheck(cursor + 46 <= end && u32(cursor) === 0x02014b50)
    const flags = u16(cursor + 8)
    const method = u16(cursor + 10)
    const crc = u32(cursor + 16)
    const length = u32(cursor + 20)
    const size = u32(cursor + 24)
    const nameSize = u16(cursor + 28)
    const offset = u32(cursor + 42)
    const kind = u32(cursor + 38) >>> 28
    const next = cursor + 46 + nameSize + u16(cursor + 30) + u16(cursor + 32)
    zipCheck(next <= end && nameSize > 0 && nameSize <= 1024 && !u16(cursor + 34))
    zipCheck(!(flags & 0x41) && [0, 4, 8].includes(kind), 'Encrypted or special ZIP member')
    const raw = bytes.subarray(cursor + 46, cursor + 46 + nameSize)
    const source = utf8.decode(raw)
    const isDir = source.endsWith('/')
    const parts = (isDir ? source.slice(0, -1) : source).split('/')
    zipCheck(!/[\x00-\x1f\\:]/.test(source) && parts.every(s => s && s !== '.' && s !== '..'),
      'Unsafe ZIP path')
    const name = parts.map(s => s.toLowerCase().replace(/[^a-z0-9_.-]+/g, '-')).join('/')
    zipCheck(offset + 30 <= u32(end + 16) && u32(offset) === 0x04034b50)
    const start = offset + 30 + nameSize + u16(offset + 28)
    zipCheck(start + length <= u32(end + 16) && u16(offset + 26) === nameSize &&
      u16(offset + 6) === flags && u16(offset + 8) === method &&
      raw.every((value, index) => bytes[offset + 30 + index] === value),
    'Conflicting ZIP headers')
    if (!(flags & 8)) {
      zipCheck(u32(offset + 14) === crc && u32(offset + 18) === length && u32(offset + 22) === size,
        'Conflicting ZIP sizes or CRC')
    }
    cursor = next
    if (isDir) continue
    zipCheck(!names.has(name), 'Duplicate ZIP path')
    names.add(name)
    const match = name.match(/\.(png|jpe?g|webp|gif)$/)
    const tiles = /(^|\/)tilesheet\.txt$/.test(name)
    if (!match && !tiles) continue
    total += size
    zipCheck(size && size <= (tiles ? 65536 : maxImage) && total <= maxTotal, 'ZIP size limit exceeded')
    records.push({ name, source, ext: match?.[1], data: bytes.subarray(start, start + length), size, method, crc })
  }
  zipCheck(cursor === end)
  return records
}

function describe(bytes, ext) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  const text = (offset, n) => String.fromCharCode(...bytes.subarray(offset, offset + n))
  let width, height
  if (ext === 'png') {
    zipCheck(bytes.length >= 24 && v.getUint32(0) === 0x89504e47 && v.getUint32(4) === 0x0d0a1a0a &&
      text(12, 4) === 'IHDR', 'Invalid PNG')
    width = v.getUint32(16)
    height = v.getUint32(20)
  } else if (ext === 'gif') {
    zipCheck(bytes.length >= 10 && /^GIF8[79]a$/.test(text(0, 6)), 'Invalid GIF')
    width = v.getUint16(6, true)
    height = v.getUint16(8, true)
  } else if (ext === 'webp') {
    zipCheck(text(0, 4) === 'RIFF' && text(8, 4) === 'WEBP', 'Invalid WebP')
    return {}
  } else {
    zipCheck(bytes[0] === 255 && bytes[1] === 216 && bytes[2] === 255, 'Invalid JPEG')
    return {}
  }
  zipCheck(width && height && width * height <= 64 * 1024 * 1024, 'Image dimensions exceed limit')
  return { width, height }
}

// Kenney's packed sheets omit the spacing in the corresponding Tilesheet.txt.
function tileSheet(asset, text, remaining) {
  if (!text || !/\/(tilemap|tilesheet)(?:_packed)?\.png$/i.test(asset.name)) return 0
  const dimensions = text.match(/tile size[^\d\n]*(\d+)px\s*[x×]\s*(\d+)px/i)
  const columns = Number(text.match(/\(horizontal\)[^\d\n]*(\d+)/i)?.[1])
  const rows = Number(text.match(/\(vertical\)[^\d\n]*(\d+)/i)?.[1])
  if (!dimensions || !columns || !rows || columns * rows > remaining) return 0
  const w = Number(dimensions[1]), h = Number(dimensions[2])
  const spacing = /_packed\.png$/i.test(asset.name) ? 0 :
    Number(text.match(/space between tiles[^\d\n]*(\d+)px/i)?.[1] || 0)
  if (!w || !h || asset.width !== w * columns + (columns - 1) * spacing ||
      asset.height !== h * rows + (rows - 1) * spacing) return 0
  asset.grid = { tileWidth: w, tileHeight: h, columns, rows, spacing, margin: 0 }
  asset.frames = Array.from({ length: columns * rows }, (_, i) => ({
    name: String(i), x: (i % columns) * (w + spacing), y: Math.floor(i / columns) * (h + spacing), w, h
  }))
  return asset.frames.length
}

/** Open a local File or Blob. Read paths belong to this pack alone. */
export async function openPack(file, slug) {
  zipCheck(typeof slug === 'string' && /^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(slug), 'Invalid pack slug')
  zipCheck(file?.size > 0 && file.size <= maxArchive, 'ZIP size limit exceeded')
  const bytes = new Uint8Array(await file.arrayBuffer())
  zipCheck(bytes.length === file.size, 'Incomplete ZIP')
  const entries = directory(bytes)
  const assets = []
  const blobs = new Map()
  const sidecars = entries.filter(e => !e.ext)
  const tiles = sidecars.length === 1 ? new TextDecoder().decode(await extract(sidecars[0])) : null
  let remaining = 100000
  for (const e of entries) {
    if (!e.ext) continue
    const image = await extract(e)
    const info = describe(image, e.ext)
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', image))
    const sha256 = Array.from(digest, b => b.toString(16).padStart(2, '0')).join('')
    const path = 'blob/' + sha256 + '.' + e.ext
    const asset = { name: 'kenney/' + slug + '/' + e.name, path, source: e.source, sha256, kind: 'image', ...info }
    remaining -= tileSheet(asset, tiles, remaining)
    assets.push(asset)
    blobs.set(path, e)
  }
  zipCheck(assets.length, 'No supported images in the ZIP')
  return {
    assets,
    async read(path) {
      zipCheck(blobs.has(path), 'Unknown pack image')
      return extract(blobs.get(path))
    }
  }
}
