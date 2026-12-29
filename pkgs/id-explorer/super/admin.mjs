// Admin menu for Super Hotel. Access is enforced server-side by the `admins`
// group in SuperWorld (rooted by drewrypope@gmail.com's verified Google ID).
export const ADMIN_ZONES = Object.freeze({
  Reception: Object.freeze({ x: -550, y: 2950 }),
  Atrium: Object.freeze({ x: -550, y: 2240 }),
  Arcade: Object.freeze({ x: -764, y: 1200 }),
  Bar: Object.freeze({ x: -100, y: 4200 }),
  Hall: Object.freeze({ x: 1600, y: 3200 }),
  Den: Object.freeze({ x: 2000, y: 900 }),
  Backroom: Object.freeze({ x: 320, y: 1310 }),
  Warehouse: Object.freeze({ x: 0, y: 0 }),
})

const DEFAULT_RECORDS = ['Night ferry', 'Cherry soda', 'Green room', 'Glass elevator', 'Garden tape']
const TUNE_PRESETS = [
  ['Birdsong', ''],
  ['Chime', '1.3.5.8.5.3.1...'],
  ['Bounce', '1536247815362478'],
  ['Night', '5.4.3.2.1.2.3.4.'],
]
const GATE_CONTROLS = [
  ['arcade', 'Arcade shutter', false],
  ['arcadeAlarm', 'Arcade alarm', false],
  ['den', 'Den shutter', false],
  ['denAlarm', 'Den alarm', false],
  ['breakroom', 'Breakroom door', false],
  ['rails1', 'Pitch 1 rails', true],
  ['gate1w', 'Pitch 1 W gate', true],
  ['gate1s', 'Pitch 1 S gate', true],
  ['gate1e', 'Pitch 1 E gate', true],
  ['rails2', 'Pitch 2 rails', true],
  ['gate2w', 'Pitch 2 W gate', true],
  ['gate2s', 'Pitch 2 S gate', true],
  ['gate2e', 'Pitch 2 E gate', true],
]
const THEME_OPTIONS = [
  ['', 'Auto (Local)'],
  ['house', 'House'],
  ['frost', 'Frost'],
  ['parade', 'Parade'],
  ['harvest_moon', 'Harvest Moon'],
  ['arcade_anniversary', 'Arcade Anniversary'],
]
const FESTIVAL_PLANS = [
  [0, 'House'],
  [1, 'Dance square'],
  [2, 'Lantern promenade'],
  [3, 'Observatory'],
]

const el = (parent, tag, text = '', cls = '') => {
  const node = document.createElement(tag)
  if (text) node.textContent = text
  if (cls) node.className = cls
  parent.append(node)
  return node
}
const btn = (parent, label, onClick, cls = '') => {
  const b = el(parent, 'button', label, cls)
  b.type = 'button'
  b.onclick = onClick
  return b
}

export function openAdminMenu(api, helpers = {}) {
  const root = el(api.panel('Admin menu'), 'div', '', 'super-admin')
  if (!api.admin?.isAdmin?.()) {
    el(root, 'p', 'Admin access is restricted to the admins group.')
    return root
  }
  const status = el(root, 'p', '', 'admin-status')
  status.setAttribute('role', 'status')
  const setStatus = msg => { if (!closed) status.textContent = msg }

  let closed = false
  api.onClose?.(() => { closed = true })

  let reqChain = Promise.resolve()
  function serializeTask(fn) {
    const next = reqChain.then(fn, fn)
    reqChain = next.catch(() => {})
    return next
  }

  async function sendStep(cmdOrFactory, okMessage) {
    if (closed) return null
    setStatus('Working…')
    try {
      const command = typeof cmdOrFactory === 'function' ? cmdOrFactory() : cmdOrFactory
      const res = await api.admin.request(command)
      if (closed) return res
      if (res?.error) setStatus(res.error)
      else {
        const msg = typeof okMessage === 'function' ? okMessage(res) : okMessage
        setStatus(msg || 'Done.')
      }
      return res
    } catch {
      if (!closed) setStatus('Admin request failed.')
      return { error: 'Admin request failed.' }
    }
  }

  function run(cmdOrFactory, okMessage) {
    if (!closed) setStatus('Working…')
    return serializeTask(() => sendStep(cmdOrFactory, okMessage))
  }

  function currentFlags() {
    const raw = api.read('adminFlags', null)
    const lightsOff = raw?.lightsOff && typeof raw.lightsOff === 'object' ? { ...raw.lightsOff } : {}
    return {
      lightsOff,
      timeOverride: raw?.timeOverride ?? 'auto',
      weatherOverride: raw?.weatherOverride ?? 'auto',
      themeOverride: raw?.themeOverride ?? '',
    }
  }

  async function patchFlags(patchOrMutator, label) {
    return run(() => {
      const cur = currentFlags()
      if (typeof patchOrMutator === 'function') {
        patchOrMutator(cur)
        return { op: 'fixture', key: 'adminFlags', value: cur }
      }
      const next = {
        ...cur,
        ...patchOrMutator,
        lightsOff: { ...cur.lightsOff, ...(patchOrMutator.lightsOff || {}) },
      }
      return { op: 'fixture', key: 'adminFlags', value: next }
    }, label)
  }

  // --- Teleport ---
  const tpSec = el(root, 'section', '', 'admin-section')
  el(tpSec, 'h3', 'Teleport')
  const targetLabel = el(tpSec, 'label', 'Target ')
  const targetSelect = el(targetLabel, 'select', '', 'admin-select')
  targetSelect.setAttribute('aria-label', 'Teleport target')
  el(targetSelect, 'option', 'Self').value = 'self'
  el(targetSelect, 'option', 'All users').value = 'all'
  const peers = typeof api.people === 'function' ? api.people() : []
  for (const person of peers) {
    const opt = el(targetSelect, 'option', `${person.name || 'Visitor'} (${person.id?.slice(0, 8) || ''})`)
    opt.value = person.id
  }

  const zoneGrid = el(tpSec, 'div', '', 'admin-grid')
  for (const name of Object.keys(ADMIN_ZONES)) {
    btn(zoneGrid, name, () => run({ op: 'teleport', target: targetSelect.value, zone: name }, `Teleported to ${name}.`))
  }

  const coordRow = el(tpSec, 'div', '', 'admin-row')
  const xLabel = el(coordRow, 'label', 'X ')
  const xInput = el(xLabel, 'input', '', 'admin-num')
  xInput.type = 'number'
  xInput.value = String(Math.round(api.player?.x ?? -550))
  const yLabel = el(coordRow, 'label', 'Y ')
  const yInput = el(yLabel, 'input', '', 'admin-num')
  yInput.type = 'number'
  yInput.value = String(Math.round(api.player?.y ?? 2950))
  btn(coordRow, 'Teleport coords', () => {
    const x = Number(xInput.value), y = Number(yInput.value)
    if (!Number.isFinite(x) || !Number.isFinite(y)) { setStatus('Enter valid X and Y coordinates.'); return }
    run({ op: 'teleport', target: targetSelect.value, x, y }, `Teleported to (${Math.round(x)}, ${Math.round(y)}).`)
  })

  if (peers.length) {
    const peerList = el(tpSec, 'div', '', 'admin-peers')
    for (const person of peers) {
      const row = el(peerList, 'div', '', 'admin-row')
      el(row, 'span', `${person.name || 'Visitor'} · ${api.room?.(person.x, person.y) ?? ''}`)
      btn(row, 'Go to', () => run({ op: 'teleport', target: 'self', x: Math.round(person.x), y: Math.round(person.y) }, `Moved to ${person.name || 'player'}.`))
      btn(row, 'Bring here', () => run({ op: 'teleport', target: person.id, x: Math.round(api.player?.x ?? -550), y: Math.round(api.player?.y ?? 2950) }, `Brought ${person.name || 'player'} here.`))
    }
  }

  // --- Gates & Doors ---
  const gateSec = el(root, 'section', '', 'admin-section')
  el(gateSec, 'h3', 'Gates & Doors')
  const gateGrid = el(gateSec, 'div', '', 'admin-grid')
  const gateButtons = new Map()
  const labelForGate = (key, title, defClosed) => {
    const val = api.read(key, defClosed)
    if (key.endsWith('Alarm')) return `${title}: ${val ? 'ON' : 'off'}`
    if (key.startsWith('rails')) return `${title}: ${val ? 'UP' : 'down'}`
    return `${title}: ${val ? 'CLOSED' : 'open'}`
  }
  const refreshGateButtons = () => {
    if (closed) return
    for (const [key, [b, title, defClosed]] of gateButtons) {
      try { b.textContent = labelForGate(key, title, defClosed) } catch {}
    }
  }
  for (const [key, title, defClosed] of GATE_CONTROLS) {
    const b = btn(gateGrid, labelForGate(key, title, defClosed), async () => {
      await run(() => ({ op: 'fixture', key, value: !api.read(key, defClosed) }), `${title} updated.`)
      refreshGateButtons()
    })
    gateButtons.set(key, [b, title, defClosed])
  }
  const runBulkGates = (targetClosed, skipAlarms, progressMsg, doneMsg) => serializeTask(async () => {
    if (closed) return
    try {
      for (const [key, , defClosed] of GATE_CONTROLS) {
        if (closed) return
        if (skipAlarms && key.endsWith('Alarm')) continue
        if (api.read(key, defClosed) !== targetClosed) {
          const res = await sendStep({ op: 'fixture', key, value: targetClosed }, progressMsg)
          if (closed) return
          if (res?.error) { refreshGateButtons(); return }
        }
      }
      if (closed) return
      refreshGateButtons()
      setStatus(doneMsg)
    } catch {
      if (!closed) {
        setStatus('Admin request failed.')
        refreshGateButtons()
      }
    }
  })
  const bulkRow = el(gateSec, 'div', '', 'admin-row')
  btn(bulkRow, 'Open all gates', () => runBulkGates(false, false, 'Opening all gates…', 'All gates opened.'))
  btn(bulkRow, 'Close all gates', () => runBulkGates(true, true, 'Closing all gates…', 'All gates closed.'))

  // --- Music & Audio ---
  const musicSec = el(root, 'section', '', 'admin-section')
  el(musicSec, 'h3', 'Music & Audio')
  const recordRow = el(musicSec, 'div', '', 'admin-grid')
  const records = api.skin?.records?.length ? api.skin.records : DEFAULT_RECORDS
  records.forEach((rec, i) => {
    const name = typeof rec === 'string' ? rec : (rec?.name || `Track ${i + 1}`)
    btn(recordRow, `${i + 1}. ${name}`, () => run({ op: 'fixture', key: 'music', value: i }, `Jukebox set to ${name}.`))
  })
  const tuneRow = el(musicSec, 'div', '', 'admin-grid')
  for (const [label, pattern] of TUNE_PRESETS) {
    btn(tuneRow, `Garden: ${label}`, () => run({ op: 'fixture', key: 'tune', value: pattern }, `Garden tune: ${label}.`))
  }
  const customTuneRow = el(musicSec, 'div', '', 'admin-row')
  const tuneInput = el(customTuneRow, 'input', '', 'admin-input')
  tuneInput.placeholder = '16-step tune (. and 1-9)'
  tuneInput.maxLength = 16
  tuneInput.value = String(api.read('tune', '') || '')
  btn(customTuneRow, 'Set tune', () => {
    const v = tuneInput.value.trim()
    if (v && !/^[.1-9]{16}$/.test(v)) { setStatus('Use 16 chars of "." or "1"-"9" (or blank for birdsong).'); return }
    run({ op: 'fixture', key: 'tune', value: v }, 'Garden tune updated.')
  })

  // --- World & Room Toggles ---
  const worldSec = el(root, 'section', '', 'admin-section')
  el(worldSec, 'h3', 'World & Room Toggles')

  for (const [rk, label] of [['arcade', 'Arcade lights'], ['den', 'Den lights'], ['hotel', 'Hotel lights']]) {
    const row = el(worldSec, 'div', '', 'admin-row')
    el(row, 'span', `${label}:`)
    for (const mode of ['auto', 'off', 'on']) {
      btn(row, mode.toUpperCase(), () => patchFlags({ lightsOff: { [rk]: mode } }, `${label}: ${mode}.`))
    }
  }

  const timeRow = el(worldSec, 'div', '', 'admin-row')
  el(timeRow, 'span', 'Time:')
  for (const mode of ['auto', 'day', 'night']) {
    btn(timeRow, mode.toUpperCase(), () => patchFlags({ timeOverride: mode }, `Time override: ${mode}.`))
  }

  const weatherRow = el(worldSec, 'div', '', 'admin-row')
  el(weatherRow, 'span', 'Weather:')
  for (const mode of ['auto', 'clear', 'rain', 'storm']) {
    btn(weatherRow, mode.toUpperCase(), () => patchFlags({ weatherOverride: mode }, `Weather override: ${mode}.`))
  }

  const themeRow = el(worldSec, 'div', '', 'admin-row')
  const themeLabel = el(themeRow, 'label', 'Room theme ')
  const themeSelect = el(themeLabel, 'select', '', 'admin-select')
  const curTheme = currentFlags().themeOverride
  for (const [val, label] of THEME_OPTIONS) {
    const opt = el(themeSelect, 'option', label)
    opt.value = val
    if (val === curTheme) opt.selected = true
  }
  btn(themeRow, 'Apply theme', () => patchFlags({ themeOverride: themeSelect.value }, 'Theme override updated.'))

  const miscRow = el(worldSec, 'div', '', 'admin-grid')
  btn(miscRow, 'Toggle Fridge', () => {
    let opened = false
    run(() => {
      const cur = api.read('fridge', { open: false })
      opened = !cur?.open
      return { op: 'fixture', key: 'fridge', value: { open: opened } }
    }, () => `Fridge ${opened ? 'opened' : 'closed'}.`)
  })
  btn(miscRow, 'Rotate Arcade games', () => run({ op: 'rotate-arcade' }, 'Arcade lineup rotated.'))
  const festRow = el(worldSec, 'div', '', 'admin-row')
  const festLabel = el(festRow, 'label', 'Festival plan ')
  const festSelect = el(festLabel, 'select', '', 'admin-select')
  const curFest = api.read('festival', [0, 0, 0])
  for (const [val, label] of FESTIVAL_PLANS) {
    const opt = el(festSelect, 'option', label)
    opt.value = String(val)
    if (curFest?.[0] === val) opt.selected = true
  }
  btn(festRow, 'Set festival', () => {
    const plan = Number(festSelect.value) || 0
    run(() => {
      const latestFest = api.read('festival', [0, 0, 0])
      const next = [plan, latestFest?.[1] ?? 0, latestFest?.[2] ?? 0]
      return { op: 'fixture', key: 'festival', value: next }
    }, 'Festival plan updated.')
  })

  // --- Admins Group ---
  const groupSec = el(root, 'section', '', 'admin-section')
  el(groupSec, 'h3', 'Admins group')
  const memberBox = el(groupSec, 'div', '', 'admin-members')
  const isOwner = Boolean(api.admin?.isOwner?.())
  function renderMembers(members = []) {
    if (closed) return
    memberBox.replaceChildren()
    if (!members.length) {
      el(memberBox, 'p', 'No enrolled admins yet.')
      return
    }
    for (const m of members) {
      const row = el(memberBox, 'div', '', 'admin-row')
      el(row, 'span', `${m.actor} (${m.role})`)
      if (isOwner) {
        btn(row, 'Remove', async () => {
          const res = await run({ op: 'group-remove', actor: m.actor }, 'Member removed.')
          if (!closed && Array.isArray(res?.members)) renderMembers(res.members)
        })
      }
    }
  }
  if (isOwner) {
    const addRow = el(groupSec, 'div', '', 'admin-row')
    const idInput = el(addRow, 'input', '', 'admin-input')
    idInput.placeholder = 'Hotel ID (u-...)'
    const roleSelect = el(addRow, 'select', '', 'admin-select')
    el(roleSelect, 'option', 'member').value = 'member'
    el(roleSelect, 'option', 'admin').value = 'admin'
    btn(addRow, 'Add to admins', async () => {
      const actor = idInput.value.trim()
      if (!/^u-[a-f0-9]{32}$/.test(actor)) { setStatus('Enter a valid hotel ID (u- + 32 hex).'); return }
      const res = await run({ op: 'group-add', actor, role: roleSelect.value }, 'Added to admins group.')
      if (!closed && Array.isArray(res?.members)) { idInput.value = ''; renderMembers(res.members) }
    })
  }
  serializeTask(() => (closed ? null : api.admin.request({ op: 'group-list' }))).then(res => {
    if (!closed && Array.isArray(res?.members)) renderMembers(res.members)
  }).catch(() => {})

  // --- Warehouse & Arcade ---
  const whSec = el(root, 'section', '', 'admin-section')
  el(whSec, 'h3', 'Warehouse & Arcade')
  const carryRow = el(whSec, 'div', '', 'admin-grid')
  btn(carryRow, 'Pick up nearest cabinet', () => {
    if (typeof api.adminWarehouse?.pickupNearest === 'function') {
      void api.adminWarehouse.pickupNearest()
      setStatus('Picking up nearest cabinet…')
      return
    }
    setStatus('Stand near a Warehouse cabinet and press G.')
  })
  btn(carryRow, 'Drop carried cabinet', () => {
    if (typeof api.adminWarehouse?.dropCarried === 'function') {
      void api.adminWarehouse.dropCarried()
      setStatus('Dropping carried cabinet…')
      return
    }
    setStatus('Not currently carrying a cabinet.')
  })
  btn(carryRow, 'Cancel carry', () => {
    if (typeof api.adminWarehouse?.cancelCarry === 'function') {
      void api.adminWarehouse.cancelCarry()
    } else {
      run({ op: 'cabinet-cancel-carry' }, 'Carry cancelled.')
    }
  })

  const syncRow = el(whSec, 'div', '', 'admin-row')
  const syncLabel = el(syncRow, 'label', 'Cabinet ID ')
  const syncInput = el(syncLabel, 'input', '', 'admin-input')
  syncInput.placeholder = 'e.g. bricks'
  const nearCab = api.adminWarehouse?.nearestCabinet?.()
  if (nearCab?.game?.id) syncInput.value = nearCab.game.id
  btn(syncRow, 'Sync Registration', () => {
    const cabinetId = syncInput.value.trim()
    if (!cabinetId) { setStatus('Enter a cabinet ID to sync registration.'); return }
    run({ op: 'cabinet-sync-registration', cabinetId }, res => {
      const s = res?.placement?.slot
      return s ? `Synced ${cabinetId} to (${s.x}, ${s.y}) slot #${s.slotIndex}.` : `Synced ${cabinetId}.`
    })
  })

  const shuffleRow = el(whSec, 'div', '', 'admin-grid')
  btn(shuffleRow, 'Shuffle Warehouse (Nudge ×2)', () =>
    run({ op: 'warehouse-shuffle', mode: 'nudge', cycles: 2 }, res => `Shuffled ${res?.count ?? 0} cabinets (nudge).`))
  btn(shuffleRow, 'Shuffle Warehouse (Reroll ×1)', () =>
    run({ op: 'warehouse-shuffle', mode: 'reroll', cycles: 1 }, res => `Rerolled ${res?.count ?? 0} cabinets.`))

  const arcadeRow = el(whSec, 'div', '', 'admin-row')
  const slotLabel = el(arcadeRow, 'label', 'Arcade slot (0-23) ')
  const slotInput = el(slotLabel, 'input', '', 'admin-num')
  slotInput.type = 'number'
  slotInput.min = '0'
  slotInput.max = '23'
  slotInput.value = '0'
  const gameLabel = el(arcadeRow, 'label', 'Game ID ')
  const gameInput = el(gameLabel, 'input', '', 'admin-input')
  gameInput.placeholder = 'e.g. chess'
  btn(arcadeRow, 'Set Arcade slot', async () => {
    const slot = Number(slotInput.value)
    const gid = gameInput.value.trim()
    if (!Number.isInteger(slot) || slot < 0 || slot >= 24) { setStatus('Slot must be 0..23.'); return }
    if (!gid) { setStatus('Enter a game ID.'); return }
    const cur = typeof api.readArcadeLayout === 'function' ? api.readArcadeLayout() : (api.arcadeLayout ?? null)
    const next = Array.isArray(cur) ? cur.slice(0, 24) : new Array(24).fill(null)
    while (next.length < 24) next.push(null)
    next[slot] = gid
    await run({ op: 'arcade-layout-set', slots: next }, `Arcade slot #${slot} set to ${gid}.`)
  })
  btn(arcadeRow, 'Reset Arcade layout', () =>
    run({ op: 'arcade-layout-set', slots: null }, 'Arcade layout reset to default.'))

  if (typeof helpers?.onReady === 'function') helpers.onReady(root)
  return root
}
