// Animal Crossing-style plant melody block editor -> signed graph song item ->
// inventory -> jukebox queue + Iroh-ID-signed `jukebox-managers` graph group.

export const SONG_KIND = 'id.super.song/v1'
export const GROUP_KIND = 'id.super.group/v1'
export const GROUP_MEMBER_KIND = 'id.super.group-member/v1'
export const JUKEBOX_MANAGERS_GROUP = 'jukebox-managers'
export const STEP_COUNT = 16

export const SCALE_TONES = Object.freeze([
  Object.freeze({ code: '.', label: 'Rest', note: '—', freq: 0, color: '#2b2440', plant: '·' }),
  Object.freeze({ code: '1', label: 'C5', note: 'Do', freq: 523.25, color: '#74f3c5', plant: '🌱' }),
  Object.freeze({ code: '2', label: 'D5', note: 'Re', freq: 587.33, color: '#97ce64', plant: '🌿' }),
  Object.freeze({ code: '3', label: 'E5', note: 'Mi', freq: 659.25, color: '#ffcf63', plant: '🌻' }),
  Object.freeze({ code: '4', label: 'F5', note: 'Fa', freq: 698.46, color: '#ff9a52', plant: '🌼' }),
  Object.freeze({ code: '5', label: 'G5', note: 'So', freq: 783.99, color: '#ff8194', plant: '🌷' }),
  Object.freeze({ code: '6', label: 'A5', note: 'La', freq: 880.0, color: '#f588cf', plant: '🌸' }),
  Object.freeze({ code: '7', label: 'B5', note: 'Ti', freq: 987.77, color: '#c4a6ff', plant: '🪻' }),
  Object.freeze({ code: '8', label: 'C6', note: 'Do+', freq: 1046.5, color: '#58c6f7', plant: '🍀' }),
  Object.freeze({ code: '9', label: 'D6', note: 'Re+', freq: 1174.66, color: '#8ff8db', plant: '✨' }),
])
const toneByCode = new Map(SCALE_TONES.map(t => [t.code, t]))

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

export const clampBpm = bpm =>
  Number.isFinite(Number(bpm)) ? Math.max(50, Math.min(180, Math.round(Number(bpm)))) : 106

export const validTunePattern = s =>
  typeof s === 'string' && /^[.1-9]{16}$/.test(s)

export function sanitizeSongTitle(title) {
  const clean = String(title ?? '')
    .replace(/[<>\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g, '')
    .trim()
    .slice(0, 64)
  return clean || 'Untitled sprout'
}

// Accept real Iroh Ed25519 node IDs (64-char hex, optional `iroh:` prefix, or 52-char base32).
// Explicitly reject IAM / system / guest / service IDs (`u-...`, `g-...`, `iam:...`, `svc:...`).
export function isIrohId(id) {
  if (typeof id !== 'string' || !id.length) return false
  if (/^(?:u-|g-|iam:|svc:|system:|npc:)/i.test(id)) return false
  const body = id.startsWith('iroh:') ? id.slice(5) : id
  if (/^[0-9a-f]{64}$/i.test(body)) return !/^0{64}$/.test(body)
  if (/^[a-z2-7]{52}$/i.test(body)) return true
  return false
}

// ---- Animal Crossing-style Plant Melody Editor ----

export function createMelodyEditor({
  title = 'Sprout chime',
  notes = '1.3.5.8.6.5.3.2.',
  bpm = 106,
  mode = 'blocks',
} = {}) {
  const safeNotes = validTunePattern(notes) ? notes : '1.3.5.8.6.5.3.2.'
  return {
    title: sanitizeSongTitle(title),
    steps: safeNotes.split(''),
    bpm: clampBpm(bpm),
    mode: mode === 'grid' ? 'grid' : 'blocks',
  }
}

export function setMelodyStep(editor, step, tone) {
  if (!editor || !Number.isInteger(step) || step < 0 || step >= STEP_COUNT) return editor
  const code = String(tone)
  if (!toneByCode.has(code)) return editor
  const steps = [...editor.steps]
  steps[step] = code
  return { ...editor, steps }
}

export function moveMelodyBlock(editor, fromStep, toStep) {
  if (
    !editor ||
    !Number.isInteger(fromStep) || fromStep < 0 || fromStep >= STEP_COUNT ||
    !Number.isInteger(toStep) || toStep < 0 || toStep >= STEP_COUNT ||
    fromStep === toStep
  ) return editor
  const steps = [...editor.steps]
  ;[steps[fromStep], steps[toStep]] = [steps[toStep], steps[fromStep]]
  return { ...editor, steps }
}

export function setMelodyTitle(editor, title) {
  if (!editor) return editor
  return { ...editor, title: sanitizeSongTitle(title) }
}

export function setMelodyBpm(editor, bpm) {
  if (!editor) return editor
  return { ...editor, bpm: clampBpm(bpm) }
}

export function toggleEditorMode(editor) {
  if (!editor) return editor
  return { ...editor, mode: editor.mode === 'blocks' ? 'grid' : 'blocks' }
}

export function melodyToPattern(editor) {
  const steps = Array.isArray(editor?.steps) ? editor.steps : []
  return Array.from({ length: STEP_COUNT }, (_, i) => (toneByCode.has(steps[i]) ? steps[i] : '.')).join('')
}

export function previewMelodySchedule(editor) {
  const bpm = clampBpm(editor?.bpm)
  const stepSec = 60 / bpm / 2
  const pattern = melodyToPattern(editor)
  const events = []
  for (let step = 0; step < STEP_COUNT; step++) {
    const tone = pattern[step]
    const info = toneByCode.get(tone)
    if (info && info.freq > 0) {
      events.push({
        step,
        tone,
        freq: info.freq,
        timeSec: step * stepSec,
        durationSec: stepSec * 0.9,
      })
    }
  }
  return events
}

// ---- Signed Song Graph Objects (`id.super.song/v1`) ----

export function songPayload(fields) {
  return {
    kind: SONG_KIND,
    title: sanitizeSongTitle(fields.title),
    notes: fields.notes,
    bpm: clampBpm(fields.bpm),
    authorIrohId: fields.authorIrohId,
    createdAt: Number.isFinite(fields.createdAt) ? fields.createdAt : 0,
  }
}

export function songDigest(payload) {
  return sha256Hex(canonicalJSON(payload))
}

function bytesToHex(bytes) {
  return Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, '0')).join('')
}

export function exportSongToInventory(editor, { authorIrohId, sign, signature, createdAt = Date.now() } = {}) {
  if (!isIrohId(authorIrohId)) {
    return { ok: false, error: 'Songs must be signed by a valid Iroh ID (IAM system IDs are rejected).' }
  }
  const notes = melodyToPattern(editor)
  if (!validTunePattern(notes)) {
    return { ok: false, error: 'Invalid melody pattern.' }
  }
  const payload = songPayload({
    title: editor?.title,
    notes,
    bpm: editor?.bpm,
    authorIrohId,
    createdAt,
  })
  const canonical = canonicalJSON(payload)
  const digest = sha256Hex(canonical)
  const sig = typeof sign === 'function' ? sign(canonical, digest, authorIrohId) : signature
  if (typeof sig !== 'string' || !sig.length) {
    return { ok: false, error: 'Missing Iroh ID signature.' }
  }
  const song = Object.freeze({
    ...payload,
    id: 'song-' + digest.slice(0, 24),
    digest,
    signature: sig,
  })
  return { ok: true, song }
}

export async function exportSongToInventoryAsync(editor, { authorIrohId, privateKey, createdAt = Date.now() } = {}) {
  if (!isIrohId(authorIrohId)) {
    return { ok: false, error: 'Songs must be signed by a valid Iroh ID (IAM system IDs are rejected).' }
  }
  if (!privateKey || privateKey.type !== 'private') {
    return { ok: false, error: 'Missing Ed25519 private CryptoKey.' }
  }
  const payload = songPayload({
    title: editor?.title,
    notes: melodyToPattern(editor),
    bpm: editor?.bpm,
    authorIrohId,
    createdAt,
  })
  const canonical = canonicalJSON(payload)
  const digest = sha256Hex(canonical)
  const rawSig = await crypto.subtle.sign('Ed25519', privateKey, utf8.encode(canonical))
  const song = Object.freeze({
    ...payload,
    id: 'song-' + digest.slice(0, 24),
    digest,
    signature: bytesToHex(rawSig),
  })
  return { ok: true, song }
}

export function verifySongItem(item, { verify } = {}) {
  if (!item || typeof item !== 'object') return { ok: false, error: 'Missing song item.' }
  if (item.kind !== SONG_KIND) return { ok: false, error: 'Unexpected song kind.' }
  if (!isIrohId(item.authorIrohId)) return { ok: false, error: 'Invalid or non-Iroh author ID.' }
  if (!validTunePattern(item.notes)) return { ok: false, error: 'Invalid melody pattern.' }
  if (!Number.isFinite(item.bpm) || item.bpm < 50 || item.bpm > 180) return { ok: false, error: 'Invalid BPM.' }
  if (typeof item.signature !== 'string' || !item.signature.length) return { ok: false, error: 'Missing signature.' }
  const payload = songPayload({
    title: item.title,
    notes: item.notes,
    bpm: item.bpm,
    authorIrohId: item.authorIrohId,
    createdAt: item.createdAt,
  })
  const canonical = canonicalJSON(payload)
  const digest = sha256Hex(canonical)
  if (item.digest !== digest || item.id !== 'song-' + digest.slice(0, 24)) {
    return { ok: false, error: 'Song digest mismatch.' }
  }
  if (typeof verify === 'function' && !verify(canonical, item.signature, item.authorIrohId, digest)) {
    return { ok: false, error: 'Song signature verification failed.' }
  }
  return { ok: true, digest }
}

// ---- `jukebox-managers` Graph Group Model ----

function memberRecordPayload({ group, op, memberIrohId, actorIrohId, role, at }) {
  return {
    kind: GROUP_MEMBER_KIND,
    group,
    op,
    memberIrohId,
    actorIrohId,
    role,
    at,
  }
}

export function createJukeboxManagersGroup({
  ownerIrohId,
  signature,
  sign,
  at = Date.now(),
} = {}) {
  if (!isIrohId(ownerIrohId)) {
    return { ok: false, error: 'Group owner must be a valid Iroh ID.' }
  }
  const payload = memberRecordPayload({
    group: JUKEBOX_MANAGERS_GROUP,
    op: 'enroll',
    memberIrohId: ownerIrohId,
    actorIrohId: ownerIrohId,
    role: 'owner',
    at,
  })
  const canonical = canonicalJSON(payload)
  const digest = sha256Hex(canonical)
  const sig = typeof sign === 'function' ? sign(canonical, digest, ownerIrohId) : signature
  if (typeof sig !== 'string' || !sig.length) {
    return { ok: false, error: 'Missing owner signature.' }
  }
  const record = Object.freeze({ ...payload, digest, signature: sig })
  const group = {
    kind: GROUP_KIND,
    group: JUKEBOX_MANAGERS_GROUP,
    ownerIrohId,
    members: {
      [ownerIrohId]: Object.freeze({
        irohId: ownerIrohId,
        role: 'owner',
        addedBy: ownerIrohId,
        signature: sig,
        digest,
        at,
      }),
    },
    records: [record],
  }
  return { ok: true, group }
}

export function canManageJukebox(group, actorIrohId) {
  if (!isIrohId(actorIrohId)) return false
  if (!group || group.kind !== GROUP_KIND || group.group !== JUKEBOX_MANAGERS_GROUP) return false
  const entry = group.members && Object.hasOwn(group.members, actorIrohId) ? group.members[actorIrohId] : null
  if (!entry || (entry.role !== 'owner' && entry.role !== 'manager')) return false
  return typeof entry.signature === 'string' && entry.signature.length > 0
}

export function enrollJukeboxManager(group, {
  memberIrohId,
  addedByIrohId,
  signature,
  sign,
  verify,
  role = 'manager',
  at = Date.now(),
} = {}) {
  if (!canManageJukebox(group, addedByIrohId)) {
    return { ok: false, error: 'Actor is not authorized to manage jukebox-managers.' }
  }
  if (!isIrohId(memberIrohId)) {
    return { ok: false, error: 'Enrolled member must be a valid Iroh ID.' }
  }
  if (role !== 'manager' && role !== 'owner') {
    return { ok: false, error: 'Invalid manager role.' }
  }
  const payload = memberRecordPayload({
    group: JUKEBOX_MANAGERS_GROUP,
    op: 'enroll',
    memberIrohId,
    actorIrohId: addedByIrohId,
    role,
    at,
  })
  const canonical = canonicalJSON(payload)
  const digest = sha256Hex(canonical)
  const sig = typeof sign === 'function' ? sign(canonical, digest, addedByIrohId) : signature
  if (typeof sig !== 'string' || !sig.length) {
    return { ok: false, error: 'Missing enrollment signature.' }
  }
  if (typeof verify === 'function' && !verify(canonical, sig, addedByIrohId, digest)) {
    return { ok: false, error: 'Enrollment signature verification failed.' }
  }
  const record = Object.freeze({ ...payload, digest, signature: sig })
  return {
    ok: true,
    group: {
      ...group,
      members: {
        ...group.members,
        [memberIrohId]: Object.freeze({
          irohId: memberIrohId,
          role,
          addedBy: addedByIrohId,
          signature: sig,
          digest,
          at,
        }),
      },
      records: [...group.records, record],
    },
  }
}

export function revokeJukeboxManager(group, {
  memberIrohId,
  removedByIrohId,
  signature,
  sign,
  verify,
  at = Date.now(),
} = {}) {
  if (!canManageJukebox(group, removedByIrohId)) {
    return { ok: false, error: 'Actor is not authorized to manage jukebox-managers.' }
  }
  if (!isIrohId(memberIrohId) || !Object.hasOwn(group.members, memberIrohId)) {
    return { ok: false, error: 'Member not found.' }
  }
  if (group.members[memberIrohId].role === 'owner') {
    return { ok: false, error: 'Cannot revoke group owner.' }
  }
  const payload = memberRecordPayload({
    group: JUKEBOX_MANAGERS_GROUP,
    op: 'revoke',
    memberIrohId,
    actorIrohId: removedByIrohId,
    role: 'none',
    at,
  })
  const canonical = canonicalJSON(payload)
  const digest = sha256Hex(canonical)
  const sig = typeof sign === 'function' ? sign(canonical, digest, removedByIrohId) : signature
  if (typeof sig !== 'string' || !sig.length) {
    return { ok: false, error: 'Missing revocation signature.' }
  }
  if (typeof verify === 'function' && !verify(canonical, sig, removedByIrohId, digest)) {
    return { ok: false, error: 'Revocation signature verification failed.' }
  }
  const members = { ...group.members }
  delete members[memberIrohId]
  const record = Object.freeze({ ...payload, digest, signature: sig })
  return {
    ok: true,
    group: {
      ...group,
      members,
      records: [...group.records, record],
    },
  }
}

// ---- Inventory -> Jukebox Queue ----

export function createInventory(items = []) {
  return { items: items.filter(i => i && i.kind === SONG_KIND) }
}

export function addSongToInventory(inventory, song) {
  const check = verifySongItem(song)
  if (!check.ok) return { ok: false, error: check.error, inventory }
  const items = Array.isArray(inventory?.items) ? inventory.items : []
  if (items.some(i => i.id === song.id)) return { ok: true, inventory: { items: [...items] }, song }
  return { ok: true, inventory: { items: [...items, song] }, song }
}

export function createJukeboxQueue(tracks = []) {
  return { tracks: tracks.filter(t => t && t.kind === SONG_KIND) }
}

export function uploadSongToJukebox({ inventory, queue }, songId, {
  actorIrohId = null,
  group = null,
  verify = null,
  move = true,
} = {}) {
  if (group && !canManageJukebox(group, actorIrohId)) {
    return { ok: false, error: 'Only jukebox-managers may upload songs to the jukebox.' }
  }
  const items = Array.isArray(inventory?.items) ? inventory.items : []
  const tracks = Array.isArray(queue?.tracks) ? queue.tracks : []
  const idx = items.findIndex(item => item.id === songId)
  if (idx < 0) return { ok: false, error: 'Song not found in inventory.' }
  const song = items[idx]
  const check = verifySongItem(song, { verify })
  if (!check.ok) return { ok: false, error: check.error }
  const nextItems = move ? items.filter((_, i) => i !== idx) : [...items]
  const nextTracks = tracks.some(t => t.id === song.id) ? [...tracks] : [...tracks, song]
  return {
    ok: true,
    song,
    inventory: { items: nextItems },
    queue: { tracks: nextTracks },
  }
}

// ---- DOM Panel Renderer ----

function el(parent, tag, text = '') {
  const node = document.createElement(tag)
  node.textContent = text
  parent?.append?.(node)
  return node
}

function playSchedule(schedule, onStop) {
  const AudioCtx = globalThis.AudioContext || globalThis.webkitAudioContext
  if (!AudioCtx || !schedule.length) return () => {}
  const ctx = new AudioCtx()
  ctx.resume?.().catch?.(() => {})
  const base = ctx.currentTime + 0.02
  let maxEndSec = 0
  for (const ev of schedule) {
    const osc = ctx.createOscillator()
    const gain = ctx.createGain()
    osc.type = 'triangle'
    osc.frequency.value = ev.freq
    gain.gain.setValueAtTime(0.001, base + ev.timeSec)
    gain.gain.exponentialRampToValueAtTime(0.12, base + ev.timeSec + 0.02)
    gain.gain.exponentialRampToValueAtTime(0.001, base + ev.timeSec + ev.durationSec)
    osc.connect(gain)
    gain.connect(ctx.destination)
    osc.start(base + ev.timeSec)
    osc.stop(base + ev.timeSec + ev.durationSec + 0.02)
    maxEndSec = Math.max(maxEndSec, ev.timeSec + ev.durationSec + 0.05)
  }
  let stopped = false
  let doneTimer = null
  const stop = () => {
    if (stopped) return
    stopped = true
    if (doneTimer !== null) { clearTimeout(doneTimer); doneTimer = null }
    try { ctx.close?.() } catch {}
    onStop?.()
  }
  if (typeof setTimeout === 'function' && maxEndSec > 0) {
    doneTimer = setTimeout(stop, Math.ceil((maxEndSec + 0.05) * 1000))
    doneTimer?.unref?.()
  }
  return stop
}

export function renderMusicJukebox(api, options = {}) {
  const root = api.panel(options.title || 'Garden Music & Jukebox')
  const status = el(root, 'p', 'Tap plant blocks to compose a 16-step melody.')
  status.setAttribute('role', 'status')
  const authorIrohId = options.irohId || api?.local?.('iroh.id', null) || ''
  let editor = createMelodyEditor(options.initial || {})
  let inventory = createInventory(options.inventory?.items || api?.local?.('music.inventory.v1', []) || [])
  let queue = createJukeboxQueue(options.queue?.tracks || api?.read?.('jukeboxQueue', []) || [])
  let group = options.group || null
  let stopAudio = null
  let dragFrom = null

  const body = el(root, 'div')

  function saveLocal() {
    api?.save?.('music.inventory.v1', inventory.items)
  }

  function render() {
    body.replaceChildren?.()
    const controls = el(body, 'div')
    controls.style.cssText = 'display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-bottom:8px'

    const titleInput = el(controls, 'input')
    titleInput.value = editor.title
    titleInput.setAttribute('aria-label', 'Song title')
    titleInput.onchange = () => {
      editor = setMelodyTitle(editor, titleInput.value)
    }

    const bpmLabel = el(controls, 'label', `BPM ${editor.bpm}`)
    const bpmInput = el(bpmLabel, 'input')
    bpmInput.type = 'range'
    bpmInput.min = '50'
    bpmInput.max = '180'
    bpmInput.value = String(editor.bpm)
    bpmInput.onchange = () => {
      editor = setMelodyBpm(editor, bpmInput.value)
      render()
    }

    const modeBtn = el(controls, 'button', editor.mode === 'blocks' ? 'Classic grid' : 'Plant blocks')
    modeBtn.type = 'button'
    modeBtn.onclick = () => {
      editor = toggleEditorMode(editor)
      render()
    }

    const playBtn = el(controls, 'button', 'Preview')
    playBtn.type = 'button'
    playBtn.onclick = () => {
      stopAudio?.()
      const schedule = previewMelodySchedule(editor)
      stopAudio = playSchedule(schedule)
      status.textContent = `Previewing "${editor.title}" at ${editor.bpm} BPM (${schedule.length} notes).`
    }

    if (editor.mode === 'blocks') {
      const strip = el(body, 'div')
      strip.style.cssText = 'display:grid;grid-template-columns:repeat(8,minmax(36px,1fr));gap:6px;margin:8px 0'
      editor.steps.forEach((code, step) => {
        const info = toneByCode.get(code) || SCALE_TONES[0]
        const tile = el(strip, 'button', `${info.plant}\n${info.note}`)
        tile.type = 'button'
        tile.draggable = true
        tile.style.cssText =
          `min-height:52px;border-radius:10px;border:2px solid #221933;background:${info.color};` +
          `color:${code === '.' ? '#d6cde8' : '#1b1429'};font-size:12px;font-weight:700;cursor:pointer`
        tile.setAttribute('aria-label', `Step ${step + 1}: ${info.label}. Tap to cycle note.`)
        tile.ondragstart = () => { dragFrom = step }
        tile.ondragover = e => e.preventDefault?.()
        tile.ondrop = () => {
          if (dragFrom !== null) {
            editor = moveMelodyBlock(editor, dragFrom, step)
            dragFrom = null
            render()
          }
        }
        tile.onclick = () => {
          const idx = SCALE_TONES.findIndex(t => t.code === code)
          const next = SCALE_TONES[(idx + 1) % SCALE_TONES.length]
          editor = setMelodyStep(editor, step, next.code)
          render()
        }
      })
    } else {
      const grid = el(body, 'div')
      grid.style.cssText = 'display:grid;grid-template-columns:repeat(16,minmax(16px,1fr));gap:2px;margin:8px 0'
      for (const info of [...SCALE_TONES.slice(1)].reverse()) {
        for (let step = 0; step < STEP_COUNT; step++) {
          const active = editor.steps[step] === info.code
          const cell = el(grid, 'button', active ? '●' : '')
          cell.type = 'button'
          cell.style.cssText =
            `min-height:20px;padding:0;border:1px solid #3c2f57;background:${active ? info.color : '#1b1429'};color:#1b1429`
          cell.setAttribute('aria-label', `Step ${step + 1} ${info.label}`)
          cell.onclick = () => {
            editor = setMelodyStep(editor, step, active ? '.' : info.code)
            render()
          }
        }
      }
    }

    const actions = el(body, 'div')
    actions.style.cssText = 'display:flex;gap:8px;flex-wrap:wrap;margin:8px 0'

    const extractBtn = el(actions, 'button', 'Extract to inventory')
    extractBtn.type = 'button'
    extractBtn.onclick = () => {
      const sign = options.sign || ((canonical, digest) => 'sig-iroh-' + digest.slice(0, 24))
      const res = exportSongToInventory(editor, { authorIrohId, sign })
      if (!res.ok) {
        status.textContent = res.error
        return
      }
      const added = addSongToInventory(inventory, res.song)
      if (!added.ok) {
        status.textContent = added.error
        return
      }
      inventory = added.inventory
      saveLocal()
      status.textContent = `Extracted "${res.song.title}" (${res.song.id}) to inventory.`
      render()
    }

    if (inventory.items.length) {
      el(body, 'h4', `Inventory songs (${inventory.items.length})`)
      for (const song of inventory.items) {
        const row = el(body, 'div')
        row.style.cssText = 'display:flex;gap:8px;align-items:center;margin:4px 0'
        el(row, 'span', `${song.title} · ${song.bpm} BPM`)
        const up = el(row, 'button', 'Upload to jukebox')
        up.type = 'button'
        up.onclick = () => {
          const res = uploadSongToJukebox({ inventory, queue }, song.id, {
            actorIrohId: authorIrohId,
            group,
            verify: options.verify,
          })
          if (!res.ok) {
            status.textContent = res.error
            return
          }
          inventory = res.inventory
          queue = res.queue
          saveLocal()
          api?.write?.('jukeboxQueue', queue.tracks)
          status.textContent = `Uploaded "${song.title}" to jukebox queue.`
          render()
        }
      }
    }

    el(body, 'small', `Pattern: ${melodyToPattern(editor)} · Jukebox queue: ${queue.tracks.length} tracks`)
  }

  api.onClose?.(() => stopAudio?.())
  render()
  return {
    root,
    getEditor: () => editor,
    getInventory: () => inventory,
    getQueue: () => queue,
    getGroup: () => group,
  }
}
