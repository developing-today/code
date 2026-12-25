// Content-addressed immutable pointer-DAG for Bar/booth theme undo & history.
// Undo and jump append new head nodes with revertTo pointers without duplicating
// or rewriting theme payloads.

const K = new Uint32Array([
  0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
  0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
  0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
  0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
  0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
  0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
  0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
  0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2,
])
const rotr = (x, n) => (x >>> n) | (x << (32 - n))
const utf8 = new TextEncoder()

function sha256Hex(str) {
  const src = utf8.encode(String(str))
  const bitLen = src.length * 8
  const padLen = ((src.length + 9 + 63) & ~63)
  const buf = new Uint8Array(padLen)
  buf.set(src)
  buf[src.length] = 0x80
  const view = new DataView(buf.buffer)
  view.setUint32(padLen - 8, Math.floor(bitLen / 0x100000000), false)
  view.setUint32(padLen - 4, bitLen >>> 0, false)
  let h0=0x6a09e667,h1=0xbb67ae85,h2=0x3c6ef372,h3=0xa54ff53a,
      h4=0x510e527f,h5=0x9b05688c,h6=0x1f83d9ab,h7=0x5be0cd19
  const w = new Uint32Array(64)
  for (let i = 0; i < padLen; i += 64) {
    for (let t = 0; t < 16; t++) w[t] = view.getUint32(i + t * 4, false)
    for (let t = 16; t < 64; t++) {
      const s0 = rotr(w[t-15],7) ^ rotr(w[t-15],18) ^ (w[t-15] >>> 3)
      const s1 = rotr(w[t-2],17) ^ rotr(w[t-2],19) ^ (w[t-2] >>> 10)
      w[t] = (w[t-16] + s0 + w[t-7] + s1) >>> 0
    }
    let a=h0,b=h1,c=h2,d=h3,e=h4,f=h5,g=h6,h=h7
    for (let t = 0; t < 64; t++) {
      const S1 = rotr(e,6) ^ rotr(e,11) ^ rotr(e,25)
      const ch = (e & f) ^ (~e & g)
      const t1 = (h + S1 + ch + K[t] + w[t]) >>> 0
      const S0 = rotr(a,2) ^ rotr(a,13) ^ rotr(a,22)
      const maj = (a & b) ^ (a & c) ^ (b & c)
      const t2 = (S0 + maj) >>> 0
      h=g; g=f; f=e; e=(d + t1) >>> 0; d=c; c=b; b=a; a=(t1 + t2) >>> 0
    }
    h0=(h0+a)>>>0; h1=(h1+b)>>>0; h2=(h2+c)>>>0; h3=(h3+d)>>>0
    h4=(h4+e)>>>0; h5=(h5+f)>>>0; h6=(h6+g)>>>0; h7=(h7+h)>>>0
  }
  return [h0,h1,h2,h3,h4,h5,h6,h7].map(x => x.toString(16).padStart(8,'0')).join('')
}

function canonicalJSON(value) {
  if (value === null || typeof value !== 'object') return JSON.stringify(value)
  if (Array.isArray(value)) return '[' + value.map(canonicalJSON).join(',') + ']'
  const keys = Object.keys(value).filter(k => value[k] !== undefined).sort()
  return '{' + keys.map(k => JSON.stringify(k) + ':' + canonicalJSON(value[k])).join(',') + '}'
}

function clone(value) {
  return value === undefined ? undefined : JSON.parse(JSON.stringify(value))
}

function freezeDeep(value) {
  if (value && typeof value === 'object' && !Object.isFrozen(value)) {
    Object.freeze(value)
    for (const k of Object.keys(value)) freezeDeep(value[k])
  }
  return value
}

export function nodeIdFor(fields) {
  return 'tdag-' + sha256Hex(canonicalJSON(fields)).slice(0, 16)
}

export function createThemeDag(initial = null) {
  const dag = { head: null, nodes: {} }
  if (!initial) return dag
  return appendSave(dag, {
    payload: initial.payload,
    actor: initial.actor ?? 'house',
    at: initial.at ?? 0,
  })
}

function makeNode(fields) {
  const clean = {
    prev: fields.prev ?? null,
    actor: typeof fields.actor === 'string' && fields.actor ? fields.actor : 'local',
    at: Number.isFinite(fields.at) ? fields.at : Date.now(),
    kind: fields.kind,
  }
  if (fields.kind === 'save') {
    clean.payload = freezeDeep(clone(fields.payload))
  } else {
    clean.revertTo = fields.revertTo ?? null
  }
  const id = nodeIdFor(clean)
  return Object.freeze({ id, ...clean })
}

export function appendSave(dag, { payload, actor = 'local', at = Date.now() }) {
  const base = dag?.nodes ? dag : createThemeDag()
  const node = makeNode({ prev: base.head, actor, at, kind: 'save', payload })
  return {
    head: node.id,
    nodes: { ...base.nodes, [node.id]: node },
  }
}

// Follow revertTo pointers with a cycle guard to obtain the effective save node & payload.
export function resolveThemeNode(dag, nodeId = dag?.head) {
  if (!dag?.nodes || !nodeId) {
    return { ok: false, error: 'missing', nodeId: null, resolvedNode: null, payload: null, chain: [] }
  }
  const visited = new Set()
  const chain = []
  let curId = nodeId
  while (curId) {
    if (visited.has(curId)) {
      return { ok: false, error: 'cycle', nodeId: null, resolvedNode: null, payload: null, chain }
    }
    visited.add(curId)
    const node = Object.hasOwn(dag.nodes, curId) ? dag.nodes[curId] : null
    if (!node) {
      return { ok: false, error: 'missing', nodeId: null, resolvedNode: null, payload: null, chain }
    }
    chain.push(node.id)
    if (node.kind === 'save') {
      return {
        ok: true,
        error: null,
        nodeId: node.id,
        resolvedNode: node,
        payload: clone(node.payload),
        chain,
      }
    }
    if ((node.kind === 'undo' || node.kind === 'jump') && node.revertTo) {
      curId = node.revertTo
      continue
    }
    return { ok: false, error: 'invalid', nodeId: null, resolvedNode: null, payload: null, chain }
  }
  return { ok: false, error: 'missing', nodeId: null, resolvedNode: null, payload: null, chain }
}

// Determine the target node ID for a new Undo pointer node:
// - Double-undo walks back from the currently resolved node's `prev` (2 versions back).
// - Undo -> Save -> Undo sees that head is a `save` whose `prev` is an `undo` node,
//   so it points to `prevNode.prev` — undoing the undo and restoring the pre-undo state/node!
export function nextUndoTarget(dag) {
  if (!dag?.head || !Object.hasOwn(dag.nodes, dag.head)) return null
  const head = dag.nodes[dag.head]
  if (head.kind === 'save') {
    const prevNode = head.prev && Object.hasOwn(dag.nodes, head.prev) ? dag.nodes[head.prev] : null
    if (!prevNode) return null
    if (prevNode.kind === 'undo' && prevNode.prev && Object.hasOwn(dag.nodes, prevNode.prev)) {
      return prevNode.prev
    }
    return prevNode.id
  }
  if (head.kind === 'jump') {
    return head.prev && Object.hasOwn(dag.nodes, head.prev) ? head.prev : null
  }
  if (head.kind === 'undo') {
    const resolved = resolveThemeNode(dag, head.id)
    if (!resolved.ok || !resolved.resolvedNode?.prev) return null
    const stepBack = resolved.resolvedNode.prev
    return Object.hasOwn(dag.nodes, stepBack) ? stepBack : null
  }
  return null
}

export function canUndo(dag) {
  return nextUndoTarget(dag) !== null
}

// Appends a new immutable undo node `{ id, prev, actor, at, kind: 'undo', revertTo }`
// WITHOUT duplicating or rewriting theme payload values.
export function appendUndo(dag, { actor = 'local', at = Date.now() } = {}) {
  const target = nextUndoTarget(dag)
  if (!target) return dag
  const node = makeNode({ prev: dag.head, actor, at, kind: 'undo', revertTo: target })
  return {
    head: node.id,
    nodes: { ...dag.nodes, [node.id]: node },
  }
}

// Direct jump to ANY historical node in the DAG without stepping through Undo.
export function appendJump(dag, { targetId, actor = 'local', at = Date.now() }) {
  if (!dag?.nodes || !targetId || !Object.hasOwn(dag.nodes, targetId)) return dag
  const resolved = resolveThemeNode(dag, targetId)
  if (!resolved.ok) return dag
  const node = makeNode({ prev: dag.head, actor, at, kind: 'jump', revertTo: targetId })
  return {
    head: node.id,
    nodes: { ...dag.nodes, [node.id]: node },
  }
}

export function currentTheme(dag) {
  const res = resolveThemeNode(dag, dag?.head)
  return res.ok ? res.payload : null
}

// Return timeline entries following `prev` from head back to root (newest first),
// each enriched with its resolved theme payload so users can inspect & jump directly.
export function listThemeHistory(dag) {
  if (!dag?.head || !dag?.nodes) return []
  const out = []
  const visited = new Set()
  let curId = dag.head
  while (curId && !visited.has(curId) && Object.hasOwn(dag.nodes, curId)) {
    visited.add(curId)
    const node = dag.nodes[curId]
    const resolved = resolveThemeNode(dag, node.id)
    out.push({
      id: node.id,
      prev: node.prev,
      actor: node.actor,
      at: node.at,
      kind: node.kind,
      revertTo: node.revertTo ?? null,
      resolvedNodeId: resolved.ok ? resolved.nodeId : null,
      payload: resolved.ok ? resolved.payload : null,
      isHead: node.id === dag.head,
      hasPayload: Object.hasOwn(node, 'payload'),
    })
    curId = node.prev
  }
  return out
}

export function validThemeDag(dag) {
  if (!dag || typeof dag !== 'object' || typeof dag.nodes !== 'object' || dag.nodes === null) return false
  if (dag.head !== null && (typeof dag.head !== 'string' || !Object.hasOwn(dag.nodes, dag.head))) return false
  for (const [id, node] of Object.entries(dag.nodes)) {
    if (!node || typeof node !== 'object' || node.id !== id) return false
    if (!['save', 'undo', 'jump'].includes(node.kind)) return false
    if (node.kind === 'save' && !Object.hasOwn(node, 'payload')) return false
    if ((node.kind === 'undo' || node.kind === 'jump') && Object.hasOwn(node, 'payload')) return false
  }
  return true
}
