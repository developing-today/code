import test from 'node:test'
import assert from 'node:assert/strict'
import { createHash, webcrypto } from 'node:crypto'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { coreGraph, graphPlan, graphReader, graphQuery } from './graph.mjs'
import { nativeGraph } from './native-graph.mjs'

globalThis.crypto ??= webcrypto
const utf8 = s => new TextEncoder().encode(s)
const keyFor = bytes => 'sha256:' + createHash('sha256').update(bytes).digest('hex')
const name = 'hero/ember'
const data = utf8(' {"name": "hero/ember", "title":"夜 🌙"}\n')
const hash = keyFor(data)

test('native proposal preserves exact JSON bytes and attaches a queryable edge', async () => {
  // Oracle: native graph plan.rs Operation format and independent Node SHA-256.
  const plan = await graphPlan(name, data)
  assert.deepEqual(plan.operations, [
    { op: 'document', format: 'text', label: name, text: name },
    { op: 'document', format: 'json', label: hash, text: new TextDecoder().decode(data) },
    { op: 'link', relation: 'id.sprite/v1', from: '$0', to: '$1' },
  ])
  const read = graphReader(plan)
  assert.deepEqual(await read(name), data)
  assert.deepEqual(await read(hash), data)
  await assert.rejects(read('hero/other'), /unavailable/)
  const query = graphQuery(name)
  assert.equal(query.match[0].relation, plan.operations[2].relation)
  assert.deepEqual(query.where[2], { var: 'alias', key: 'label', value: name })
  assert.deepEqual(graphQuery(hash).where[2], { var: 'sprite', key: 'label', value: hash })
})

test('graph proposals reject extra operations, invalid input, alias redirects and hash drift', async () => {
  // Oracle: only the exact, inert three-operation envelope is importable.
  const plan = await graphPlan(name, data)
  const read = graphReader(plan)
  plan.operations[1].text = '{"url":"https://example.invalid"}'
  await assert.rejects(graphReader(plan)(name), /hash mismatch/)
  assert.deepEqual(await read(name), data)
  plan.operations[2].to = 'https://example.invalid'
  assert.throws(() => graphReader(plan))
  const extended = await graphPlan(name, data)
  extended.operations.push({ op: 'property', subject: '$1', key: 'foo', value: true })
  assert.throws(() => graphReader(extended))
  for (const bad of ['', ' x', 'x\n', 'sha256:bad', hash, 'é'.repeat(513)]) {
    await assert.rejects(graphPlan(bad, data))
  }
  for (const bad of [Uint8Array.of(255), utf8('[]'), utf8('null'), utf8('{}' + ' '.repeat(1 << 20))]) {
    await assert.rejects(graphPlan(name, bad))
  }
})

// Model the relevant id-web Core Graph route fields from apps_knowledge.rs.
// The model has no network access or filesystem persistence.
function fakeWeb() {
  const objects = new Map()
  const calls = []
  const request = async (path, options) => {
    calls.push(path)
    const url = new URL(path, 'https://example.invalid')
    assert.equal(url.pathname, '/api/core-graph/object')
    assert.equal(url.origin, 'https://example.invalid')
    assert.equal(options.mode, 'same-origin')
    assert.equal(options.redirect, 'error')
    if (options.method === 'POST') {
      const post = JSON.parse(options.body)
      assert.equal(post.owner, post.actor)
      objects.set(post.id, post)
      return Response.json({ ok: true, id: post.id })
    }
    const obj = objects.get(url.searchParams.get('id'))
    if (!obj || (obj.owner !== url.searchParams.get('viewer') && obj.object_policy !== 'public')) {
      return Response.json({ ok: false, status: 'unavailable' }, { status: 403 })
    }
    return Response.json({ ok: true, object_id: obj.id, body: obj.body, version: obj.version })
  }
  return { request, objects, calls }
}

test('Core Graph follows one local alias, preserves old pins, isolates owners and checks bytes', async () => {
  // Oracle: every name maps to its last successful write; old content remains pinned.
  const { request, objects, calls } = fakeWeb()
  const alice = coreGraph({ viewer: 'alice', request })
  const bob = coreGraph({ viewer: 'bob', owner: 'alice', request })
  await assert.rejects(bob.write(name, data), /owner/)
  await assert.rejects(coreGraph({ request }).write(name, data), /owner/)
  assert.equal(calls.length, 0)
  assert.equal(await alice.write(name, data), hash)
  await assert.rejects(bob.read(name), /unavailable/)
  await assert.rejects(bob.read(hash), /unavailable/)
  assert.deepEqual(await alice.read(name), data)
  const next = utf8('{"name":"hero/ember","ms":1234}')
  await alice.write(name, next)
  assert.deepEqual(await alice.read(name), next)
  assert.deepEqual(await alice.read(hash), data)
  const old = [...objects.values()].find(o => o.id.endsWith(hash))
  old.body = '{}'
  await assert.rejects(alice.read(hash), /hash mismatch/)
  const alias = [...objects.values()].find(o => o.id.endsWith(name))
  alias.body = alias.version = 'https://example.invalid/redirect'
  const before = calls.length
  await assert.rejects(alice.read(name), /alias/)
  assert.equal(calls.length - before, 1)
})

test('public Core Graph reads round-trip exact UTF-8 labels and reserved query characters', async () => {
  // Oracle: round trips via URLSearchParams preserve the full graph identity.
  const { request } = fakeWeb()
  const owner = 'a/b'
  const alice = coreGraph({ viewer: owner, request, visibility: 'public' })
  const reader = coreGraph({ owner, request })
  for (const ch of ['é', '/', '?', '&', '#', '+', '%', '=', ':', '🍎', ' ']) {
    const label = 'hero/' + ch + 'x'
    const body = utf8(JSON.stringify({ name: label }))
    assert.equal(await alice.write(label, body), keyFor(body))
    assert.deepEqual(await reader.read(label), body)
    assert.deepEqual(await reader.read(keyFor(body)), body)
  }
})

test('native host requires explicit write authority before invoking any binary', async () => {
  assert.throws(() => nativeGraph({ binary: 'id', store: '/tmp' }), /Absolute/)
  const graph = nativeGraph({ binary: '/no/binary', store: '/no/store' })
  await assert.rejects(graph.write(name, data), /disabled/)
  await assert.rejects(graph.read('sha256:oops'), /digest/)
})

test('native ID round trip, idempotency, ambiguous names and old pins', {
  skip: !process.env.ID_EXE && 'Set ID_EXE to an absolute project binary on Fleet',
}, async () => {
  // Oracle: the actual project CLI accepts our proposal and returns the original bytes.
  const store = await mkdtemp(join(tmpdir(), 'sprite-graph-'))
  try {
    const graph = nativeGraph({ binary: process.env.ID_EXE, store, allowWrite: true })
    assert.equal(await graph.write(name, data), hash)
    assert.equal(await graph.write(name, data), hash)
    assert.deepEqual(await graph.read(name), data)
    const second = utf8('{"name":"hero/ember","ms":100}')
    const key = await graph.write(name, second)
    await assert.rejects(graph.read(name), /Multiple/)
    assert.deepEqual(await graph.read(hash), data)
    assert.deepEqual(await graph.read(key), second)
  } finally {
    await rm(store, { recursive: true, force: true })
  }
})
