import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { crc32, deflateRawSync } from 'node:zlib'
import { openPack } from './import-zip.mjs'

const png = readFileSync(new URL('./tiny-town/town.png', import.meta.url))
const digest = '3a54d99ecde790d4fdea207a3644cf130fc56fa838f1beb1507c185a95b8e902'

function zip(items) {
  const files = [], directory = []
  let offset = 0
  for (const { name, data = png, deflate, size = data.length, crc = crc32(data), flags = 0, kind = 8 } of items) {
    const path = Buffer.from(name)
    const body = deflate ? deflateRawSync(data) : data
    const head = Buffer.alloc(30), central = Buffer.alloc(46)
    head.writeUInt32LE(0x04034b50)
    head.writeUInt16LE(20, 4)
    head.writeUInt16LE(flags, 6)
    head.writeUInt16LE(deflate ? 8 : 0, 8)
    head.writeUInt32LE(crc, 14)
    head.writeUInt32LE(body.length, 18)
    head.writeUInt32LE(size, 22)
    head.writeUInt16LE(path.length, 26)
    central.writeUInt32LE(0x02014b50)
    head.copy(central, 6, 4)
    central.writeUInt32LE(kind * 0x10000000, 38)
    central.writeUInt32LE(offset, 42)
    directory.push(central, path)
    files.push(head, path, body)
    offset += head.length + path.length + body.length
  }
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50)
  end.writeUInt16LE(items.length, 8)
  end.writeUInt16LE(items.length, 10)
  end.writeUInt32LE(Buffer.concat(directory).length, 12)
  end.writeUInt32LE(offset, 16)
  return new Blob([...files, ...directory, end])
}

test('local ZIPs preserve image identity and recover packed Kenney tiles', async () => {
  const sheet = 'Tile size • 16px × 16px\nSpace between tiles • 1px × 1px\n' +
    'Total tiles (horizontal) • 12 tiles\nTotal tiles (vertical) • 11 tiles'
  const file = zip([
    { name: 'Tilemap/tilemap_packed.png', deflate: true },
    { name: 'My Copy.PNG' },
    { name: 'Tilesheet.txt', data: Buffer.from(sheet) },
    { name: 'Visit.url', data: Buffer.from('link') }
  ])
  const { read, assets } = await openPack(file, 'tiny-town')
  assert.equal(assets.length, 2)
  const tile = assets.find(a => a.frames)
  assert.equal(tile.name, 'kenney/tiny-town/tilemap/tilemap_packed.png')
  assert.equal(tile.path, 'blob/' + digest + '.png')
  assert.equal(tile.sha256, digest)
  assert.equal(tile.frames.length, 132)
  assert.deepEqual(tile.frames[37], { name: '37', x: 16, y: 48, w: 16, h: 16 })
  assert.equal(assets.find(a => a.name.endsWith('/my-copy.png')).path, tile.path)
  const bytes = await read(tile.path)
  assert.deepEqual(Buffer.from(bytes), png)
  bytes.fill(0)
  assert.deepEqual(Buffer.from(await read(tile.path)), png)
  await assert.rejects(read('../other'), /Unknown/)
})

test('deflate read and ZIP limits', async () => {
  const file = zip([{ name: 'tile.png', deflate: true }])
  const { read, assets } = await openPack(file, 'demo')
  assert.deepEqual(Buffer.from(await read(assets[0].path)), png)
  await assert.rejects(openPack(file, '../demo'), /slug/)
  await assert.rejects(openPack(new Blob([png]), 'demo'), /directory/)
  await assert.rejects(openPack({ size: 300 * 1024 * 1024 }, 'demo'), /size/)
  for (const item of [
    { crc: 123 }, { size: 99999999 }, { size: 1, deflate: true }, { size: 1 },
    { flags: 1 }, { kind: 10 }, { data: Buffer.from('invalid') },
    { name: 'a/../bad.png' }, { name: '/bad.png' }, { name: 'bad\\path.png' }
  ]) {
    await assert.rejects(openPack(zip([{ name: 'tile.png', ...item }]), 'demo'))
  }
  await assert.rejects(openPack(zip([{ name: 'A.png' }, { name: 'a.png' }]), 'demo'), /Duplicate/)
})
