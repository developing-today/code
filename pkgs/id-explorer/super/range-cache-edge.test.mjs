import test from 'node:test'
import assert from 'node:assert/strict'
import {blake3Hex} from '../graph/blake3.mjs'
import {writeSegments} from './segments.mjs'
import {rangeCache} from './range-cache.mjs'

const enc = new TextEncoder()
const digest = bytes => 'content/raw-blake3-256.' + blake3Hex(bytes instanceof Uint8Array ? bytes : enc.encode(String(bytes)))
const graph = {
  digest,
  descriptor: o => digest(JSON.stringify(o)),
  pack: ({objects, blobs}) => Buffer.from(JSON.stringify([
    Array.from(objects),
    Buffer.from(blobs.values().next().value).toString('base64'),
  ])),
  unpack: body => {
    const [rows, data] = JSON.parse(Buffer.from(body).toString())
    const blob = Buffer.from(data, 'base64')
    return {objects: new Map(rows), blobs: new Map([[digest(blob), blob]])}
  },
}

test('rangeCache evicts single-page LRU cleanly without negative or drifting byte counts', async () => {
  const blocks = new Map()
  const payload = Uint8Array.from({length: 4096}, (_, i) => i & 0xff)
  const root = await writeSegments([payload], (k, b) => blocks.set(k, b), {chunkBytes: 1024, graph})

  const cache = rangeCache({
    owner: 'user:test',
    root,
    get: async id => blocks.get(id),
    authorize: async () => true,
    graph,
    pageBytes: 1024,
    maxBytes: 1024,
    maxPages: 1,
  })

  const first = await cache.read('user:test', 0, 1024)
  assert.deepEqual(first, payload.subarray(0, 1024))
  assert.equal(cache.stats().bytes, 1024)
  assert.equal(cache.stats().pages, 1)

  const second = await cache.read('user:test', 1024, 2048)
  assert.deepEqual(second, payload.subarray(1024, 2048))
  assert.equal(cache.stats().bytes, 1024)
  assert.equal(cache.stats().pages, 1)
  assert.equal(cache.stats().evictions, 1)

  cache.clear()
  assert.equal(cache.stats().bytes, 0)
  assert.equal(cache.stats().pages, 0)
})
