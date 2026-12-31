// ID Sprite Studio • host-side adapters. No effects at import time.
// The native graph assigns BLAKE3 descriptor IDs. SHA-256 here addresses
// the exact JSON bytes shared by the browser, imported files and the CLI.
const utf8 = new TextEncoder()
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true })
const digestKey = /^sha256:[a-f0-9]{64}$/
const relation = 'id.sprite/v1'
const limit = 1 << 20

function checkGraph(ok, message = 'Invalid sprite graph data') {
  if (!ok) throw new Error(message)
}

function label(s) {
  checkGraph(typeof s === 'string' && s.length > 0 && s.length <= 1024 &&
    s.trim() === s && !/[\u0000-\u001f\u007f-\u009f]/.test(s) &&
    utf8.encode(s).length <= 1024 && decoder.decode(utf8.encode(s)) === s,
  'Invalid sprite graph label')
  return s
}

function byHash(key) {
  if (digestKey.test(label(key))) return true
  checkGraph(!key.startsWith('sha256:'), 'Invalid sprite graph digest')
  return false
}

async function inspect(bytes) {
  checkGraph(bytes instanceof Uint8Array && bytes.length <= limit, 'Expected up to 1 MiB of sprite JSON')
  const text = decoder.decode(bytes)
  const doc = JSON.parse(text)
  checkGraph(doc && typeof doc === 'object' && !Array.isArray(doc), 'Expected a sprite JSON object')
  checkGraph(globalThis.crypto?.subtle, 'Sprite graph requires Web Crypto')
  const hash = new Uint8Array(await globalThis.crypto.subtle.digest('SHA-256', bytes))
  return { text, key: 'sha256:' + Array.from(hash, n => n.toString(16).padStart(2, '0')).join('') }
}

/** Produce an inert proposal for review and id graph --store PATH apply. */
export async function graphPlan(name, bytes) {
  checkGraph(!byHash(name), 'Give the sprite a name')
  const { key, text } = await inspect(bytes)
  return { operations: [
    { op: 'document', label: name, format: 'text', text: name },
    { op: 'document', label: key, format: 'json', text },
    { op: 'link', from: '$0', relation, to: '$1' },
  ] }
}

/** Only admit our exact, single-asset envelope. Never execute graph operations
 * or follow links, URLs or any other strings supplied in a payload. */
export function graphReader(plan) {
  const exact = (o, shape) => o && Object.keys(o).length === Object.keys(shape).length &&
    Object.entries(shape).every(([k, v]) => Object.hasOwn(o, k) && o[k] === v)
  checkGraph(exact(plan, { operations: plan?.operations }) &&
    Array.isArray(plan.operations) && plan.operations.length === 3)
  const [alias, doc, link] = plan.operations
  const name = alias?.label
  const key = doc?.label
  const text = doc?.text
  checkGraph(!byHash(name) && byHash(key) && typeof text === 'string' && text.length <= limit)
  checkGraph(exact(alias, { op: 'document', label: name, format: 'text', text: name }) &&
    exact(doc, { op: 'document', label: key, format: 'json', text }) &&
    exact(link, { op: 'link', from: '$0', relation, to: '$1' }))
  return async requested => {
    checkGraph(requested === key || requested === name, 'Sprite unavailable')
    const bytes = utf8.encode(text)
    checkGraph((await inspect(bytes)).key === key, 'Sprite hash mismatch')
    return bytes
  }
}

/** Build a structured request for id graph query. Reject ambiguous aliases
 * at the host. Multiple labels on the same digest yield the same payload. */
export function graphQuery(key) {
  const pinned = byHash(key)
  return {
    match: [{ from: 'alias', edge: 'edge', relation, to: 'sprite' }],
    where: [
      { var: 'alias', key: 'format', value: 'text' },
      { var: 'sprite', key: 'format', value: 'json' },
      { var: pinned ? 'sprite' : 'alias', key: 'label', value: key },
    ],
    return: ['sprite'],
    limit: pinned ? 1 : 2,
  }
}

async function responseJSON(response) {
  checkGraph(response.ok, 'Sprite unavailable')
  // The GET route includes two Cobweb copies of the document in addition
  // to the original. Bound decoded bytes even for compressed responses.
  const reader = response.body.getReader()
  const decode = new TextDecoder('utf-8', { fatal: true })
  let remaining = 7 * limit
  let text = ''
  try {
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      remaining -= value.length
      checkGraph(remaining >= 0, 'Sprite graph response too large')
      text += decode.decode(value, { stream: true })
    }
    return JSON.parse(text + decode.decode())
  } finally {
    await reader.cancel().catch(() => {})
  }
}

/** Same-origin id-web Core Graph. Pass identities from a trusted local host.
 * The default viewer is read-only. Ownership labels do not authenticate a user. */
export function coreGraph({
  viewer = 'outsider', owner = viewer, visibility = 'private',
  request = globalThis.fetch?.bind(globalThis),
} = {}) {
  label(viewer)
  label(owner)
  checkGraph(visibility === 'private' || visibility === 'public')
  const endpoint = '/api/core-graph/object'
  const prefix = 'id.sprite/v1/' + encodeURIComponent(owner) + '/'
  const options = { credentials: 'same-origin', mode: 'same-origin', redirect: 'error', cache: 'no-store' }
  const get = async id => {
    const query = new URLSearchParams({ id, viewer })
    const result = await responseJSON(await request(endpoint + '?' + query, options))
    checkGraph(result?.ok === true && result.object_id === id &&
      typeof result.body === 'string' && result.body.length <= limit, 'Invalid graph object')
    return result
  }
  const put = async (id, body, version) => {
    const result = await responseJSON(await request(endpoint, {
      ...options, method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ id, body, version, actor: viewer, owner,
        object_policy: visibility, area: 'area:' + visibility }),
    }))
    checkGraph(result?.ok === true && result.id === id, 'Graph write refused')
  }

  return {
    async read(key) {
      if (!byHash(key)) {
        const alias = await get(prefix + 'names/' + key)
        checkGraph(digestKey.test(alias.body) && alias.version === alias.body, 'Invalid graph alias')
        key = alias.body
      }
      const doc = await get(prefix + key)
      const bytes = utf8.encode(doc.body)
      checkGraph(doc.version === key && (await inspect(bytes)).key === key, 'Sprite hash mismatch')
      return bytes
    },
    async write(name, bytes) {
      checkGraph(viewer !== 'outsider' && viewer === owner, 'A trusted owner is required to write')
      checkGraph(!byHash(name), 'Give the sprite a name')
      const { key, text } = await inspect(bytes)
      // Publish the name last. A failed alias change never points to missing bytes.
      await put(prefix + key, text, key)
      await put(prefix + 'names/' + name, key, key)
      return key
    },
  }
}

// Binary media attachments (PNG / SVG / GIF / tilesets) pinned by SHA-256 or BLAKE3.
export const MEDIA_ATTACHMENT_RELATION = 'id.sprite.media/v1'
export const MAX_MEDIA_BYTES = 4 << 20
export const ALLOWED_MEDIA_MIME_TYPES = Object.freeze([
  'image/png',
  'image/svg+xml',
  'image/gif',
  'image/webp',
  'application/x-id-tileset+json',
])
const mediaMimeSet = new Set(ALLOWED_MEDIA_MIME_TYPES)
const blake3Key = /^blake3:[a-f0-9]{64}$/
const anyMediaDigestKey = /^(?:sha256|blake3):[a-f0-9]{64}$/
const mediaKinds = new Set(['sprite', 'tileset', 'icon', 'cabinet', 'demo'])

function bytesToBase64(bytes) {
  let binary = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(binary)
}

function base64ToBytes(b64) {
  checkGraph(typeof b64 === 'string' && b64.length > 0, 'Invalid base64 media payload')
  const binary = atob(b64)
  const out = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i)
  return out
}

async function sha256Digest(bytes) {
  checkGraph(globalThis.crypto?.subtle, 'Sprite graph requires Web Crypto')
  const hash = new Uint8Array(await globalThis.crypto.subtle.digest('SHA-256', bytes))
  return 'sha256:' + Array.from(hash, n => n.toString(16).padStart(2, '0')).join('')
}

/**
 * Builds a validated, content-addressed binary media attachment descriptor for
 * PNG, SVG, GIF, WebP, or tileset assets used by CLI/DOS-like and web views.
 * Always computes a SHA-256 digest over the raw bytes; optionally records an
 * external `blake3:<64 hex>` pin produced by native ID / host tooling.
 */
export async function createMediaAttachmentDescriptor(
  name,
  bytes,
  {
    mimeType,
    kind = 'sprite',
    tileSize = null,
    blake3 = null,
    maxBytes = MAX_MEDIA_BYTES,
  } = {},
) {
  label(name)
  checkGraph(!anyMediaDigestKey.test(name), 'Give the media attachment a name')
  checkGraph(bytes instanceof Uint8Array && bytes.length > 0 && bytes.length <= maxBytes,
    'Media attachment bytes must be a non-empty Uint8Array within size limit')
  checkGraph(typeof mimeType === 'string' && mediaMimeSet.has(mimeType),
    `Unsupported media MIME type: ${mimeType}`)
  checkGraph(mediaKinds.has(kind), `Unsupported media kind: ${kind}`)
  if (tileSize !== null) {
    checkGraph(
      tileSize && typeof tileSize === 'object' &&
      Number.isInteger(tileSize.width) && tileSize.width > 0 && tileSize.width <= 4096 &&
      Number.isInteger(tileSize.height) && tileSize.height > 0 && tileSize.height <= 4096,
      'Invalid tileset tileSize',
    )
  }
  const sha256 = await sha256Digest(bytes)
  let blake3Pin = null
  if (blake3 !== null && blake3 !== undefined) {
    const normalized = blake3.startsWith('blake3:') ? blake3 : `blake3:${blake3}`
    checkGraph(blake3Key.test(normalized), 'Invalid BLAKE3 digest')
    blake3Pin = normalized
  }
  return Object.freeze({
    schema: MEDIA_ATTACHMENT_RELATION,
    name,
    kind,
    mimeType,
    byteLength: bytes.length,
    sha256,
    ...(blake3Pin ? { blake3: blake3Pin } : {}),
    ...(tileSize ? { tileSize: Object.freeze({ width: tileSize.width, height: tileSize.height }) } : {}),
    encoding: 'base64',
    data: bytesToBase64(bytes),
  })
}

/** Produce an inert graph proposal for a binary media attachment descriptor. */
export async function mediaGraphPlan(name, bytes, options = {}) {
  const descriptor = await createMediaAttachmentDescriptor(name, bytes, options)
  const text = JSON.stringify(descriptor)
  const envelopeDigest = await sha256Digest(utf8.encode(text))
  return {
    digest: descriptor.blake3 ?? descriptor.sha256,
    envelopeDigest,
    descriptor,
    operations: [
      { op: 'document', label: name, format: 'text', text: name },
      { op: 'document', label: descriptor.sha256, format: 'json', text },
      { op: 'link', from: '$0', relation: MEDIA_ATTACHMENT_RELATION, to: '$1' },
    ],
  }
}

/** Validate a media attachment descriptor and return its verified raw bytes. */
export async function resolveMediaAttachment(descriptor, expectedDigest = null) {
  checkGraph(descriptor && typeof descriptor === 'object' && descriptor.schema === MEDIA_ATTACHMENT_RELATION,
    'Invalid media attachment descriptor')
  checkGraph(mediaMimeSet.has(descriptor.mimeType), 'Unsupported media MIME type')
  checkGraph(digestKey.test(descriptor.sha256), 'Invalid SHA-256 digest on descriptor')
  if (descriptor.blake3 !== undefined) {
    checkGraph(blake3Key.test(descriptor.blake3), 'Invalid BLAKE3 digest on descriptor')
  }
  const bytes = base64ToBytes(descriptor.data)
  checkGraph(bytes.length === descriptor.byteLength, 'Media byte length mismatch')
  const actualSha = await sha256Digest(bytes)
  checkGraph(actualSha === descriptor.sha256, 'Media SHA-256 mismatch')
  if (expectedDigest !== null && expectedDigest !== undefined) {
    checkGraph(anyMediaDigestKey.test(expectedDigest), 'Invalid expected media digest')
    const matched = expectedDigest.startsWith('blake3:')
      ? descriptor.blake3 === expectedDigest
      : actualSha === expectedDigest
    checkGraph(matched, 'Media digest pin mismatch')
  }
  return { bytes, mimeType: descriptor.mimeType, sha256: actualSha, blake3: descriptor.blake3 ?? null }
}

