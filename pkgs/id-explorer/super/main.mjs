import {placeLabel,wrapBubble} from './labels.mjs'
import {account,hotelScope,takeRoom,storageKey,roomGate,rooms,ROOM_REFUSAL_LABELS} from './places.mjs'
import {openAdminMenu} from './admin.mjs'
import {choices,duration,interrupt,speech,stickers} from './expressions.mjs'
import {contacts,editContact,friends} from './contacts.mjs'
import {postcards} from './postcards.mjs'
import {openRoomText} from './room-text.mjs'
import {roomSafety} from './safety.mjs'
import {chatLogPanel} from './chat-log.mjs'
import {arcadeRefresh} from './curation.mjs'
import {encodePortrait,portraitFor} from '../community/portraits.mjs'
import {startPlayerPresence} from '../community/presence.mjs'
import {decorate} from './events.mjs'
import {floor,spawn} from './floor.mjs'
import {watchInsets,cameraFrame} from './camera.mjs'
import {movement,near,catalog,gap,SPRINT_HOLD_SEC} from './play.mjs'
import {arrangeShortcuts,options,settings,tapTarget,pollGamepad} from './controls.mjs'
import {cabinetURL,cabinetView} from './cabinet.mjs'
import {clickWalk,destinations} from './walk.mjs'
import {touchControls,layoutControls} from './touch.mjs'
import {art,seatedActor} from './art.mjs'
import {warehouse,drawWarehouseItem,WAREHOUSE_HALF_W,WAREHOUSE_W,WAREHOUSE_H,directory as warehouseDirectory,layoutForStation,address as warehouseAddress} from './tube.mjs'
import {worldToStation} from './warehouse-placement.mjs'
import {atmosphere,alcoholStage,CHAT_CHANNELS,parseChatChannel,canHearMessage} from './atmosphere.mjs'
import {backroom,createPoolAnimator,shoot} from './backroom.mjs'
import {connect,movementOnly} from './sync.mjs'
import {history as journal, createIdentityWatcher, privatePage} from './history.mjs'
import {wardrobe,skin,visit} from './wardrobe.mjs'
import {boards,isPoolGame,resolveBoardSource,resultArchive} from './boards.mjs'
import {openForums} from './forums.mjs'
import {createSuperCommandHost} from './command-host.mjs'
import {lanterns} from './lanterns.mjs'
import {rally} from './rally.mjs'
import {defaultAlias} from '../player/club/identity.mjs'
import {createGraphRecorder} from './graph-sync.mjs'
import {buildRegistryFallbackNotices,loadNotices,renderNoticesDom} from '../platforms/notices-panel.mjs'
import {isFirstLoadNoticeHidden,setFirstLoadNoticeHidden,showWebNoticeToast} from '../platforms/first-load-notice.mjs'

export {CHAT_CHANNELS,parseChatChannel,canHearMessage}

export const STICK_DEAD_ZONE = 10
export const STICK_RUN_ZONE = 48
export const STICK_DIAGONAL_RATIO = 0.383
export const BACKROOM_MIN_X = -72
export const BACKROOM_MAX_X = 840
export const BACKROOM_WIDTH = BACKROOM_MAX_X - BACKROOM_MIN_X

export function nextShowPad(current) {
  if (current === 'on') return 'off'
  if (current === 'off') return 'auto'
  return 'on'
}

export function bindDialogClose({
  dialog,
  canvas,
  compose,
  clean,
  wake,
  isRoomClosed = () => false,
  defer = queueMicrotask,
}) {
  let closeHandled = false
  function refocusIfReady() {
    if (!dialog.open && compose.hidden && !isRoomClosed()) {
      canvas.focus({ preventScroll: true })
    }
  }
  function resetCycle() {
    closeHandled = false
  }
  function finish(runClean) {
    if (runClean) clean()
    refocusIfReady()
    wake()
    defer(refocusIfReady)
  }
  function close() {
    const wasOpen = Boolean(dialog.open)
    if (wasOpen) {
      clean()
      closeHandled = true
      try {
        dialog.close()
      } catch (err) {
        closeHandled = false
        throw err
      }
    } else {
      clean()
    }
    finish(false)
  }
  function onClose() {
    if (dialog.open) return
    if (closeHandled) {
      defer(refocusIfReady)
      return
    }
    closeHandled = true
    try {
      finish(true)
    } catch (err) {
      closeHandled = false
      throw err
    }
  }
  function onCancel() {
    if (dialog.open) closeHandled = false
  }
  dialog.addEventListener('close', onClose)
  dialog.addEventListener('cancel', onCancel)
  for (const method of ['showModal', 'show']) {
    if (typeof dialog[method] === 'function') {
      const original = dialog[method].bind(dialog)
      try {
        dialog[method] = (...args) => {
          closeHandled = false
          return original(...args)
        }
      } catch {
        // Non-writable dialog method; callers can invoke resetCycle() if needed.
      }
    }
  }
  return { close, onClose, resetCycle }
}

export function createSuperBackHandler({
  documentRef = globalThis.document,
  dialog,
  compose,
  exitBtn,
  closeDialog,
  dismissCompose,
  isRoomClosed = () => false,
  isIdentityLocked = () => false,
}) {
  return function handleBack() {
    const layoutEditor = documentRef?.getElementById?.('layout-editor')
    if (layoutEditor?.open) {
      layoutEditor.close?.()
      return true
    }
    if (compose && !compose.hidden) {
      dismissCompose?.()
      return true
    }
    if (dialog?.open) {
      const replaySheet = dialog.querySelector?.('.cabinet-replay-sheet')
      if (replaySheet) {
        const closeBtn = replaySheet.querySelector?.('.cabinet-replay-close')
        if (closeBtn?.click) {
          try { closeBtn.click() } catch {}
        } else replaySheet.remove?.()
        return true
      }
      const drawer = dialog.querySelector?.('.cabinet-scores')
      if (drawer) {
        const scoresBtn = dialog.querySelector?.('header .cabinet-scores-toggle[aria-expanded="true"]')
        if (scoresBtn?.click) {
          try { scoresBtn.click() } catch {}
        } else drawer.remove?.()
        return true
      }
      const tools = dialog.querySelector?.('header .cabinet-tools[aria-expanded="true"]')
      if (tools) {
        tools.click()
        tools.focus({ preventScroll: true })
        return true
      }
      if (exitBtn?.hidden || isRoomClosed() || isIdentityLocked()) return true
      try { closeDialog?.() } catch {}
      return true
    }
    return false
  }
}

const clamp = (v, min, max) => Math.max(min, Math.min(max, v))
const within = (v, l, r) => (l > r ? (l + r) / 2 : Math.min(r, Math.max(l, v)))

const CODE_TO_ACTION = new Map([
  ['KeyW', 'w'], ['ArrowUp', 'w'],
  ['KeyS', 's'], ['ArrowDown', 's'],
  ['KeyA', 'a'], ['ArrowLeft', 'a'],
  ['KeyD', 'd'], ['ArrowRight', 'd'],
  ['KeyX', 'x'],
  ['Space', ' '],
  ['ShiftLeft', 'shift'], ['ShiftRight', 'shift'],
  ['Enter', 'enter'],
  ['Escape', 'escape'],
  ['KeyR', 'r'],
])
const KEY_FALLBACK_TO_ACTION = new Map([
  ['w', 'w'], ['arrowup', 'w'],
  ['s', 's'], ['arrowdown', 's'],
  ['a', 'a'], ['arrowleft', 'a'],
  ['d', 'd'], ['arrowright', 'd'],
  ['x', 'x'],
  [' ', ' '],
  ['shift', 'shift'],
  ['enter', 'enter'],
  ['escape', 'escape'],
  ['r', 'r'],
])

export function isEditableElement(el) {
  if (!el) return false
  if (el.isContentEditable === true) return true
  const tag = typeof el.tagName === 'string' ? el.tagName.toUpperCase() : ''
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true
  const ce = typeof el.getAttribute === 'function' ? el.getAttribute('contenteditable') : null
  if (ce !== null && ce !== undefined && String(ce).toLowerCase() !== 'false') return true
  if (typeof el.closest === 'function') {
    if (el.closest('input,select,textarea,[role="textbox"],[role="slider"],[role="combobox"]')) return true
    const ceAncestor = el.closest('[contenteditable]')
    if (ceAncestor) {
      if (ceAncestor.isContentEditable === false) return false
      const val = ceAncestor.getAttribute?.('contenteditable')
      if (val === null || val === undefined || String(val).toLowerCase() !== 'false') return true
    }
    return false
  }
  const role = el.getAttribute?.('role')
  return role === 'textbox' || role === 'slider' || role === 'combobox'
}

export function isButtonLike(el) {
  if (!el || el.disabled) return false
  const tag = typeof el.tagName === 'string' ? el.tagName.toUpperCase() : ''
  if (tag === 'BUTTON' || tag === 'SUMMARY') return true
  if (tag === 'A' && typeof el.getAttribute === 'function' && el.getAttribute('href') !== null) return true
  if (typeof el.closest === 'function') {
    const match = el.closest('button,summary,a[href],[role="button"]')
    if (!match || match.disabled) return false
    return true
  }
  return el.getAttribute?.('role') === 'button'
}

export function createKeyOwners() {
  const owners = new Map()
  const actionSources = new Map()
  function mapEvent(e) {
    if (e?.code && CODE_TO_ACTION.has(e.code)) {
      return { sourceId: `key:${e.code}`, action: CODE_TO_ACTION.get(e.code) }
    }
    const key = typeof e?.key === 'string' ? e.key.toLowerCase() : ''
    if (KEY_FALLBACK_TO_ACTION.has(key)) {
      return { sourceId: `key:${e?.code || key}`, action: KEY_FALLBACK_TO_ACTION.get(key) }
    }
    return null
  }
  function releaseSource(sourceId) {
    const action = owners.get(sourceId)
    if (action === undefined) return null
    owners.delete(sourceId)
    const set = actionSources.get(action)
    if (set) {
      set.delete(sourceId)
      if (!set.size) actionSources.delete(action)
    }
    return action
  }
  function pressSource(sourceId, action) {
    const prev = owners.get(sourceId)
    if (prev !== undefined && prev !== action) releaseSource(sourceId)
    owners.set(sourceId, action)
    let set = actionSources.get(action)
    if (!set) { set = new Set(); actionSources.set(action, set) }
    set.add(sourceId)
    return action
  }
  function press(e) {
    const mapped = mapEvent(e)
    if (!mapped) return null
    pressSource(mapped.sourceId, mapped.action)
    return mapped
  }
  function release(e) {
    const mapped = mapEvent(e)
    if (!mapped) return null
    const released = releaseSource(mapped.sourceId)
    return released !== null ? { sourceId: mapped.sourceId, action: released } : null
  }
  function clear() {
    const removed = [...actionSources.keys()]
    owners.clear()
    actionSources.clear()
    return removed
  }
  return {
    owners,
    mapEvent,
    press,
    release,
    pressSource,
    releaseSource,
    has: action => (actionSources.get(action)?.size ?? 0) > 0,
    sourceCount: action => actionSources.get(action)?.size ?? 0,
    clear,
  }
}

export function computeStick(dx, dy, opts = {}) {
  if (!Number.isFinite(dx) || !Number.isFinite(dy)) {
    return { active: false, x: 0, y: 0, fast: false, distance: 0 }
  }
  const deadZone = Number.isFinite(opts?.deadZone) && opts.deadZone >= 0 ? opts.deadZone : STICK_DEAD_ZONE
  const runZone = Number.isFinite(opts?.runZone) && opts.runZone >= 0 ? opts.runZone : STICK_RUN_ZONE
  const length = Math.hypot(dx, dy)
  if (!Number.isFinite(length)) {
    return { active: false, x: 0, y: 0, fast: false, distance: 0 }
  }
  if (length === 0) {
    return { active: false, x: 0, y: 0, fast: false, distance: 0 }
  }
  if (length < deadZone) {
    return { active: true, x: 0, y: 0, fast: false, distance: length }
  }
  const fast = length >= runZone
  const absX = Math.abs(dx), absY = Math.abs(dy)
  const sx = dx < 0 ? -1 : 1, sy = dy < 0 ? -1 : 1
  if (Math.min(absX, absY) > length * STICK_DIAGONAL_RATIO) {
    return { active: true, x: sx * Math.SQRT1_2, y: sy * Math.SQRT1_2, fast, distance: length }
  }
  return absX >= absY
    ? { active: true, x: sx, y: 0, fast, distance: length }
    : { active: true, x: 0, y: sy, fast, distance: length }
}

export function bindPointerControl(el, { onStart, onMove, onEnd } = {}) {
  let activePointer = null
  let pointerHandled = false
  let fallbackBound = false
  const winUp = e => finish(e, false)
  const winCancel = e => finish(e, true)
  function unbindFallback() {
    if (!fallbackBound) return
    fallbackBound = false
    globalThis.removeEventListener?.('pointerup', winUp)
    globalThis.removeEventListener?.('pointercancel', winCancel)
  }
  function bindFallback() {
    if (fallbackBound || typeof globalThis.addEventListener !== 'function') return
    fallbackBound = true
    globalThis.addEventListener('pointerup', winUp)
    globalThis.addEventListener('pointercancel', winCancel)
  }
  if (el) el.oncontextmenu = e => e.preventDefault?.()
  function down(e) {
    if (e?.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return
    if (activePointer !== null) return
    e?.preventDefault?.()
    const pid = e?.pointerId ?? 0
    activePointer = pid
    let captured = false
    if (typeof el?.setPointerCapture === 'function') {
      try { el.setPointerCapture(pid); captured = true } catch { captured = false }
    }
    if (!captured) bindFallback()
    pointerHandled = true
    onStart?.(e, pid)
  }
  function move(e) {
    const pid = e?.pointerId ?? 0
    if (activePointer === null || pid !== activePointer) return
    onMove?.(e, pid)
  }
  function finish(e, cancelled) {
    const pid = e?.pointerId ?? 0
    if (activePointer === null || pid !== activePointer) return
    activePointer = null
    unbindFallback()
    const outside = Boolean(e?.target && el && e.target !== el && (typeof el.contains !== 'function' || !el.contains(e.target)))
    if (cancelled || outside) pointerHandled = false
    try {
      if (el?.hasPointerCapture?.(pid)) el.releasePointerCapture?.(pid)
    } catch { /* ignore */ }
    onEnd?.(e, pid, cancelled)
  }
  if (el?.addEventListener) {
    el.addEventListener('pointerdown', down)
    el.addEventListener('pointermove', move)
    el.addEventListener('pointerup', e => finish(e, false))
    el.addEventListener('pointercancel', e => finish(e, true))
    el.addEventListener('lostpointercapture', e => finish(e, false))
  }
  return {
    isHandled: () => pointerHandled,
    isActive: () => activePointer !== null,
    consumeHandled: () => { const v = pointerHandled; pointerHandled = false; return v },
    activePointer: () => activePointer,
    reset() { activePointer = null; pointerHandled = false; unbindFallback() },
  }
}

export function createFrameScheduler(opts = {}) {
  const simHz = Number.isFinite(opts.simHz) && opts.simHz > 0 ? opts.simHz : 60
  const drawHz = Number.isFinite(opts.drawHz) && opts.drawHz > 0 ? opts.drawHz : 60
  const fallbackDrawHz = Number.isFinite(opts.fallbackDrawHz) && opts.fallbackDrawHz > 0 ? Math.min(drawHz, opts.fallbackDrawHz) : Math.min(30, drawHz)
  const slowFrameMs = opts.slowFrameMs ?? 18
  const slowStreakThreshold = opts.slowStreakThreshold ?? 3
  const fastRecoverThreshold = opts.fastRecoverThreshold ?? 12
  const maxSubsteps = opts.maxSubsteps ?? 4
  const simStepMs = 1000 / simHz
  let prefersReducedMotion = Boolean(opts.prefersReducedMotion)
  let effectiveDrawHz = drawHz
  let slowStreak = 0
  let fastStreak = 0
  let lastDrawMs = null
  let lastTickMs = null
  let simAccumMs = 0
  let dirty = true
  let wasActive = false
  let droppedTicks = 0
  return {
    step(nowMs, lastWorkMs = null, hasActivity = false) {
      const t = Number.isFinite(nowMs) ? nowMs : (lastTickMs ?? 0)
      const deltaMs = lastTickMs === null ? 0 : Math.max(0, Math.min(250, t - lastTickMs))
      lastTickMs = t
      const idleStop = Boolean(prefersReducedMotion && !hasActivity)
      if (hasActivity) wasActive = true
      else if (wasActive) { dirty = true; wasActive = false }
      let rawSteps = 0
      if (idleStop) {
        simAccumMs = 0
      } else {
        simAccumMs += deltaMs
        rawSteps = Math.floor(simAccumMs / simStepMs)
        if (rawSteps > maxSubsteps) {
          droppedTicks += rawSteps - maxSubsteps
          rawSteps = maxSubsteps
        }
        simAccumMs = Math.max(0, simAccumMs - rawSteps * simStepMs)
      }
      if (lastWorkMs != null && Number.isFinite(lastWorkMs) && lastWorkMs >= 0) {
        if (lastWorkMs > slowFrameMs) {
          slowStreak += 1
          fastStreak = 0
          if (slowStreak >= slowStreakThreshold) effectiveDrawHz = fallbackDrawHz
        } else if (lastWorkMs <= 10) {
          // Accept 0ms fast frames so sub-millisecond frames recover from 30Hz back to 60Hz.
          fastStreak += 1
          slowStreak = 0
          if (fastStreak >= fastRecoverThreshold) effectiveDrawHz = drawHz
        } else {
          // Mid-band (10, slowFrameMs] resets both streaks.
          slowStreak = 0
          fastStreak = 0
        }
      }
      if (lastDrawMs !== null && t < lastDrawMs) lastDrawMs = null
      const drawIntervalMs = 1000 / effectiveDrawHz
      const drawReady = lastDrawMs === null || t - lastDrawMs >= drawIntervalMs - 0.5
      const shouldDraw = dirty || (!idleStop && drawReady)
      if (shouldDraw) {
        dirty = false
        lastDrawMs = t
      }
      return { simSteps: rawSteps, simDtSec: 1 / simHz, shouldDraw, effectiveHz: effectiveDrawHz, droppedTicks, requestIdleStop: idleStop }
    },
    markDirty() { dirty = true },
    setReducedMotion(value) { prefersReducedMotion = Boolean(value); dirty = true },
    getState: () => ({ effectiveHz: effectiveDrawHz, slowStreak, fastStreak, prefersReducedMotion, dirty, droppedTicks }),
  }
}

export function computeCamera({ player, cam, viewportW, viewportH, bounds, riding = false, reducedMotion = false, dt = 0 }) {
  if (!Number.isFinite(viewportW) || !Number.isFinite(viewportH) || viewportW <= 0 || viewportH <= 0) {
    return { valid: false, zoom: 1, w: 0, h: 0, x: cam?.x ?? 0, y: cam?.y ?? 0, targetX: cam?.x ?? 0, targetY: cam?.y ?? 0, snapped: true }
  }
  const px = Number.isFinite(player?.x) ? player.x : 0
  const py = Number.isFinite(player?.y) ? player.y : 0
  const cx = Number.isFinite(cam?.x) ? cam.x : px
  const cy = Number.isFinite(cam?.y) ? cam.y : py
  const zoom = within(Math.min(viewportW / 660, viewportH / 530), 0.88, 1.56)
  const w = viewportW / zoom, h = viewportH / zoom
  const warehouse = py < 220
  let x = px, y = py
  if (!warehouse && bounds) {
    const isBackroom = bounds.left === BACKROOM_MIN_X && bounds.right === BACKROOM_MAX_X
    if (isBackroom && w > bounds.right - bounds.left) {
      // Pin Backroom east wall flush to the right screen edge on wide viewports (S11.10).
      x = bounds.right - w / 2
    } else {
      x = within(x, bounds.left + w / 2, bounds.right - w / 2)
      x = within(x, px - w / 2 + 55, px + w / 2 - 55)
    }
    y = within(y, bounds.top + h / 2, bounds.bottom - h / 2)
    y = within(y, py - h / 2 + 50, py + h / 2 - Math.min(195, h * 0.46))
  }
  const snap = Boolean(riding || reducedMotion || Math.hypot(x - cx, y - cy) > 1300)
  const safeDt = Number.isFinite(dt) && dt > 0 ? Math.min(0.1, dt) : 0
  const weight = snap ? 1 : 1 - Math.exp(-safeDt * 9)
  return { valid: true, zoom, w, h, x: cx + (x - cx) * weight, y: cy + (y - cy) * weight, targetX: x, targetY: y, snapped: snap }
}

export function screenToWorld(clientX, clientY, cam, zoom, metrics = {}) {
  if (!Number.isFinite(clientX) || !Number.isFinite(clientY) || !Number.isFinite(zoom) || zoom <= 0) return null
  const m = metrics && typeof metrics === 'object' ? metrics : {}
  const cx = Number.isFinite(cam?.x) ? cam.x : 0
  const cy = Number.isFinite(cam?.y) ? cam.y : 0
  const rectW = m.rectWidth, rectH = m.rectHeight
  if (!Number.isFinite(rectW) || rectW <= 0 || !Number.isFinite(rectH) || rectH <= 0) {
    const vw = Number.isFinite(m.viewportWidth) && m.viewportWidth > 0 ? m.viewportWidth : 0
    const vh = Number.isFinite(m.viewportHeight) && m.viewportHeight > 0 ? m.viewportHeight : 0
    if (!vw || !vh) return null
    return { x: cx + (clientX - vw / 2) / zoom, y: cy + (clientY - vh / 2) / zoom }
  }
  const rectLeft = Number.isFinite(m.rectLeft) ? m.rectLeft : 0
  const rectTop = Number.isFinite(m.rectTop) ? m.rectTop : 0
  const offsetW = Number.isFinite(m.offsetWidth) && m.offsetWidth > 0 ? m.offsetWidth : rectW
  const offsetH = Number.isFinite(m.offsetHeight) && m.offsetHeight > 0 ? m.offsetHeight : rectH
  const clientW = m.clientWidth !== undefined ? m.clientWidth : offsetW
  const clientH = m.clientHeight !== undefined ? m.clientHeight : offsetH
  const borderLeft = Number.isFinite(m.clientLeft) ? m.clientLeft : 0
  const borderTop = Number.isFinite(m.clientTop) ? m.clientTop : 0
  if (!Number.isFinite(clientW) || clientW <= 0 || !Number.isFinite(clientH) || clientH <= 0) return null
  const localCssX = ((clientX - rectLeft) * offsetW) / rectW - borderLeft
  const localCssY = ((clientY - rectTop) * offsetH) / rectH - borderTop
  return {
    x: cx + (localCssX - clientW / 2) / zoom,
    y: cy + (localCssY - clientH / 2) / zoom,
  }
}

export function backroomShroudAlpha({ playerX = 0, playerY = 0, camX = 0, viewW = 0, reducedMotion = false, panSpan = 160 } = {}) {
  if (playerY < 220) return playerX >= BACKROOM_MIN_X && playerX <= 72 ? 0 : 1
  const inBackroom = playerX >= BACKROOM_MIN_X && playerX < BACKROOM_MAX_X && playerY >= 220 && playerY < 1840
  if (!inBackroom) return 1
  if (reducedMotion) return 0
  const safeSpan = Number.isFinite(panSpan) && panSpan > 0 ? panSpan : 160
  const rightEdge = (Number.isFinite(camX) ? camX : 0) + (Number.isFinite(viewW) ? viewW / 2 : 0)
  const progress = clamp((rightEdge - BACKROOM_MIN_X) / safeSpan, 0, 1)
  return 1 - progress
}

export function isBackroomShrouded(p, shroudAlpha) {
  return Boolean(p && shroudAlpha > 0.5 && p.x >= -62 && p.x < 830 && p.y >= 230 && p.y < 1830)
}

export function painterOrderY(o) {
  // Elevated feet should paint above the tabletop even on its north half.
  if(!o?.kind && o?.jump>=25)return (o.y??0)+Math.min(128,o.jump*4)
  return Number.isFinite(o?.paintY) ? o.paintY : (o?.y ?? 0)
}

export function gatherNearby(p, tubeObjects = [], hotelObjects = []) {
  if (!p || typeof p !== 'object') return []
  const px = Number.isFinite(p.x) ? p.x : 0
  const py = Number.isFinite(p.y) ? p.y : 0
  const fromHotel = (Array.isArray(hotelObjects) ? hotelObjects : []).filter(
    o => o && Math.abs(px - o.x) < (o.w || 0) / 2 + 170 && Math.abs(py - o.y) < (o.h || 0) / 2 + 170
  )
  const fromTube = Array.isArray(tubeObjects) ? tubeObjects : []
  const nearThreshold = Math.abs(py - 220) < 90
  if (!nearThreshold) return py < 220 ? fromTube : fromHotel
  const seenRefs = new Set()
  const merged = []
  for (const list of [fromTube, fromHotel]) {
    for (const o of list) {
      if (!o || seenRefs.has(o)) continue
      seenRefs.add(o)
      merged.push(o)
    }
  }
  return merged
}

export function computeLabelView(camX, camY, viewW, viewH, zoom = 1, insets = {}) {
  const cx = Number.isFinite(camX) ? camX : 0
  const cy = Number.isFinite(camY) ? camY : 0
  const vw = Number.isFinite(viewW) && viewW > 0 ? viewW : 0
  const vh = Number.isFinite(viewH) && viewH > 0 ? viewH : 0
  const z = Number.isFinite(zoom) && zoom > 0 ? zoom : 1
  const safeInsets = insets && typeof insets === 'object' ? insets : {}
  const leftPx = Number.isFinite(safeInsets.left) && safeInsets.left >= 0 ? safeInsets.left : 6
  const rightPx = Number.isFinite(safeInsets.right) && safeInsets.right >= 0 ? safeInsets.right : 6
  const topPx = Number.isFinite(safeInsets.top) && safeInsets.top >= 0 ? safeInsets.top : 72
  const bottomPx = Number.isFinite(safeInsets.bottom) && safeInsets.bottom >= 0 ? safeInsets.bottom : 24
  const vLeft = cx - vw / 2, vRight = cx + vw / 2
  const vTop = cy - vh / 2, vBottom = cy + vh / 2
  const cl = clamp(vLeft + Math.max(6, leftPx / z), vLeft, vRight)
  const cr = clamp(vRight - Math.max(6, rightPx / z), vLeft, vRight)
  const ct = clamp(vTop + Math.max(4, topPx / z), vTop, vBottom)
  const cb = clamp(vBottom - Math.max(4, bottomPx / z), vTop, vBottom)
  const midX = (cl + cr) / 2, midY = (ct + cb) / 2
  return {
    left: cl <= cr ? cl : midX,
    right: cl <= cr ? cr : midX,
    top: ct <= cb ? ct : midY,
    bottom: ct <= cb ? cb : midY,
  }
}

export function createChatTimestamps(clock = () => performance.now()) {
  const entries = new Map()
  const order = []
  const ensure = key => {
    const k = String(key)
    let rec = entries.get(k)
    if (!rec) {
      rec = { key: k, submitTs: null, echoTs: null, paintTs: null }
      entries.set(k, rec)
      order.push(k)
      if (order.length > 64) entries.delete(order.shift())
    }
    return rec
  }
  const stamp = (key, field, ts) => {
    const rec = ensure(key)
    const val = Number.isFinite(ts) ? ts : clock()
    if (rec[field] === null) rec[field] = val
    return rec
  }
  return {
    markSubmit: (key, ts) => stamp(key, 'submitTs', ts),
    markEcho: (key, ts) => stamp(key, 'echoTs', ts),
    markPaint: (key, ts) => stamp(key, 'paintTs', ts),
    get: key => entries.get(String(key)) ?? null,
    latest: () => (order.length ? entries.get(order[order.length - 1]) : null),
    summary: () => {
      const rec = order.length ? entries.get(order[order.length - 1]) : null
      if (!rec) return null
      return {
        key: rec.key.length > 64 ? Array.from(rec.key).slice(0, 64).join('') : rec.key,
        submitToEchoMs: rec.submitTs != null && rec.echoTs != null ? Number((rec.echoTs - rec.submitTs).toFixed(2)) : null,
        echoToPaintMs: rec.echoTs != null && rec.paintTs != null ? Number((rec.paintTs - rec.echoTs).toFixed(2)) : null,
        submitToPaintMs: rec.submitTs != null && rec.paintTs != null ? Number((rec.paintTs - rec.submitTs).toFixed(2)) : null,
      }
    },
    discard: key => {
      const k = String(key)
      entries.delete(k)
      const idx = order.indexOf(k)
      if (idx >= 0) order.splice(idx, 1)
    },
    flush: () => { entries.clear(); order.length = 0 },
  }
}

export function prunePendingSubmits(queue, now, ttlMs = 30000) {
  if (!Array.isArray(queue) || !Number.isFinite(now)) return
  for (let i = queue.length - 1; i >= 0; i--) {
    const item = queue[i]
    if (!item || (Number.isFinite(item.submitTs) && now - item.submitTs > ttlMs)) queue.splice(i, 1)
  }
}

export function matchPendingSubmit(queue, text, now, ttlMs = 30000) {
  if (!Array.isArray(queue) || !queue.length) return null
  prunePendingSubmits(queue, now, ttlMs)
  const idx = queue.findIndex(item => item.text === text)
  if (idx < 0) return null
  return queue.splice(idx, 1)[0]
}

export function computeDomInsets({ hudRect, hintRect, hintAnchor, hintStyle, motionRect, motionAnchor, motionStyle, footRect, keysRect, viewportH = 0 } = {}) {
  const vh = Number.isFinite(viewportH) && viewportH > 0 ? viewportH : 0
  let top = Math.max(hudRect?.bottom ?? 0, 12)
  let bottom = Math.max(
    footRect?.height && vh ? vh - footRect.top : 0,
    keysRect?.height && vh ? vh - keysRect.top : 0,
    12,
  )
  const hintVisible = Boolean(
    hintRect && (
      Number.isFinite(hintRect.height) ? hintRect.height > 0
        : Number.isFinite(hintRect.top) && Number.isFinite(hintRect.bottom) ? hintRect.bottom > hintRect.top
        : Number.isFinite(hintRect.bottom) && hintRect.bottom > 0
    ),
  )
  if (hintVisible) {
    const anchor = (String(hintAnchor ?? '').trim() || String(hintStyle?.getPropertyValue?.('--hint-anchor') ?? '').trim()).toLowerCase()
    const isTop = anchor === 'top' || (anchor !== 'bottom' && Number.isFinite(hintRect.bottom) && hintRect.bottom <= vh / 2)
    if (isTop) {
      if (Number.isFinite(hintRect.bottom)) top = Math.max(top, hintRect.bottom)
    } else if (vh && Number.isFinite(hintRect.top)) {
      bottom = Math.max(bottom, vh - hintRect.top)
    }
  }
  if (motionRect?.height) {
    const anchor = (motionAnchor ?? motionStyle?.getPropertyValue?.('--motion-anchor') ?? '').trim()
    if (anchor === 'top') top = Math.max(top, motionRect.bottom)
    else if (anchor === 'bottom') bottom = Math.max(bottom, vh - motionRect.top)
    else if (motionRect.bottom <= vh / 2) top = Math.max(top, motionRect.bottom)
    else bottom = Math.max(bottom, vh - motionRect.top)
  }
  return { top, bottom, left: 6, right: 6 }
}

export function applyGrayscale(c) {
  try {
    if (typeof c?.filter === 'string') c.filter = 'grayscale(1)'
  } catch { /* readonly, throwing getter, or unsupported filter */ }
}

// An old 'live' in a cached frame cannot make someone reachable.
export function resolveSyncState(entity, online) {
  if(entity?.syncState==='offline-authored*')return 'offline-authored*'
  return !online||entity?.syncState==='stale'?'stale':'live'
}

export function formatReducedMotionIndicator(indicator) {
  if (!indicator || typeof indicator !== 'object') return ''
  if (indicator.label === 'heavy_intoxication') return 'Steady view · heavy sway'
  if (indicator.label === 'tipsy') return 'Steady view · tipsy sway'
  if (indicator.label === 'mild') return 'Steady view · mild sway'
  if (Number.isFinite(indicator.level) && indicator.level > 0) return 'Steady view · mild sway'
  return ''
}

export function makeChatEntry({id,name,text,seq,proof,timingKey,channel},at=Date.now()) {
  return channel?{id,name,text,seq,proof,timingKey,channel,at}:{id,name,text,seq,proof,timingKey,at}
}

export function formatRoomDeniedMessage(reason='',scope='guest') {
  const detail=typeof reason==='string'&&Object.hasOwn(ROOM_REFUSAL_LABELS,reason)?ROOM_REFUSAL_LABELS[reason]:''
  if(detail)return detail
  return scope==='guest'
    ?'Sign in to Launchpad and reopen your original room link.'
    :'Check your connection and ask the owner for access or a current invitation.'
}

function skinOverridesFromTheme(module,themeId){
  const preset=module?.THEME_PRESETS?.[themeId]
  if(!preset)return null
  const active=module.getActiveTheme?.()?.themeId===themeId?module.getActiveTheme():preset
  const sfxMap={poolHit:'pool',chessMove:'chess',drink:'glass'}
  const sfxOverrides={}
  for(const [k,v] of Object.entries(active.sfxOverrides??{}))sfxOverrides[sfxMap[k]??k]=v
  const audioStems={}
  for(const [k,v] of Object.entries(active.audioStems??{})){
    audioStems[k]={...v,tempoBpm:Number.isFinite(v.tempoBpm)?Math.max(50,Math.min(180,Math.round(v.tempoBpm))):112}
  }
  return {
    tilesheetOverrides:active.tilesheetOverrides??{},
    spriteOverrides:active.spriteOverrides??{},
    audioStems,
    sfxOverrides,
    itemNames:active.itemNames??{},
    skyboxTint:active.skyboxTint??{},
    uiChrome:active.uiChrome??{},
  }
}

export function hydrateSkinMarks({api,module,explicitSkinApplied=false}) {
  api.marks=module
  if(!explicitSkinApplied){
    const latest=skin(api)
    module.setActiveTheme?.(latest.themeId??'default')
    api.skin=skin(api)
  }else{
    const id=api.skin?.id
    const themeId=api.skin?.themeId??(id==='frost'?'winter_festival':id==='parade'?'spring_parade':'default')
    module.setActiveTheme?.(themeId)
    const overrides=skinOverridesFromTheme(module,themeId)
    if(api.skin&&overrides){
      const existing=api.skin.overrides&&typeof api.skin.overrides==='object'&&!Array.isArray(api.skin.overrides)?api.skin.overrides:{}
      api.skin={...api.skin,themeId,overrides:{...overrides,...existing}}
    }
  }
  return module.chrome(api.skin.themeId??api.skin.id)
}

export function applySkinState({api,next,hotel,baseLabels,atmo,marks,wraps,wake}) {
  if(!next||typeof next!=='object'||Array.isArray(next))return {applied:false,chrome:undefined}
  api.skin={...next,overrides:next.overrides??{}}
  api.palette=api.skin.palette
  hotel?.setPalette?.(api.palette)
  if(hotel)for(const o of hotel.objects){
    if(baseLabels&&!baseLabels.has(o)&&o.label!==undefined)baseLabels.set(o,o.label)
    o.label=api.skin.labels?.[o.kind]??baseLabels?.get(o)??o.label??''
  }
  atmo?.setSkin?.(api.skin)
  let nextChrome
  if(marks){
    marks.setActiveTheme?.(api.skin.themeId??'default')
    nextChrome=marks.chrome(api.skin.themeId??api.skin.id)
  }
  wraps?.clear?.()
  wake?.()
  return {applied:true,chrome:nextChrome}
}

export function resolvePlayerIdentity({
  scope='guest', actor=null, savedName=null, savedNameEdited=false, savedColor=null,
  defaultName='Visitor', defaultColor='#85daca', defaultAvatar='',
}={}) {
  const actorAlias=typeof actor?.alias==='string'&&actor.alias.trim()?actor.alias.trim():''
  const signedIn=scope!=='guest'&&Boolean(actorAlias)
  const validSaved=typeof savedName==='string'&&savedName.trim()?savedName.trim():''
  const name=signedIn
    ?(savedNameEdited===true&&validSaved?validSaved:actorAlias)
    :(validSaved||actorAlias||defaultName)
  const avatar=(signedIn&&typeof actor?.avatar==='string'&&actor.avatar)?actor.avatar:(actor?.avatar||defaultAvatar)
  const color=typeof savedColor==='string'&&savedColor?savedColor:defaultColor
  return { name, avatar, color }
}

export function shouldDrawWarehouse(player) {
  const px=Number.isFinite(player?.x)?player.x:0
  const py=Number.isFinite(player?.y)?player.y:Infinity
  return py<220||(px>=BACKROOM_MIN_X&&px<=72&&py<780)
}

export function seatActivity(seat) {
  if(seat?.activity==='chess')return {kind:'chess',label:'Chess'}
  if(seat?.activity==='crt')return {kind:'crt',label:'Computer'}
  return null
}

export function trimChessHistory(value,maxBytes=7500) {
  if(!value||typeof value!=='object'||Array.isArray(value)||!Array.isArray(value.history))return value
  const enc=new TextEncoder()
  const byteLen=v=>enc.encode(JSON.stringify(v)).length
  if(byteLen(value)<=maxBytes)return value
  let history=value.history.slice()
  while(history.length>0&&byteLen({...value,history})>maxBytes){
    const drop=Math.max(1,Math.ceil(history.length*0.25))
    history=history.slice(Math.min(drop,history.length))
  }
  return {...value,history}
}

export function computeOffscreenIndicator(speaker,camX,camY,viewW,viewH,margin=26) {
  if(!speaker||!Number.isFinite(speaker.x)||!Number.isFinite(speaker.y))return null
  if(!Number.isFinite(camX)||!Number.isFinite(camY)||!Number.isFinite(viewW)||!Number.isFinite(viewH)||viewW<=0||viewH<=0)return null
  const dx=speaker.x-camX, dy=speaker.y-camY
  const hw=viewW/2, hh=viewH/2
  if(Math.abs(dx)<=hw+14&&Math.abs(dy)<=hh+14)return null
  const safeMargin=Math.min(margin,hw*0.45,hh*0.45)
  const boundX=Math.max(1,hw-safeMargin), boundY=Math.max(1,hh-safeMargin)
  const scale=Math.max(Math.abs(dx)/boundX,Math.abs(dy)/boundY,1e-6)
  const sx=dx/scale, sy=dy/scale
  const side=Math.abs(dx)/boundX>=Math.abs(dy)/boundY?(dx>0?'right':'left'):(dy>0?'bottom':'top')
  return { x:camX+sx, y:camY+sy, angle:Math.atan2(dy,dx), side }
}

// Reconcile the HTML <link rel="preload" href="/try/store/api"> against automatic
// device sign-in. On a fresh visit the preload runs before openDeviceSession()
// mints __Host-launchpad, so reusing it leaves scope='guest' while the WebSocket
// upgrade authenticates as u-*, causing 4002 Account changed.
// Chrome answers a matching fetch() from the preload even with cache:'no-store',
// so a read that must see the new session needs a URL the preload cannot match.
export async function fetchBootStore({
  fetchFn=fetch,
  openSession=null,
  canAutoSignIn=false,
  timeoutMs=3000,
}={}) {
  const signal=()=>AbortSignal.timeout(timeoutMs)
  const readStore=async(noStore)=>{
    const opts=noStore?{cache:'no-store',credentials:'same-origin',signal:signal()}:{signal:signal()}
    const res=await fetchFn(noStore?'/try/store/api?session=fresh':'/try/store/api',opts)
    return res&&typeof res.json==='function'?await res.json():null
  }
  let sessionOpened=false
  if(canAutoSignIn&&typeof openSession==='function'){
    sessionOpened=Boolean(await openSession().catch(()=>false))
  }
  if(sessionOpened){
    return await readStore(true).catch(()=>null)
  }
  const store=await readStore(false).catch(()=>null)
  // Guard against cross-tab races where another tab finished openDeviceSession()
  // between this tab's HTML preload and openSession() checking profile.id.
  if(canAutoSignIn&&hotelScope(store?.actor)==='guest'){
    try{
      const res=await fetchFn('/try/player/profile',{
        mode:'same-origin',credentials:'same-origin',redirect:'error',cache:'no-store',signal:signal(),
      })
      const profile=res?.ok?await res.json():null
      if(account(profile?.id)){
        const fresh=await readStore(true).catch(()=>null)
        if(fresh&&hotelScope(fresh.actor)===profile.id)return fresh
        return {...(store&&typeof store==='object'?store:{}),actor:{id:profile.id,guest:false}}
      }
    }catch{ /* Offline or transient error: keep existing store/guest fallback. */ }
  }
  return store
}

function collectWarehouseProps(tubeObj,camX,camY,viewW,viewH) {
  if(!tubeObj||typeof tubeObj.objects!=='function')return {floor:[],props:[]}
  const left=Math.max(-WAREHOUSE_HALF_W,camX-viewW/2-320), right=camX+viewW/2+320
  const top=camY-viewH/2-180, bottom=Math.min(220,camY+viewH/2+420)
  if(bottom<top||right<left)return {floor:[],props:[]}
  const seen=new Set(), floor=[], props=[]
  const step=280
  for(let gx=left;gx<=right+step;gx+=step){
    for(let gy=top;gy<=bottom+step;gy+=step){
      const list=tubeObj.objects(Math.min(gx,right),Math.min(gy,bottom))
      if(!Array.isArray(list))continue
      for(const o of list){
        if(!o)continue
        const key=o.kind==='cabinet'&&o.game?.id?'cabinet:'+o.game.id+':'+o.x+':'+o.y:o.kind+':'+o.x+':'+o.y
        if(seen.has(key))continue
        seen.add(key)
        if(Math.abs(camX-o.x)<viewW/2+(o.w||0)/2+320&&o.y-camY<viewH/2+420&&camY-o.y<viewH/2+185){
          if(o.kind==='iris')floor.push(o)
          else props.push(o)
        }
      }
    }
  }
  return {floor,props}
}

const GOTO_ID_PATTERN = /^[a-z0-9][a-z0-9_-]{0,63}$/
const GOTO_RESERVED_IDS = new Set(['__proto__','constructor','prototype','super'])
const SECRET_ROOM_RE = /^(?:backroom|den|office|secret|locked|private|service|void)$/i

export function visibleWaypoint(target,player) {
  return Boolean(target && (target.zone!=='warehouse' || player.y<220))
}

export function parseGotoTarget(search) {
  if (typeof search !== 'string' && !(search instanceof URLSearchParams)) return null
  const params = search instanceof URLSearchParams ? search : new URLSearchParams(search)
  const raw = params.get('goto')
  if (typeof raw !== 'string') return null
  const id = raw.trim().toLowerCase()
  if (!id || !GOTO_ID_PATTERN.test(id) || GOTO_RESERVED_IDS.has(id)) return null
  return id
}

function isPublicArcadeCabinet(o) {
  if (!o || o.kind !== 'cabinet' || !o.game || typeof o.game.id !== 'string') return false
  if (o.secret || o.hidden || o.locked || o.restricted) return false
  if (o.game.secret || o.game.hidden || o.game.locked || o.game.restricted) return false
  if (typeof o.room === 'string' && SECRET_ROOM_RE.test(o.room.trim())) return false
  if (Number.isFinite(o.x) && Number.isFinite(o.y)) {
    // Exclude Backroom, Den, and Locked Office footprints.
    if (o.x >= -72 && o.x < 840 && o.y >= 220 && o.y < 1840) return false
    if (o.x >= 840 && o.x <= 3072 && o.y >= 220 && o.y < 1300) return false
  }
  return true
}

const NON_CABINET_WAREHOUSE_KINDS = new Set([
  'shelf', 'crate', 'tube', 'iris', 'terminal', 'drop', 'locked', 'door', 'chair', 'table', 'wall', 'prop', 'box',
])

function lookupPersistedPlacement(placements, gameId) {
  if (!placements || !gameId) return null
  if (placements instanceof Map) return placements.get(gameId) ?? null
  if (Array.isArray(placements)) {
    for (const pl of placements) {
      if (pl && typeof pl.id === 'string' && pl.id.trim().toLowerCase() === gameId) return pl
    }
    return null
  }
  if (typeof placements === 'object') {
    if (placements[gameId]) return placements[gameId]
    for (const [k, v] of Object.entries(placements)) {
      if (k.trim().toLowerCase() === gameId) return v
    }
  }
  return null
}

export function locateCabinetByGameId(gameId, hotelObjects = [], warehouseCatalog = [], placements = null) {
  const id = typeof gameId === 'string' ? gameId.trim().toLowerCase() : ''
  if (!id || !GOTO_ID_PATTERN.test(id) || GOTO_RESERVED_IDS.has(id)) return null
  if (Array.isArray(hotelObjects)) {
    for (const o of hotelObjects) {
      if (!isPublicArcadeCabinet(o)) continue
      if (o.game.id.trim().toLowerCase() !== id) continue
      const title = String(o.game.title || o.label || o.game.id)
      return {
        zone: 'arcade',
        x: Number.isFinite(o.x) ? o.x : 0,
        y: Number.isFinite(o.y) ? o.y : 0,
        title,
        gameId: o.game.id,
        slot: Number.isInteger(o.slot) ? o.slot : null,
        object: o,
        hint: `Cabinet: ${title} · Arcade`,
      }
    }
  }
  if (Array.isArray(warehouseCatalog)) {
    for (let i = 0; i < warehouseCatalog.length; i++) {
      const entry = warehouseCatalog[i]
      if (!entry || typeof entry !== 'object') continue
      if (entry.secret || entry.hidden || entry.locked || entry.restricted) continue
      if (typeof entry.kind === 'string' && NON_CABINET_WAREHOUSE_KINDS.has(entry.kind.trim().toLowerCase())) continue
      if (typeof entry.room === 'string' && SECRET_ROOM_RE.test(entry.room.trim())) continue
      const gameObj = entry.game && typeof entry.game === 'object' ? entry.game : entry
      if (gameObj.secret || gameObj.hidden || gameObj.locked || gameObj.restricted) continue
      const rawId = typeof gameObj.id === 'string' ? gameObj.id.trim() : ''
      if (!rawId || rawId.toLowerCase() !== id) continue
      const placement =
        entry.cabinetPlacement ||
        entry.placement ||
        gameObj.cabinetPlacement ||
        gameObj.placement ||
        lookupPersistedPlacement(placements, id)
      const hasPlacementWorldPos =
        placement &&
        typeof placement === 'object' &&
        Number.isFinite(placement.worldPos?.x) &&
        Number.isFinite(placement.worldPos?.y)
      const hasPlacementSlot =
        placement &&
        typeof placement === 'object' &&
        Number.isFinite(placement.slot?.x) &&
        Number.isFinite(placement.slot?.y)
      const hasStation = Number.isFinite(entry.station?.x) && Number.isFinite(entry.station?.y)
      let station
      let slot
      let x = NaN
      let y = NaN
      if (hasPlacementWorldPos) {
        x = placement.worldPos.x
        y = placement.worldPos.y
        station = worldToStation(x, y)
        slot = Number.isInteger(placement.slot?.slotIndex)
          ? placement.slot.slotIndex
          : (Number.isInteger(entry.slot) ? entry.slot : (i % 24))
      } else if (hasPlacementSlot) {
        station = { x: placement.slot.x, y: placement.slot.y }
        slot = Number.isInteger(placement.slot.slotIndex)
          ? placement.slot.slotIndex
          : (Number.isInteger(entry.slot) ? entry.slot : (i % 24))
        const layout = layoutForStation(station)
        const [dx, dy] = layout[slot] || [0, 0]
        const offX = Number.isFinite(placement.slotOffset?.dx) ? placement.slotOffset.dx : 0
        const offY = Number.isFinite(placement.slotOffset?.dy) ? placement.slotOffset.dy : 0
        x = station.x * WAREHOUSE_W + dx + offX
        y = -station.y * WAREHOUSE_H + dy + offY
      } else {
        station = hasStation ? { x: entry.station.x, y: entry.station.y } : warehouseDirectory(i)
        slot = Number.isInteger(entry.slot) ? entry.slot : (i % 24)
        x = Number.isFinite(entry.x) ? entry.x : NaN
        y = Number.isFinite(entry.y) ? entry.y : NaN
        if (!Number.isFinite(x) || !Number.isFinite(y)) {
          const layout = layoutForStation(station)
          const [dx, dy] = layout[slot] || [0, 0]
          x = station.x * WAREHOUSE_W + dx
          y = -station.y * WAREHOUSE_H + dy
        }
      }
      if (!warehouseAddress(String(station.x), String(station.y))) continue
      const title = String(gameObj.title || entry.label || rawId)
      return {
        zone: 'warehouse',
        x,
        y,
        station,
        title,
        gameId: rawId,
        slot,
        object: hasStation && entry.kind === 'cabinet' ? entry : null,
        hint: `Warehouse ${station.x}.${station.y}`,
      }
    }
  }
  return null
}

// A private top-level host supplies this library in memory. Never load
// an offline identity or capability from the room catalog or URL.
let offlineLibrary,closeOffline
export function attachOfflineSuper(library) {
  if(window!==top||!document.body.hasAttribute('data-private-offline')||
    offlineLibrary||!(library.signal instanceof AbortSignal)||library.signal.aborted)
    throw Error('private-super-required')
  offlineLibrary=library
  const detach=()=>{
    if(offlineLibrary!==library)return
    offlineLibrary=undefined
    closeOffline?.()
    closeOffline=undefined
  }
  library.signal.addEventListener('abort',detach,{once:true})
  return detach
}

const HAS_DOM = typeof document !== 'undefined' && typeof window !== 'undefined' && Boolean(document.getElementById?.('world'))
if (HAS_DOM) {
  const destination=takeRoom(window)
  const place=destination?.owner
  // A fragment navigation to a different room must replace all world state,
  // even when an invitation is opened in the currently running hotel tab.
  addEventListener('hashchange',()=>{if(destination||/^#(?:place|invite)/.test(location.hash))location.reload()})
  const $=id=>document.getElementById(id), canvas=$('world'), ctx=canvas.getContext?.('2d',{alpha:false})
  const dialog=$('panel'), compose=$('compose'), field=compose.querySelector('input')
  const player={...spawn,face:1,emote:'',jump:0,game:'',view:''}
  let touch,walker,clearTap
  const preferences=options()
  const insets=watchInsets(document)
  const keyOwners=createKeyOwners(), joy={x:0,y:0}, drag={x:0,y:0,tier:null}, bubbles=speech(), chat=[]
  const chatTiming=createChatTimestamps()
  const pendingSubmitQueue=[], bubbleSpeakers=new Set(), offscreenSpeakers=new Map()
  let chatChannel='say', runHoldSec=0, prevPadJump=false, prevPadAction=false
  let padState={x:0,y:0,fast:false,sprint:false,jump:false,action:false}
  let livePoolBalls=null, lastPoolId=null, lastPoolShotKey='', poolAnimator=null
  const SHARED_STATE_KEYS=[
    'arcade','arcadeAlarm','breakroom','den','denAlarm','rails1','gate1w','gate1s','gate1e','rails2','gate2w','gate2s','gate2e',
    'fridge','pool','chess','ball0','ball1','ball2','cards','adminFlags',
    'festival','booth0','booth1','booth2','booth3','booth4','booth5','booth6','booth7','booth8',
    'arcadeLineup','music','tune','rally','lineup',
  ]
  const IDLE_POLL_MS=150
  let submitSeq=0
  let exits=[], scope='guest', till=0, notice='', active, emoteUntil=0, hide=false, atmo, tube, travel, session
  let rafId=0, idleTimer=0, scheduler=null, lastWorkMs=null, lastIdleVisualSig=''
  let identityWatcher=null, identityListeners=[], identityLocked=false
  const motionMedia=globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')
  let mediaReduced=Boolean(motionMedia?.matches)
  const isReduced=()=>Boolean(mediaReduced||(atmo?.prefs?atmo.prefs.gentle:api.stage?.()?.still))
  function setIdentityLocked(locked){
    identityLocked=Boolean(locked)
    if(canvas?.dataset){
      if(identityLocked)canvas.dataset.identityLocked='true'
      else delete canvas.dataset.identityLocked
    }
    if(dialog?.dataset){
      if(identityLocked)dialog.dataset.identityLocked='true'
      else delete dialog.dataset.identityLocked
    }
    const privateTriggers=dialog?.querySelectorAll?.('[data-private-control]')??[]
    for(const el of privateTriggers){
      el.disabled=identityLocked||el.dataset.baseDisabled==='true'
    }
  }
  function markPrivate(el,baseDisabled=false){
    if(!el)return el
    if(el.dataset){
      el.dataset.privateControl='true'
      el.dataset.baseDisabled=String(Boolean(baseDisabled))
    }
    el.disabled=Boolean(baseDisabled||identityLocked)
    return el
  }
  function invalidateSessionState(){
    pendingSubmitQueue.length=0
    chatTiming.flush()
    bubbles.delete?.(player.id)
    bubbleSpeakers.clear()
    offscreenSpeakers.clear()
    chat.length=0
    concealPrivate()
    api.contacts?.lock?.()
  }
  function disposeIdentityWatcher(){
    api.results?.stop()
    for(const [target,type,fn] of identityListeners.splice(0)){
      target?.removeEventListener?.(type,fn)
    }
    identityWatcher?.dispose?.()
    identityWatcher=null
  }
  function attachIdentityWatcher(){
    disposeIdentityWatcher()
    const probe=async()=>{
      if(typeof navigator!=='undefined'&&navigator.onLine===false)
        return {ok:false,transient:true,status:0,reason:'offline'}
      const res=await fetch('/try/player/profile',{mode:'same-origin',credentials:'same-origin',
        redirect:'error',cache:'no-store',signal:AbortSignal.timeout(5000)})
      if(!res.ok)return {ok:false,transient:true,status:res.status}
      const data=await res.json()
      if(!data||!Object.hasOwn(data,'id'))return {ok:false,transient:true,status:200,reason:'malformed'}
      if(data.id===null)return 'guest'
      if(account(data.id))return data.id
      return {ok:false,transient:true,status:200,reason:'invalid-id'}
    }
    identityWatcher=createIdentityWatcher({
      initialScope:scope,
      probe,
      minIntervalMs:5000,
      onStateChange:st=>{
        if(roomClosed)return
        if(scope==='guest'&&st.status==='transient')return
        setIdentityLocked(st.privateControlsLocked)
        if(!st.privateControlsLocked)void api.results?.sync()
      },
      onTransientError:()=>{
        if(roomClosed||scope==='guest')return
        setIdentityLocked(true)
      },
      onScopeChange:({to})=>{
        if(roomClosed)return
        scope=to
        setIdentityLocked(true)
        invalidateSessionState()
        accountChanged()
        disposeIdentityWatcher()
      },
    })
    const onVisibility=()=>{if(!document.hidden&&!roomClosed)void identityWatcher?.check('visibility')}
    const onFocus=()=>{if(!roomClosed)void identityWatcher?.check('focus')}
    const onOnline=()=>{if(!roomClosed)void identityWatcher?.check('online')}
    const onStorage=e=>{if(!roomClosed&&e&&'key' in e)void identityWatcher?.notifyStorage(e.key)}
    const listen=(target,type,fn)=>{target?.addEventListener?.(type,fn);identityListeners.push([target,type,fn])}
    listen(document,'visibilitychange',onVisibility)
    listen(window,'focus',onFocus)
    listen(window,'online',onOnline)
    listen(window,'storage',onStorage)
    return identityWatcher
  }
  function local(k,fallback){try{return JSON.parse(localStorage.getItem(storageKey(scope,place,k)))??fallback}catch{return fallback}}
  function save(k,v){
    if(identityLocked&&scope!=='guest'){
      if(roomClosed||k!=='room.v1')return false
      v=movementOnly(local(k,null),v)
      if(!v)return false
    }
    try{localStorage.setItem(storageKey(scope,place,k),JSON.stringify(v))}
    catch{say('Device storage full');return false}
  }
  function clearIdlePoll(){if(idleTimer){clearTimeout(idleTimer);idleTimer=0}}
  function scheduleIdlePoll(){
    if(!idleTimer&&!rafId&&!roomClosed&&!document.hidden&&scheduler){
      idleTimer=setTimeout(()=>{
        idleTimer=0
        if(!roomClosed&&!document.hidden)frame(performance.now())
      },IDLE_POLL_MS)
    }
  }
  function scheduleFrame(){
    if(!rafId&&!roomClosed&&!document.hidden&&scheduler){
      clearIdlePoll()
      rafId=requestAnimationFrame(frame)
    }
  }
  function wake(){
    clearIdlePoll()
    scheduler?.markDirty()
    scheduleFrame()
  }
  function applyShortcuts(){
    arrangeShortcuts(document,preferences)
    const padToggle=$('pad-toggle')
    if(padToggle){
      const mode=['on','off'].includes(preferences.showPad)?preferences.showPad:'auto'
      const label=mode==='on'?'Movement pad: On':mode==='off'?'Movement pad: Off':'Movement pad: Auto'
      padToggle.dataset.pad=mode
      padToggle.setAttribute('aria-pressed',String(mode==='on'))
      padToggle.setAttribute('aria-label',label)
      padToggle.title=label
    }
  }
  function showSettings(){
    settings(api,preferences,next=>{
      Object.assign(preferences,next)
      save('controls',preferences)
      log('settings',{...preferences})
      touch.configure(preferences)
      applyShortcuts()
      api.layout.apply()
      walker.cancel();wake()
    })
    const prefsRoot=$('content')?.querySelector('.control-prefs')||$('content')
    if(prefsRoot){
      const heading=document.createElement('h3')
      heading.textContent='Notices'
      const label=document.createElement('label')
      label.className='notice-pref-toggle'
      label.setAttribute('data-first-load-notice-toggle','')
      const cb=document.createElement('input')
      cb.type='checkbox'
      cb.id='pref-hide-first-load-notice'
      cb.checked=isFirstLoadNoticeHidden()
      cb.onchange=()=>{
        setFirstLoadNoticeHidden(cb.checked)
        log('settings',{key:'hideFirstLoadNotice',value:cb.checked})
      }
      label.append(cb,document.createTextNode(' Hide first-load copyright & license notices'))
      const secHeading=document.createElement('h3')
      secHeading.textContent='Permissions'
      const dtLabel=document.createElement('label')
      dtLabel.className='notice-pref-toggle'
      dtLabel.setAttribute('data-direct-terminal-toggle','')
      const dtCb=document.createElement('input')
      dtCb.type='checkbox'
      dtCb.id='pref-direct-terminal'
      const readDirectOptIn=()=>{
        try{
          const raw=localStorage?.getItem?.('id.terminal.direct-optin.v1')
          if(raw==='1')return true
          if(raw==='0')return false
        }catch{}
        return Boolean(preferences.directTerminal)
      }
      dtCb.checked=readDirectOptIn()
      dtCb.onchange=()=>{
        if(dtCb.checked){
          const ok=typeof globalThis.confirm==='function'
            ?globalThis.confirm('Allow cabinets to request Direct Terminal access (chat, forums, notifications, settings, graph)? Each request still exits fullscreen and asks for your approval.')
            :false
          if(!ok){
            dtCb.checked=false
            return
          }
        }
        preferences.directTerminal=dtCb.checked
        save('controls',preferences)
        try{localStorage?.setItem?.('id.terminal.direct-optin.v1',dtCb.checked?'1':'0')}catch{}
        log('settings',{key:'directTerminal',value:dtCb.checked})
      }
      dtLabel.append(dtCb,document.createTextNode(' Allow apps to ask for Direct Terminal access (requires system prompt approval)'))
      const actionBar=prefsRoot.lastElementChild
      if(actionBar&&actionBar.tagName==='DIV'){
        prefsRoot.insertBefore(heading,actionBar)
        prefsRoot.insertBefore(label,actionBar)
        prefsRoot.insertBefore(secHeading,actionBar)
        prefsRoot.insertBefore(dtLabel,actionBar)
      }else{
        prefsRoot.append(heading,label,secHeading,dtLabel)
      }
    }
  }
  function say(text){notice=text;till=performance.now()+2700;wake()}
  function release(){
    drag.x=0;drag.y=0;drag.tier=null;runHoldSec=0
    touch?.release();clearTap?.();walker?.cancel()
    const cleared=keyOwners.clear()
    for(const k of cleared)log('input',{key:k,phase:'up'})
  }
  function clean(){for(const fn of exits.splice(0))fn();$('content').replaceChildren();release()}
  const {close}=bindDialogClose({dialog,canvas,compose,clean,wake,isRoomClosed:()=>roomClosed})
  function panel(title){
    clean();compose.hidden=true;$('title').textContent=title
    if(!dialog.open)dialog.showModal()
    $('panel').scrollTop=0
    wake()
    return $('content')
  }
  dialog.oncancel=e=>{e.preventDefault();handleSuperBack()}
  $('exit').onclick=close
  let dismissCompose=()=>{compose.hidden=true;field.value='';canvas.focus();wake()}
  function emitSyncState(state,{pending=0,bytes,label}={}){
    try{
      const detail={state,pending}
      if(Number.isFinite(bytes))detail.bytes=bytes
      if(label)detail.label=label
      window.dispatchEvent(new CustomEvent('id-sync-state',{detail}))
    }catch{}
  }
  const handleSuperBack=createSuperBackHandler({
    documentRef:document,
    dialog,
    compose,
    exitBtn:$('exit'),
    closeDialog:close,
    dismissCompose:()=>dismissCompose(),
    isRoomClosed:()=>roomClosed,
    isIdentityLocked:()=>identityLocked,
  })
  window.idSuperHandleBack=handleSuperBack
  function add(root,tag,text){const e=document.createElement(tag);e.textContent=text;root.append(e);return e}
  function button(root,label,fn){const e=add(root,'button',label);e.onclick=fn;return e}
  function link(root,label,url){const a=add(root,'a',label);a.href=url;return a}
  function formatSpoken(speaker,channel,text){
    const who=api.contacts.label(speaker)
    if(channel==='whisper')return who+' whispers: '+text
    if(channel==='yell')return who+' yells: '+text
    if(channel==='global')return who+' [Global] · '+text
    if(channel==='room')return who+' [Room] · '+text
    if(channel==='cabinet')return who+' [Cabinet] · '+text
    return who+' · '+text
  }
  function message(p,rawText,seq,proof,explicitChannel=''){
    if(!p||local('mute.'+p.id,false))return
    const parsed=parseChatChannel(rawText,explicitChannel)
    const {channel,text}=parsed
    if(!text)return
    if(p.id!==player.id&&!canHearMessage(p,player,channel,{room:api.room}))return
    const now=performance.now()
    if(CHAT_CHANNELS[channel]?.bubble!==false){
      bubbles.push(p.id,text,now)
      bubbleSpeakers.add(p.id)
      if(channel==='say'||channel==='yell'){
        offscreenSpeakers.set(p.id,{id:p.id,name:api.contacts.label(p,true),text,channel,x:p.x,y:p.y,until:now+6500})
      }
    }
    const pendingItem=p.id===player.id?matchPendingSubmit(pendingSubmitQueue,rawText,now):null
    const pendingKey=pendingItem?.key??null
    const key=seq!=null?'seq:'+seq:(pendingKey??('msg:'+(++submitSeq)))
    if(pendingItem&&key!==pendingKey)chatTiming.markSubmit(key,pendingItem.submitTs)
    chatTiming.markEcho(key,now)
    $('spoken').textContent=formatSpoken(p,channel,text)
    chat.push(makeChatEntry({id:p.id,name:p.name,text,seq,proof,timingKey:key,channel:parsed.explicit?channel:undefined}));if(chat.length>40)chat.shift()
    const summary=chatTiming.summary()
    if(summary)canvas.dataset.chatTiming=JSON.stringify(summary)
    wake()
  }
  function clearSpeaker(id){
    bubbles.delete(id)
    bubbleSpeakers.delete(id)
    offscreenSpeakers.delete(id)
    if(chat.at(-1)?.id===id)$('spoken').textContent=''
    wake()
  }
  function recover(fn){
    tube?.cancel()
    const b=$('recover');b.hidden=false
    b.onclick=()=>{
      const root=panel('Reconnect')
      add(root,'p','The server could not verify your path. Your position may return to your last online stop. Local changes to shared objects will be replaced.')
      const status=add(root,'p','')
      status.setAttribute('role','status')
      button(root,'Return online',()=>{
        if(!fn()){
          status.textContent='No connection yet. Try again when the hotel reconnects.'
          return
        }
        b.hidden=true
        close()
      })
      button(root,'Stay offline',close)
    }
    wake()
  }
  function concealPrivate(){
    compose.hidden=true
    field.value=''
    $('spoken').textContent=''
    if(dialog.open)close()
  }
  function accountChanged(){
    setIdentityLocked(true)
    disposeIdentityWatcher()
    if(place){roomClosed=true;canvas.hidden=true;session?.stop()}
    invalidateSessionState()
    const root=panel('Account changed')
    $('exit').hidden=true
    dialog.oncancel=e=>e.preventDefault()
    add(root,'p','Reload Super to join with your current Launchpad profile.')
    button(root,'Reload Super',()=>location.reload())
  }
  let roomClosed=false
  const baseLabels=new WeakMap()
  function roomDenied(reason=''){
    roomClosed=true
    disposeIdentityWatcher()
    concealPrivate()
    session?.stop()
    canvas.hidden=true
    $('exit').hidden=true
    $('status').textContent='Disconnected'
    dialog.oncancel=e=>e.preventDefault()
    roomGate(api,'Room unavailable',formatRoomDeniedMessage(reason,scope))
    if(scope==='guest')link($('content'),'Open Launchpad','/try/store/')
  }
  let explicitSkinApplied=false
  function applySkin(next=skin(api)){
    const result=applySkinState({api,next,hotel,baseLabels,atmo,marks,wraps,wake})
    if(result.applied){
      explicitSkinApplied=true
      if(marks)chrome=result.chrome
    }
  }
  const graphRecorder=createGraphRecorder({
    canPublish:()=>Boolean(api.online?.()&&account(scope)&&!identityLocked),
  })
  const api={place,roomDenied,handleBack:handleSuperBack,owner:()=>scope,frameTime:()=>previous||performance.now(),applySkin,player,panel,close,onClose:fn=>exits.push(fn),say,save,local,message,clearSpeaker,chatBlocked:seq=>{const wasLast=chat.at(-1)?.seq===seq;const i=chat.findIndex(s=>s.seq===seq);if(i>=0)chat.splice(i,1);if(wasLast)$('spoken').textContent=''},recover,launch,concealPrivate,accountChanged,
    seat:()=>travel?.seat?.()??player.seat??null,
    seatFacing:()=>travel?.seat?.()?.facing??player.seat?.facing??null,
    recordGraph:entry=>{
      log('fixture',{key:entry?.fixture??'chess',action:entry?.kind,mode:entry?.mode})
      graphRecorder.record(entry,{actor:typeof player?.id==='string'?player.id:null})
    },
    onRoomEmptyReload:room=>{say(room+' reset complete');if(room==='Arcade')refreshArcade?.();wake()},
    onTeleport:()=>{walker?.cancel?.();tube?.abort?.();travel?.stand?.();travel?.resetMotion?.();const rec=$('recover');if(rec)rec.hidden=true;cam=null;say('Teleported');wake()},
    onAdminChange:info=>{const el=$('admin');if(el)el.hidden=!info?.member},
    readArcadeLayout:()=>liveArcadeLayout,
    onCabinetSync:list=>{
      if(!Array.isArray(list))return
      livePlacements.clear()
      for(const pl of list)if(pl&&typeof pl.id==='string')livePlacements.set(pl.id,pl)
      api.cabinetPlacements=list
      tube?.setPlacements?.(list)
      wake()
    },
    onCabinetUpdate:m=>{
      const pl=m?.placement
      if(pl&&typeof pl.id==='string'){
        livePlacements.set(pl.id,pl)
        api.cabinetPlacements=[...livePlacements.values()]
        tube?.setPlacements?.(api.cabinetPlacements)
      }
      if(typeof m?.clearedCarry==='string'){
        carriedByActor.delete(m.clearedCarry)
        if(m.clearedCarry===player.id)localCarried=null
        tube?.setCarried?.(carriedByActor)
      }
      wake()
    },
    onCabinetCarry:m=>{
      if(!m||typeof m.actor!=='string')return
      if(typeof m.cabinetId==='string'&&m.cabinetId){
        carriedByActor.set(m.actor,m.cabinetId)
      }else{
        carriedByActor.delete(m.actor)
        if(m.actor===player.id)localCarried=null
      }
      tube?.setCarried?.(carriedByActor)
      wake()
    },
    onCarriedSync:list=>{
      carriedByActor.clear()
      if(Array.isArray(list)){
        for(const entry of list){
          if(entry&&typeof entry.actor==='string'&&typeof entry.cabinetId==='string'){
            carriedByActor.set(entry.actor,entry.cabinetId)
          }
        }
      }
      tube?.setCarried?.(carriedByActor)
      wake()
    },
    onArcadeLayout:slots=>{
      liveArcadeLayout=Array.isArray(slots)?slots:null
      api.arcadeLayout=liveArcadeLayout
      refreshArcade?.()
      wake()
    },
    sound:name=>atmo?.sound(name),duckAmbience:ducked=>atmo?.setDucked?.(Boolean(ducked)),night:()=>atmo?.night()??false,stage:()=>atmo?.stage?.(),log:(...args)=>session?.log(...args),
    get boardSource(){return resolveBoardSource(api.currentGame?.id)}}
  const livePlacements=new Map()
  const carriedByActor=new Map()
  let localCarried=null
  let liveArcadeLayout=null
  function nearestWarehouseCabinet(){
    if(player.y>=220||!tube)return null
    const list=tube.objects(player.x,player.y).filter(o=>o?.kind==='cabinet'&&o.game?.id)
    if(!list.length)return null
    let best=null,bestD=110
    for(const o of list){
      const d=Math.hypot(o.x-player.x,o.y-player.y)
      if(d<bestD){best=o;bestD=d}
    }
    return best
  }
  async function adminPickupNearest(){
    if(!api.admin?.isAdmin?.()||player.y>=220||localCarried)return false
    const cab=nearestWarehouseCabinet()
    if(!cab?.game?.id){say('Stand next to a Warehouse cabinet to pick it up.');return false}
    const res=await api.admin.request({op:'cabinet-pickup',cabinetId:cab.game.id})
    if(res?.error){say(res.error);return false}
    localCarried=cab
    carriedByActor.set(player.id,cab.game.id)
    tube?.setCarried?.(carriedByActor)
    say('Carrying '+(cab.game.title||cab.game.id)+' · Press G to drop')
    wake()
    return true
  }
  async function adminDropCarried(){
    if(!api.admin?.isAdmin?.()||!localCarried||player.y>=220)return false
    const cid=localCarried.game?.id
    const res=await api.admin.request({op:'cabinet-drop',cabinetId:cid,x:Math.round(player.x),y:Math.round(player.y)})
    if(res?.error){say(res.error);return false}
    localCarried=null
    carriedByActor.delete(player.id)
    if(res?.placement){
      livePlacements.set(res.placement.id,res.placement)
      api.cabinetPlacements=[...livePlacements.values()]
      tube?.setPlacements?.(api.cabinetPlacements)
    }
    tube?.setCarried?.(carriedByActor)
    say('Dropped '+cid+' at ('+Math.round(player.x)+', '+Math.round(player.y)+') · original slot kept until Sync Registration')
    wake()
    return true
  }
  async function adminCancelCarry(){
    if(!api.admin?.isAdmin?.())return false
    localCarried=null
    carriedByActor.delete(player.id)
    tube?.setCarried?.(carriedByActor)
    await api.admin.request({op:'cabinet-cancel-carry'}).catch(()=>{})
    say('Carry cancelled')
    wake()
    return true
  }
  async function adminSyncNearest(){
    if(!api.admin?.isAdmin?.()||player.y>=220)return false
    const cab=nearestWarehouseCabinet()
    if(!cab?.game?.id){say('Stand next to a Warehouse cabinet to sync registration.');return false}
    const res=await api.admin.request({op:'cabinet-sync-registration',cabinetId:cab.game.id})
    if(res?.error){say(res.error);return false}
    const s=res?.placement?.slot
    say(s?`Synced ${cab.game.id} to (${s.x}, ${s.y}) slot #${s.slotIndex}`:`Synced ${cab.game.id}`)
    wake()
    return true
  }
  api.adminWarehouse={
    nearestCabinet:nearestWarehouseCabinet,
    pickupNearest:adminPickupNearest,
    dropCarried:adminDropCarried,
    cancelCarry:adminCancelCarry,
    syncNearest:adminSyncNearest,
    getCarried:()=>localCarried,
  }
  function log(...args){api.log(...args)}
  function express(value){
    if(tube.riding()||player.emote==='fall'){close();return}
    const ttl=duration(value)
    travel.stand();player.emote=value;emoteUntil=ttl?performance.now()+ttl:0
    log('input',{action:'gesture',value});close();api.pose();wake()
  }
  function safeNoticeHttpUrl(value){
    if(typeof value!=='string')return null
    const s=value.trim()
    if(!s||/[\u0000-\u001f\u007f\\\s"'<>]/.test(s))return null
    try{
      const parsed=new URL(s)
      if((parsed.protocol!=='https:'&&parsed.protocol!=='http:')||parsed.username||parsed.password)return null
      return s
    }catch{return null}
  }
  function appendGameSourceLinks(parent,game){
    if(!parent||!game)return null
    const sec=document.createElement('section')
    sec.className='cabinet-source-info'
    sec.setAttribute('data-source-license','')
    const h=document.createElement('h3')
    h.textContent=(game.title||game.id||'Cabinet')+' — License & Source'
    sec.appendChild(h)
    const license=game.license||'MIT OR Apache-2.0'
    const author=game.author||'developing.today LLC & contributors'
    const copyright=game.copyright||'Copyright developing.today LLC & contributors to the project.'
    const metaP=document.createElement('p')
    metaP.textContent='License: '+license+' · Author: '+author
    sec.appendChild(metaP)
    const copyP=document.createElement('p')
    copyP.textContent=copyright
    sec.appendChild(copyP)
    const trueUrl=safeNoticeHttpUrl(game.upstreamSourceUrl)||safeNoticeHttpUrl(game.sourceUrl)
    const vendorUrl=safeNoticeHttpUrl(game.vendorUrl)
    if(trueUrl||vendorUrl){
      const links=document.createElement('div')
      links.className='source-links'
      links.setAttribute('data-source-links','')
      if(trueUrl){
        const p=document.createElement('p')
        p.setAttribute('data-link-role','true-source')
        p.appendChild(document.createTextNode('True Source: '))
        const a=document.createElement('a')
        a.href=trueUrl;a.target='_blank';a.rel='noopener noreferrer'
        a.setAttribute('data-notice-link','true-source')
        a.textContent=trueUrl
        p.appendChild(a);links.appendChild(p)
      }
      if(vendorUrl){
        const p=document.createElement('p')
        p.setAttribute('data-link-role','vendor-mirror')
        p.appendChild(document.createTextNode('Vendor Mirror: '))
        const a=document.createElement('a')
        a.href=vendorUrl;a.target='_blank';a.rel='noopener noreferrer'
        a.setAttribute('data-notice-link','vendor-mirror')
        a.textContent=vendorUrl
        p.appendChild(a);links.appendChild(p)
      }
      sec.appendChild(links)
    }
    parent.appendChild(sec)
    return sec
  }
  function mountCabinetNotice(game){
    const handle=showWebNoticeToast({
      container:dialog,
      title:game.title||game.id,
      license:game.license||'MIT OR Apache-2.0',
      licenseUrl:safeNoticeHttpUrl(game.licenseUrl)||undefined,
      author:game.author||'developing.today LLC & contributors',
      copyright:game.copyright||'Copyright developing.today LLC & contributors to the project.',
      sourceUrl:safeNoticeHttpUrl(game.upstreamSourceUrl)||safeNoticeHttpUrl(game.sourceUrl)||undefined,
      vendorUrl:safeNoticeHttpUrl(game.vendorUrl)||undefined,
      autoDismissMs:3500,
    })
    if(handle&&typeof handle.dismiss==='function')api.onClose(handle.dismiss)
  }
  function launch(game,watch=false){
    if(!game)return
    if(activeGoto&&game.id&&String(game.id).toLowerCase()===activeGoto.gameId.toLowerCase())clearGoto()
    api.currentGame=game
    log('launch',{game:game.id,phase:watch?'watch':'play'})
    if(game.id==='lanterns'||game.id==='rally'){
      if(game.id==='lanterns')lanterns(api,game.mirror)
      else rally(api,watch,game.seed)
      cabinetView(api,dialog,null,preferences)
      mountCabinetNotice(game)
      api.onClose(()=>{if(api.currentGame===game)api.currentGame=null})
      return
    }
    if(game.id==='forums'||game.id==='phpbb'){
      openForums(api,{scope:'super',title:'Forums',author:player.name})
      api.onClose(()=>{if(api.currentGame===game)api.currentGame=null})
      return
    }
    const root=panel(game.title+(api.online()?'':' *'))
    const url=game.launch&&cabinetURL(game,location.origin)
    // Keep the full-height frame alone in #content so the bottom controls stay visible.
    const actions=url?dialog.querySelector('header'):root
    const forums=button(actions,game.title+' forums',()=>openForums(api,{scope:game.id,title:game.title+' forums',author:player.name}))
    const chatButton=button(actions,'Cabinet chat',()=>{chatChannel='cabinet';close();$('talk').click()})
    let sourceDrawer=null
    const toggleSourceDrawer=()=>{
      if(sourceDrawer&&sourceDrawer.isConnected){sourceDrawer.remove();sourceDrawer=null;return}
      sourceDrawer=document.createElement('div')
      sourceDrawer.className='cabinet-source-drawer'
      sourceDrawer.setAttribute('role','region')
      sourceDrawer.setAttribute('aria-label','Cabinet source and license')
      sourceDrawer.style.cssText='position:fixed;top:52px;right:16px;z-index:9400;max-width:420px;padding:12px 14px;border-radius:10px;background:rgba(11,20,34,0.96);color:#ecf5ff;border:1px solid rgba(124,247,214,0.35);box-shadow:0 10px 28px rgba(0,0,0,0.45);'
      appendGameSourceLinks(sourceDrawer,game)
      const closeBtn=document.createElement('button')
      closeBtn.type='button';closeBtn.textContent='Close'
      closeBtn.onclick=()=>{sourceDrawer?.remove();sourceDrawer=null}
      sourceDrawer.appendChild(closeBtn)
      dialog.appendChild(sourceDrawer)
    }
    const sourceButton=button(actions,'Source',toggleSourceDrawer)
    const appPageLink=game.id&&typeof document.createElement==='function'?document.createElement('a'):null
    if(appPageLink){
      appPageLink.href='/try/store/?id='+encodeURIComponent(game.id)
      appPageLink.className='cabinet-app-page-link'
      appPageLink.textContent='App page'
      actions.append(appPageLink)
    }
    const externalLink=url&&url.origin!==location.origin?document.createElement('a'):null
    if(externalLink){
      externalLink.href=url.href
      externalLink.target='_blank'
      externalLink.rel='noopener noreferrer'
      externalLink.className='cabinet-external-link'
      externalLink.textContent='Open externally ↗'
      actions.append(externalLink)
    }
    if(url){
      forums.setAttribute('aria-label',forums.textContent)
      forums.textContent='Forums'
      api.onClose(()=>{forums.remove();chatButton.remove();sourceButton.remove();appPageLink?.remove();externalLink?.remove();sourceDrawer?.remove();sourceDrawer=null})
    }
    if(!url){api.currentGame=null;add(root,'p','This machine is unavailable.');return}
    player.game=game.id;api.pose()
    const frame=add(root,'iframe','')
    frame.title=game.title;frame.allow='fullscreen; gamepad'
    if(url.origin!==location.origin){
      frame.sandbox='allow-scripts allow-same-origin allow-forms allow-popups'
      frame.referrerPolicy='no-referrer'
    }
    frame.src=url.href
    cabinetView(api,dialog,frame,preferences)
    mountCabinetNotice(game)
    api.onClose(()=>{if(api.currentGame===game)api.currentGame=null;log('end',{game:game.id});player.game='';player.view='';api.pose()})
  }
  function readRoom(){openRoomText(api,()=>({nearby,active,seated:!!travel.seat(),riding:tube.riding()}))}
  function menu(){
    const root=panel((api.rooms.current()?.name||'Super')+' · '+player.name)
    if(api.admin?.isAdmin?.())button(root,'Admin menu',()=>openAdminMenu(api))
    markPrivate(button(root,'Rooms',()=>rooms(api)))
    const library=offlineLibrary
    if(library&&account(scope)&&library.owner===scope&&!library.signal.aborted){
      markPrivate(button(root,'Offline apps',event=>{
        if(!event.isTrusted||identityLocked||roomClosed||offlineLibrary!==library||
          library.owner!==api.owner()||library.signal.aborted)return
        const content=panel('Offline apps')
        try{
          const close=closeOffline=library.shelf(content)
          api.onClose(()=>{if(closeOffline===close)closeOffline=undefined;close()})
        }catch{add(content,'p','Offline apps unavailable. Check your account.')}
      }))
    }
    button(root,'Random cabinet',()=>{
      const pool=api.objects.filter(o=>o.kind==='cabinet'&&o.game).map(o=>o.game)
      if(!pool.length)return
      const pick=pool[Math.floor(Math.random()*pool.length)]
      close()
      launch(pick)
    })
    api.contacts.protect()
    if(preferences.tapWalk&&player.y>=220&&!api.validating()&&!tube.riding())
      button(root,'Walk to…',()=>{
        const list=panel('Walk to')
        add(list,'p','Use a place or play a game on arrival. Steer to cancel.')
        let section
        for(const entry of destinations(api)){
          if(section!==entry.section)add(list,'h3',section=entry.section)
          button(list,entry.label,()=>{close();entry.go(walker)})
        }
        if(api.read('arcade',false))add(list,'p','The arcade is closed for a change of games.')
      })
    button(root,'Super forums',()=>openForums(api,{scope:'super',title:'Super forums',author:player.name}))
    button(root,'Read the room (R)',readRoom)
    for(const [id,label] of choices)button(root,label,()=>express(id))
    if(api.online()&&player.id.startsWith('u-')&&api.rallyScores?.().some(r=>r.tag===player.id.slice(-6)))
      button(root,'Show court trophy',()=>express('trophy'))
    add(root,'p','Walk with the pad or WASD. X interacts. Shift runs. Space jumps. Enter chats. R reads the room. Tap a nearby object to use it.')
    button(root,atmo.muted()?'Sound on':'Mute',()=>{atmo.mute();log('settings',{key:'audio',value:!atmo.muted()});menu()})
    button(root,'Sound & light',()=>atmo.settings())
    button(root,'Settings',showSettings)
    markPrivate(button(root,'Route journal',()=>session.show()))
    markPrivate(button(root,'Change name',()=>{
      const rootPanel=panel('Public display name')
      const form=document.createElement('form')
      const input=add(form,'input','')
      input.value=player.name;input.maxLength=24;input.setAttribute('aria-label','Display name')
      const submit=add(form,'button','Save');submit.type='submit'
      form.onsubmit=e=>{
        e.preventDefault()
        if(identityLocked&&scope!=='guest')return
        const s=input.value.trim()
        if(s){player.name=s;save('name',s);save('nameEdited',true);api.pose();close()}
      }
      rootPanel.append(form)
      input.focus()
    }))
    button(root,hide?'Show frozen players':'Hide frozen players',()=>{hide=!hide;save('hide',hide);menu()})
    markPrivate(button(root,'Personal records',()=>{
      boards(api)
      const activeId=api.currentGame?.id
      if(!api.boardSource&&!isPoolGame(activeId)){
        const validScope=typeof activeId==='string'&&!activeId.includes('..')&&/^[a-z0-9][a-z0-9_/-]{0,79}$/.test(activeId)
        const note=add($('content'),'p','Official signed standings are unavailable for this session. ')
        const a=link(note,'Launchpad league feed (unsigned JSON) ↗',validScope?'/try/league/api?scope='+encodeURIComponent(activeId)+'&trust=verified_tier':'/try/league/api?scope=all&trust=verified_tier')
        a.rel='noopener noreferrer'
      }
    }))
    markPrivate(button(root,'My friends',()=>friends(api,menu)),!api.contacts.unlock())
    markPrivate(button(root,'Room safety',()=>roomSafety(api,menu)))
    button(root,'Chat logs',()=>chatLogPanel(api,{panel,add,button}))
    link(root,'System consoles','/try/system/wasm4/')
    button(root,'Credits & Licenses',()=>{
      const rootPanel=panel('Third-Party Credits & License Notices')
      if(api.currentGame)appendGameSourceLinks(rootPanel,api.currentGame)
      const noticeOpts=api.currentGame?{appNotice:api.currentGame}:{}
      const mount=add(rootPanel,'div','')
      mount.append(renderNoticesDom(buildRegistryFallbackNotices(),document,noticeOpts))
      void loadNotices('/try/platforms/notices/').then(entries=>{
        if(mount.isConnected)mount.replaceChildren(renderNoticesDom(entries,document,noticeOpts))
      }).catch(()=>{})
      const sourced=api.catalog.filter(g=>safeNoticeHttpUrl(g.upstreamSourceUrl)||safeNoticeHttpUrl(g.sourceUrl))
      if(sourced.length){
        const details=document.createElement('details')
        details.className='cabinet-source-directory'
        const summary=document.createElement('summary')
        summary.textContent='Cabinet Source & License Directory ('+sourced.length+')'
        details.appendChild(summary)
        for(const g of sourced)appendGameSourceLinks(details,g)
        rootPanel.appendChild(details)
      }
    })
    link(root,'Launchpad ↗','/try/store/')
    add(root,'h3',(place?'In the room · ':'In the hotel · ')+(api.people().length+1))
    for(const p of api.people()){
      const line=add(root,'div',api.contacts.label(p)+' · '+api.room(p.x,p.y)+' ');line.className='people'
      markPrivate(button(line,'Private contact',()=>editContact(api,menu,p)),!api.contacts.unlock())
      if(p.game==='rally'&&p.view&&api.read('rally',{}).turn===p.id)button(line,'Watch Rally',()=>launch(api.catalog[0],true))
      if(p.game)button(line,'Open '+p.game,()=>launch(api.catalog.find(g=>g.id===p.game)))
      const k='mute.'+p.id
      button(line,local(k,false)?'Unmute':'Mute chat',()=>{save(k,!local(k,false));clearSpeaker(p.id);menu()})
      button(line,'Block',()=>roomSafety(api,menu,p))
    }
    add(root,'small','Names are self-chosen. The room records activity, positions and chat. Device history can be managed in Route journal.')
    if(place)add(root,'small','Launchpad games and public feedback use their own services outside this room.')
    for(const s of chat.slice(-12)){
      if(api.safety.hidden(s.id)||local('mute.'+s.id,false))continue
      const row=add(root,'p',formatSpoken(s,s.channel||'say',s.text))
      if(s.id!==player.id&&s.proof)button(row,'Report',()=>roomSafety(api,menu,null,s))
    }
  }
  function cards(table){
    const root=panel('Table deck')
    const output=add(root,'div','');output.className='card'
    function show(state){
      const n=state?.deck[state.index-1]
      output.textContent=n==null?'♠':'A23456789TJQK'[n%13]+'♠♥♦♣'[Math.floor(n/13)]
      output.style.color=n>=13&&n<39?'#bc2950':'#241942'
    }
    show(api.read('cards'));api.watch('cards',show)
    button(root,'Draw',()=>{
      const deck=api.read('cards')
      if(!deck||deck.index===52)return shuffle()
      api.write('cards',{...deck,index:deck.index+1})
    })
    function shuffle(){
      const deck=Array.from({length:52},(_,i)=>i)
      for(let i=51;i>0;i--){const j=Math.floor(Math.random()*(i+1));[deck[i],deck[j]]=[deck[j],deck[i]]}
      api.write('cards',{deck,index:1})
    }
    button(root,'Shuffle',shuffle)
    if(table.booth)button(root,'Dress booth',()=>decorate(api,table,hotel))
  }
  function interact(o=active,direct=false){
    walker?.cancel()
    if(dialog.open||!compose.hidden||tube.riding())return
    wake()
    log('input',{action:'interact',key:o?.kind})
    if(!direct&&atmo.kick(player.jump>0))return
    const seatedObj=travel.seat()
    if(seatedObj){
      const seatedAct=seatActivity(seatedObj)
      if(seatedAct&&!direct){
        api.sound('click')
        return backroom(seatedAct.kind,api)
      }
      travel.stand();api.pose();return
    }
    if(!o){say('Move a little closer');return}
    if(o.station&&tube.act(o))return
    api.sound('click')
    const kind=o.activity||o.kind
    if(o.kind==='chair'){
      travel.sit(o);emoteUntil=0;api.pose()
      if(!travel.seat())return
    }
    if(['crt','fridge','pool','chess'].includes(kind))return backroom(kind,api)
    if(atmo.act(o))return
    switch(kind){
      case 'desk':{
        const root=panel('Reception')
        add(root,'p','Welcome to Super. Walk north for the arcade, east to the pitches, or around the corner for the bar. Press X near an object to use it.')
        button(root,'Meet people',menu)
        markPrivate(button(root,'Postcards',()=>postcards(api)))
        button(root,'Bar',()=>atmo.act({kind:'bar'}))
        const discuss=button(root,'Public feedback',()=>launch({id:'irc',title:'Public feedback · Super',
          launch:'/try/player/?app=irc&room=links&target=id%3Aapp%2Fsuper'}))
        discuss.disabled=!api.online()
        add(root,'small',discuss.disabled?'Reconnect to open the public discussion.':'Messages in this discussion are public. Leave out personal details.')
        link(root,'Track development ↗','https://github.com/developing-today/code/issues/27657')
        link(root,'Community ↗','/try/community/')
        break
      }
      case 'shop':wardrobe(api);break
      case 'cabinet':launch(o.game);break
      case 'cards':cards(o);break
      case 'table':if(o.booth)decorate(api,o,hotel);break
      case 'sink':say('The tap drips.');break
      case 'locked':say('Locked');break
    }
  }
  const colors=['#ff8059','#58c6f7','#ad96ff','#74f3c5','#ffc456','#f588cf','#97ce64']
  function startInput(){
    // Command bus host (Lane QV): chat, text box, Quake terminal and
    // buttons route raw lines through api.commands.route(); plain chat
    // and channel prefixes stay chat. See command-host.mjs / #31086.
    const commandHost=createSuperCommandHost({
      storage:localStorage,local,save,preferences,
      user:()=>scope,
      persist:next=>{Object.assign(preferences,next);save('controls',preferences);touch?.configure(preferences);applyShortcuts();api.layout?.apply();wake()},
      safety:{
        muteUser:id=>api.chatLog?.({op:'mute',peer:id}),
        blockMessage:id=>{const seq=Number(id);if(Number.isSafeInteger(seq)&&seq>0){api.chatLog?.({op:'block-message',seq});api.chatBlocked?.(seq)}},
      },
    })
    api.commands=commandHost
    api.directTerminalEnabled=()=>{
      try{
        const raw=localStorage?.getItem?.('id.terminal.direct-optin.v1')
        if(raw==='1')return true
        if(raw==='0')return false
      }catch{}
      return Boolean(preferences.directTerminal)
    }
    let superTerminal=null
    if(typeof document?.body?.append==='function'){
      const cmdBtn=$('cmd')
      const audio={
        get muted(){return Boolean(atmo?.muted?.())},
        setMuted(v){if(Boolean(atmo?.muted?.())!==Boolean(v))atmo?.mute?.()},
        get musicEnabled(){return !atmo?.muted?.()},
        setMusicEnabled(v){if(Boolean(atmo?.muted?.())===Boolean(v))atmo?.mute?.()},
        play(name){atmo?.sound?.(name||'open')},
      }
      let terminalReady=null
      const ensureTerminal=()=>{
        if(superTerminal)return Promise.resolve(superTerminal)
        if(terminalReady)return terminalReady
        const uberMod='../player/'+'default-controls.mjs'
        terminalReady=import(uberMod).then(({createTerminal,UBER_NAV_ITEMS})=>{
          if(typeof createTerminal!=='function')return null
          superTerminal=createTerminal({
            send:raw=>{
              const routed=commandHost.route(String(raw||''),player.game
                ?{user:scope,scope:'game',target:player.game}
                :{user:scope,scope:'super'})
              if(routed?.text)$('spoken').textContent=routed.text
              return routed?.text||''
            },
            view:()=>`${api.rooms.current()?.name||'Super'} · ${player.name||'Player'}${player.game?' · '+player.game:''}`,
            title:'Cmd',
            appId:player.game||'super',
            navItems:UBER_NAV_ITEMS,
            getAudio:()=>audio,
            loadCatalog:()=>fetch('/try/store/api',{cache:'no-store',referrerPolicy:'no-referrer'})
              .then(r=>r.ok?r.json():null)
              .then(d=>Array.isArray(d?.listings)?d.listings.filter(x=>!x.hidden):[])
              .catch(()=>[]),
            getRecents:()=>{
              try{
                const raw=localStorage.getItem('id.recents/v1')
                const parsed=raw?JSON.parse(raw):[]
                return Array.isArray(parsed)?parsed:[]
              }catch{return []}
            },
            fetchActivity:params=>fetch(`/try/graph/api?op=activity&limit=${encodeURIComponent(params?.limit??20)}`).then(r=>r.ok?r.json():[]).catch(()=>[]),
            fetchGraph:params=>fetch(`/try/graph/api?op=query&q=${encodeURIComponent(params?.q??'')}`).then(r=>r.ok?r.json():[]).catch(()=>[]),
            fetchAtlas:params=>fetch(`/try/graph/api?op=atlas&q=${encodeURIComponent(params?.q??'')}`).then(r=>r.ok?r.json():[]).catch(()=>[]),
            onOpenDiscussion:(mountEl,room)=>{
              const embedMod='../community/'+'embed.mjs'
              return import(embedMod).then(m=>m.mountDiscussion?.(mountEl,{target:'id:app/'+(room||player.game||'super')}))
            },
          })
          api.terminal=superTerminal
          return superTerminal
        }).catch(()=>{terminalReady=null;return null})
        return terminalReady
      }
      if(cmdBtn)cmdBtn.onclick=()=>{void ensureTerminal().then(t=>t?.toggle())}
      if(!globalThis.__idSuperUberHotkeyBound){
        globalThis.__idSuperUberHotkeyBound=true
        document.addEventListener?.('keydown',event=>{
          const k=event.key
          const isBacktick=k==='`'&&!event.ctrlKey&&!event.metaKey&&!event.altKey&&
            !['INPUT','TEXTAREA','SELECT'].includes(event.target?.tagName||'')&&!event.target?.isContentEditable
          const isModK=(k==='k'||k==='K')&&(event.ctrlKey||event.metaKey)&&!event.altKey
          if((!isBacktick&&!isModK)||event.defaultPrevented)return
          event.preventDefault()
          void ensureTerminal().then(t=>t?.toggle())
        })
      }
    }
    // The general HUD is hidden while the composer has focus.
    const channelSelect=document.createElement('select')
    channelSelect.setAttribute('aria-label','Chat channel')
    for(const [id,label] of [['say','Say'],['yell','Yell'],['whisper','Whisper'],['cabinet','Cabinet'],['room','Room'],['global','Global']]){
      channelSelect.add(new Option(label,id))
    }
    channelSelect.value=chatChannel
    channelSelect.onchange=()=>{chatChannel=channelSelect.value}
    compose.insertBefore?.(channelSelect,field)
    const sendError=add(compose,'small','')
    sendError.setAttribute('role','alert')
    sendError.hidden=true
    function clearError(){sendError.hidden=true;sendError.textContent=''}
    field.addEventListener('input',clearError)
    function talk(){if(!dialog.open){release();clearError();channelSelect.value=chatChannel;compose.hidden=false;field.focus();wake()}}
    function dismiss(){clearError();compose.hidden=true;field.value='';canvas.focus();wake()}
    dismissCompose=dismiss
    $('settings').onclick=showSettings
    const padToggleBtn=$('pad-toggle')
    if(padToggleBtn){
      padToggleBtn.onclick=()=>{
        const showPad=nextShowPad(preferences.showPad)
        const next=options({...preferences,showPad,...(showPad==='off'?{tapWalk:true}:{})})
        Object.assign(preferences,next)
        save('controls',preferences)
        log('settings',{...preferences})
        touch?.configure(preferences)
        applyShortcuts()
        api.layout.apply()
        walker.cancel();wake()
      }
    }
    $('talk').onclick=talk;$('menu').onclick=menu;$('cancel').onclick=dismiss
    const adminBtn=$('admin');if(adminBtn)adminBtn.onclick=()=>openAdminMenu(api)
    compose.onsubmit=e=>{
      e.preventDefault()
      const typed=field.value.trim()
      if(!typed)return
      const routed=commandHost.route(typed,chatChannel==='cabinet'
        ?{user:scope,scope:'game',target:player.game||'cabinet'}
        :{user:scope,scope:'super'})
      if(!routed.chat){
        $('spoken').textContent=routed.text
        log('command',{ok:routed.ok})
        dismiss();wake();return
      }
      const parsed=parseChatChannel(typed)
      const wireText=(!parsed.prefixed&&chatChannel!=='say')
        ?(CHAT_CHANNELS[chatChannel].prefix+' '+typed)
        :typed
      const submitTs=performance.now()
      const submitKey='local:'+(++submitSeq)
      prunePendingSubmits(pendingSubmitQueue,submitTs)
      pendingSubmitQueue.push({key:submitKey,text:wireText,submitTs})
      if(pendingSubmitQueue.length>64)pendingSubmitQueue.shift()
      chatTiming.markSubmit(submitKey,submitTs)
      if(api.chat(wireText)){log('chat',{action:'send'});dismiss()}
      else{
        chatTiming.discard(submitKey)
        sendError.hidden=false
        sendError.textContent=api.online()?'Could not send. Try again.':'Offline · message not sent'
        const idx=pendingSubmitQueue.findIndex(item=>item.key===submitKey)
        if(idx>=0)pendingSubmitQueue.splice(idx,1)
      }
    }
    const fast=()=>keyOwners.has('shift')||touch?.running()===true||drag.tier==='run'||drag.tier==='sprint'||padState.fast
    const jump=()=>{walker.cancel();travel.jump(fast());log('input',{action:'jump'});wake()}
    addEventListener('keydown',e=>{
      if(dialog.open)return
      if(!compose.hidden){if(e.key==='Escape')dismiss();return}
      if(e.ctrlKey||e.altKey||e.metaKey||e.isComposing)return
      if(isEditableElement(e.target))return
      if(!e.repeat&&api.admin?.isAdmin?.()&&player.y<220){
        if(e.code==='KeyG'){
          e.preventDefault()
          if(localCarried)void adminDropCarried()
          else void adminPickupNearest()
          return
        }
        if(e.code==='KeyY'){
          e.preventDefault()
          void adminSyncNearest()
          return
        }
      }
      const mapped=keyOwners.mapEvent(e)
      if(!mapped)return
      const k=mapped.action
      if((k==='enter'||k===' ')&&isButtonLike(e.target))return
      if(k==='r'){e.preventDefault();if(!e.repeat)readRoom();return}
      e.preventDefault()
      if(e.repeat)return
      keyOwners.pressSource(mapped.sourceId,k)
      log('input',{key:k,phase:'down'})
      wake()
      if(k==='x')interact()
      if(k===' '&&!tube.riding())jump()
      if(k==='enter')talk()
      if(k==='escape')menu()
    })
    addEventListener('keyup',e=>{
      const released=keyOwners.release(e)
      if(released){
        log('input',{key:released.action,phase:'up'})
        wake()
      }
    })
    addEventListener('blur',()=>{release();wake()})
    addEventListener('pagehide',e=>{clearIdlePoll();release();poolAnimator?.stop(false);if(!e.persisted){roomClosed=true;clean();atmo?.dispose?.();log('end',{game:'super'});session?.stop();disposeIdentityWatcher();api.stop?.()}})
    addEventListener('pageshow',e=>{if(e.persisted&&!document.hidden&&!roomClosed)wake()})
    addEventListener('resize',wake)
    document.addEventListener('visibilitychange',()=>{
      release()
      if(document.hidden)clearIdlePoll()
      log(document.hidden?'pause':'resume',{action:'visibility'})
      if(!document.hidden)wake()
    })
    motionMedia?.addEventListener?.('change',e=>{
      mediaReduced=Boolean(e.matches)
      lastReduced=isReduced()
      scheduler?.setReducedMotion(lastReduced)
      wake()
    })
    const enabled=()=>!dialog.open&&compose.hidden&&!api.validating()
    touch=touchControls({joy,log:(...args)=>{log(...args);wake()},jump,act:()=>interact(),enabled,settings:preferences})
    const pressPoint=e=>{
      const r=canvas.getBoundingClientRect()
      return screenToWorld(e.clientX,e.clientY,cam,zoom,{
        rectLeft:r.left,rectTop:r.top,rectWidth:r.width,rectHeight:r.height,
        offsetWidth:canvas.offsetWidth,offsetHeight:canvas.offsetHeight,
        clientWidth:canvas.clientWidth,clientHeight:canvas.clientHeight,
        clientLeft:canvas.clientLeft,clientTop:canvas.clientTop,
        viewportWidth:innerWidth,viewportHeight:innerHeight,
      })
    }
    clearTap=tapTarget(canvas,()=>enabled()&&!tube.riding(),pos=>{
      if(!pos)return
      wake()
      if(preferences.tapWalk&&player.emote!=='fall')return walker.go(pos)
      const o=near(pos,nearby.filter(o=>gap(player,o)<88))
      if(o&&gap(pos,o)<48)interact(o)
    },pressPoint,(dx,dy,tier)=>{
      if(!preferences.dragWalk){drag.x=0;drag.y=0;drag.tier=null;return}
      drag.x=dx;drag.y=dy;drag.tier=tier
      if(tier){walker?.cancel();wake()}
    })
    return ()=>{
      const ix=clamp(joy.x+drag.x+padState.x+Number(keyOwners.has('d'))-Number(keyOwners.has('a')),-1,1)
      const iy=clamp(joy.y+drag.y+padState.y+Number(keyOwners.has('s'))-Number(keyOwners.has('w')),-1,1)
      const isFast=fast()
      const isSprint=drag.tier==='sprint'||padState.sprint||touch?.sprinting()===true
      return {x:ix,y:iy,fast:isFast,sprint:isSprint}
    }
  }

  let refreshArcade, activeGoto=null, gotoBanner=null, gotoArrow=null
  function clearGoto(){
    activeGoto=null
    gotoBanner?.remove()
    gotoBanner=null
    gotoArrow=null
    wake()
  }
  function updateGotoBanner(){
    if(!activeGoto||!gotoBanner||!gotoArrow)return
    gotoBanner.hidden=!visibleWaypoint(activeGoto,player)
    if(gotoBanner.hidden)return
    const dx=activeGoto.x-player.x, dy=activeGoto.y-player.y
    const dist=Math.hypot(dx,dy)
    if(dist<12){gotoArrow.textContent='●';return}
    const deg=((Math.atan2(dy,dx)*180/Math.PI)+360)%360
    const arrows=['→','↘','↓','↙','←','↖','↑','↗']
    gotoArrow.textContent=arrows[Math.round(deg/45)%8]
  }
  function setGoto(target){
    clearGoto()
    if(!target)return
    activeGoto=target
    if(typeof document.createElement==='function'&&document.body?.append){
      const banner=document.createElement('div')
      banner.id='goto-banner'
      banner.className='goto-banner'
      banner.setAttribute('role','status')
      banner.setAttribute('aria-label',target.hint)
      const arrow=document.createElement('span')
      arrow.className='goto-banner-arrow'
      arrow.setAttribute('aria-hidden','true')
      arrow.textContent='↑'
      const label=document.createElement('span')
      label.className='goto-banner-text'
      label.textContent=target.hint
      const dismiss=document.createElement('button')
      dismiss.type='button'
      dismiss.className='goto-banner-close'
      dismiss.textContent='×'
      dismiss.setAttribute('aria-label','Dismiss waypoint')
      dismiss.onclick=clearGoto
      banner.append(arrow,label,dismiss)
      document.body.append(banner)
      gotoBanner=banner
      gotoArrow=arrow
      updateGotoBanner()
    }
    if(target.zone==='arcade'&&target.object&&!api.read('arcade',false)&&!travel.seat()&&!tube.riding()){
      walker?.go?.(target.object)
    }
    wake()
  }
  let cam={...spawn},zoom=1,nearby=[],previous=0,lastPose=0,lastSample='',lastRoom='',directions,hotel,sprites
  const placed=[],wraps=new Map()
  let labelView,marks,chrome
  function visualSignature(now){
    const online=api.online()
    let skySig=''
    try{skySig=atmo?.weather?JSON.stringify(atmo.weather()):''}catch{skySig=''}
    const parts=[
      online?1:0,
      api.validating()?1:0,
      Math.round(player.x),Math.round(player.y),Math.round(player.jump||0),player.emote,player.game,
      Math.round((player.drunk||0)*100),
      player.color??'',player.hue??'',player.palette??'',
      player.avatar??'',player.scaleClass??'',player.face??'',
      atmo?.night?.()?1:0,
      atmo?.stage?.()?.style??'',
      skySig,
      atmo?.ballSignature?.()??'',
      atmo?.alarmState?.()?.active?('a:'+atmo.alarmState().banner+':'+Math.round(atmo.alarmState().intensity*100)):'',
      Math.round((atmo?.roomLightLevel?.('arcade')??1)*100),
      Math.round((atmo?.roomLightLevel?.('den')??1)*100),
      $('hint')?.textContent??'',
      activeGoto?.hint??'',
      $('motion-note')?.hidden?'':($('motion-note')?.textContent??''),
      $('room')?.textContent??'',
      $('status')?.textContent??'',
      api.skin?.id??'',
      chrome?.badgeBg??'',
    ]
    for(const p of api.people()){
      parts.push(
        p.id,Math.round(p.x),Math.round(p.y),Math.round(p.jump||0),
        p.emote||'',p.seat?.x??'',p.seat?.y??'',p.game||'',p.ride?1:0,resolveSyncState(p,online),
        p.face??'',p.name??'',p.color??'',p.scaleClass??'',Math.round((p.drunk||0)*100),p.avatar??'',p.hue??'',p.palette??'',
      )
    }
    for(const id of bubbleSpeakers){
      const lines=bubbles.lines(id,now)
      if(!lines?.length){bubbleSpeakers.delete(id);continue}
      parts.push('b:'+id+':'+lines.map(l=>l.text).join('\0'))
    }
    for(const k of SHARED_STATE_KEYS){
      const v=api.read(k,undefined)
      if(v!==undefined){
        let encoded=''
        try{encoded=JSON.stringify(v)}catch{encoded=String(v)}
        parts.push(k+'='+encoded)
      }
    }
    return parts.join('|')
  }
  function tag(p,t,offset,accent){
    if(!t)return false
    ctx.font='bold 13px system-ui';ctx.textAlign='center';ctx.textBaseline='middle'
    const width=Math.min(224,Math.floor(labelView.right-labelView.left)-20)
    if(width<10)return false
    const key=width+'|'+accent+'|'+t
    let shape=wraps.get(key)
    if(!shape){
      const measure=s=>ctx.measureText(s).width
      const lines=wrapBubble(t,measure,width,accent?4:1)
      shape={w:18+Math.min(width,Math.max(0,...lines.map(measure))),h:6+16*lines.length,lines}
      if(wraps.size>=256)wraps.delete(wraps.keys().next().value)
      wraps.set(key,shape)
    }
    const {w,h,lines}=shape
    const box=placeLabel(p.x,p.y-(p.jump||0)-offset+11,w,h,labelView,placed)
    if(!box)return false
    ctx.fillStyle=accent?(chrome?.badgeText??'#fff2cf'):(chrome?.badgeBg??'#171126e6')
    ctx.beginPath();ctx.roundRect(box.left,box.top,w,h,7);ctx.fill()
    if(accent){
      const tail=Math.min(box.right-10,Math.max(box.left+10,p.x))
      ctx.beginPath();ctx.moveTo(tail-3,box.bottom-1);ctx.lineTo(tail+3,box.bottom-1)
      ctx.lineTo(tail,box.bottom+3);ctx.fill()
    }
    ctx.fillStyle=accent?(chrome?.badgeBg??'#161124'):(chrome?.badgeText??'#fff1da')
    for(let i=0;i<lines.length;i++)ctx.fillText(lines[i],box.x,box.top+11+16*i)
    return true
  }
  function render(dt){
    const W=innerWidth,H=innerHeight
    if(!Number.isFinite(W)||!Number.isFinite(H)||W<=0||H<=0)return
    const dpr=Math.min(2,devicePixelRatio||1)
    if(canvas.width!==Math.round(W*dpr)||canvas.height!==Math.round(H*dpr)){canvas.width=Math.round(W*dpr);canvas.height=Math.round(H*dpr)}
    const reduced=isReduced()
    const time=performance.now()
    const buzzFx=alcoholStage(player.drunk||0,reduced)
    if(canvas.style){
      if(!reduced&&buzzFx.tier!=='sober'){
        const parts=['saturate('+buzzFx.saturate+')','brightness('+buzzFx.brightness+')']
        if(buzzFx.blurPx>0)parts.push('blur('+buzzFx.blurPx+'px)')
        const nextFilter=parts.join(' ')
        if(canvas.style.filter!==nextFilter)canvas.style.filter=nextFilter
      }else if(canvas.style.filter){
        canvas.style.filter=''
      }
    }
    cam=cameraFrame(cam,player,hotel,{W,H,dpr,dt,riding:tube.riding(),reduced,
      zoom:preferences.cameraZoom,focus:travel.seat(),insets:insets(W,H)})
    zoom=cam.zoom
    const {x,y,w,h,scale,dx,dy}=cam
    const swayDx=!reduced&&buzzFx.swayX?Math.sin(time*0.0021)*buzzFx.swayX*scale:0
    const swayDy=!reduced&&buzzFx.swayY?Math.cos(time*0.0017)*buzzFx.swayY*scale:0
    ctx.setTransform(scale,0,0,scale,dx+swayDx,dy+swayDy)
    ctx.imageSmoothingEnabled=false;ctx.fillStyle='#130e22';ctx.fillRect(x-w/2-2,y-h/2-2,w+4,h+4)
    const scene=[ctx,x,y,w,h]
    const shroudAlpha=backroomShroudAlpha({playerX:player.x,playerY:player.y,camX:x,viewW:w,reducedMotion:reduced})
    const hideBackroom=shroudAlpha>=1
    const showWarehouse=shouldDrawWarehouse(player)&&y-h/2<=220&&x+w/2> -WAREHOUSE_HALF_W
    if(y+h/2>=220)hotel.draw(...scene,{hideBackroom})
    const wh=showWarehouse?collectWarehouseProps(tube,x,y,w,h):{floor:[],props:[]}
    const timeSec=time/1000
    if(showWarehouse){
      tube.draw(...scene,{skipProps:true})
      for(const o of wh.floor)tube.paint(ctx,o,{time:timeSec})
    }
    const visible=o=>Math.abs(x-o.x)<w/2+(o.w||0)/2+110&&Math.abs(y-o.y)<h/2+(o.h||0)/2+160
    const actors=[...(!api.online()&&hide?[]:api.people().filter(visible)),player].map(o=>seatedActor(o,hotel.objects))
    const drawables=[]
    if(y+h/2>=180) for(const o of hotel.objects){
      if(!visible(o)||(hideBackroom&&o.backroomOnly))continue
      if(o.kind==='chair'&&o.facing==='n'){
        drawables.push({...o,_chairLayer:'base',paintY:o.y-0.5})
        drawables.push({...o,_chairLayer:'backrest',paintY:o.y+1})
      }else{
        drawables.push(o)
      }
    }
    const warehouseProps=wh.props.map(o=>({...o,_warehouse:true}))
    // Always draw atmo.draw() so loose soccer balls north of y=220 render in the Warehouse (#27723).
    // Skylights, weather, and indoor light stay strictly behind y>=220 in atmo.effects().
    atmo.draw(...scene)
    walker.draw(ctx)
    if(visibleWaypoint(activeGoto,player)&&visible(activeGoto)){
      const gw=(activeGoto.object?.w||54)+16,gh=(activeGoto.object?.h||48)+16
      const pulse=reduced?1:0.65+0.35*Math.sin(time*0.006)
      ctx.save()
      ctx.strokeStyle='#7bf6d1'
      ctx.globalAlpha=pulse
      ctx.lineWidth=3
      ctx.strokeRect(activeGoto.x-gw/2,activeGoto.y-gh/2,gw,gh)
      ctx.restore()
    }
    if(active&&!tube.riding()&&!travel.seat()&&!atmo.canKick()&&visible(active)){
      const aw=(active.topW||active.w||28)+10,ah=(active.topH||active.h||28)+10
      ctx.save()
      ctx.strokeStyle=active.kind==='gate'?'#ffd97acc':'#78f0bd99'
      ctx.lineWidth=2.5
      ctx.strokeRect(active.x-aw/2,active.y-ah/2,aw,ah)
      ctx.restore()
    }
    const realRead=api.read
    for(const o of [...drawables,...warehouseProps,...actors].sort((a,b)=>painterOrderY(a)-painterOrderY(b))){
      if(o._warehouse){
        tube.paint(ctx,o,{time:timeSec,riding:tube.riding()})
        continue
      }
      if(o.kind){
        if(o.kind==='pool'&&livePoolBalls){
          api.read=(k,f)=>k==='pool'?{...(realRead('pool',{})||{}),balls:livePoolBalls}:realRead(k,f)
          try{hotel.paint(ctx,o)}finally{api.read=realRead}
        }else if(o._chairLayer){
          hotel.paint(ctx,o,{layer:o._chairLayer})
        }else hotel.paint(ctx,o)
        continue
      }
      if(o.id===player.id&&tube.riding())continue
      if(o.id!==player.id&&isBackroomShrouded(o,shroudAlpha))continue
      const syncState=o.id===player.id?'live':resolveSyncState(o,api.online())
      ctx.save()
      if(syncState!=='live')applyGrayscale(ctx)
      if(o.id!==player.id&&o.ride){tube.drawRemote(ctx,o,sprites.avatar);ctx.restore();continue}
      sprites.avatar(ctx,{...o,syncState,...(o.id===player.id?{stride:travel.stride(),moving:player.moving||travel.speed()>1}:{})});ctx.restore()
      const carriedId=o.id===player.id?(localCarried?.game?.id??carriedByActor.get(o.id)):carriedByActor.get(o.id)
      if(carriedId&&o.y<220){
        const carriedPl=livePlacements.get(carriedId)
        const carriedObj=o.id===player.id&&localCarried
          ? {...localCarried,x:o.x,y:o.y-42}
          : {kind:'cabinet',label:carriedPl?.title||carriedId,x:o.x,y:o.y-42,w:50,h:48,slot:carriedPl?.slot?.slotIndex??0,station:carriedPl?.slot??{x:0,y:0},familyAccent:carriedPl?.familyAccent}
        if(o.id===player.id){
          ctx.save()
          ctx.strokeStyle='#ffbe55'
          ctx.lineWidth=2
          ctx.beginPath()
          ctx.ellipse(o.x,o.y+4,28,16,0,0,Math.PI*2)
          ctx.stroke()
          ctx.restore()
        }
        drawWarehouseItem(ctx,carriedObj,{time:timeSec})
      }
    }
    if(shroudAlpha>0&&shroudAlpha<1&&x+w/2>-62&&x-w/2<830&&y+h/2>154&&y-h/2<1774){
      hotel.coverInterior(...scene,shroudAlpha,{repaintAtrium:false,stopAtAtriumRim:true})
    }
    if(showWarehouse&&tube.riding())tube.drawOverhead?.(ctx,x,y,w,h)
    if(tube.riding())tube.drawRide(ctx,(c,px,py)=>sprites.avatar(c,{...player,x:px,y:py}))
    atmo.setHideBackroom?.(hideBackroom)
    if(y+h/2>=220)atmo.effects(...scene)
    placed.length=0
    labelView=cam.labels
    const visibleActors=[]
    for(const p of actors.reverse()){
      if((p.id===player.id&&tube.riding())||p.ride)continue
      if(Math.abs(p.x-x)>w/2+14)continue
      if(p.id!==player.id&&isBackroomShrouded(p,shroudAlpha))continue
      const syncState=p.id===player.id?'live':resolveSyncState(p,api.online())
      const baseLabel=api.contacts.label(p,true)
      const label=syncState==='offline-authored*'?baseLabel+' *':syncState==='stale'?baseLabel+' · stale':baseLabel
      tag(p,label,p.emote==='sit'?58:66,false)
      visibleActors.push(p)
    }
    // Give every visible speaker a turn before placing older bubbles.
    const usedChatIdx=new Set()
    for(let i=0;i<3;i++)for(const p of visibleActors){
      const line=bubbles.lines(p.id,time)[i]
      if(line){
        if(!tag(p,line.text,92,true))continue
        let timingKey=null
        for(let cIdx=chat.length-1;cIdx>=0;cIdx--){
          if(usedChatIdx.has(cIdx))continue
          const m=chat[cIdx]
          if(m.id===p.id&&m.text===line.text&&m.timingKey){
            timingKey=m.timingKey
            usedChatIdx.add(cIdx)
            break
          }
        }
        if(timingKey){
          const prev=chatTiming.get(timingKey)?.paintTs ?? null
          chatTiming.markPaint(timingKey,time)
          if(prev===null){
            const summary=chatTiming.summary()
            if(summary)canvas.dataset.chatTiming=JSON.stringify(summary)
          }
        }
      }
    }
    for(const [sid,entry] of offscreenSpeakers){
      if(time>=entry.until||sid===player.id){offscreenSpeakers.delete(sid);continue}
      const liveSpeaker=api.people().find(q=>q.id===sid)
      const pos=liveSpeaker?{x:liveSpeaker.x,y:liveSpeaker.y}:{x:entry.x,y:entry.y}
      const edge=computeOffscreenIndicator(pos,x,y,w,h,26)
      if(!edge)continue
      ctx.save()
      ctx.translate(edge.x,edge.y)
      ctx.fillStyle=entry.channel==='yell'?'#ffd166':'#fff2cf'
      ctx.strokeStyle='#171126'
      ctx.lineWidth=2
      ctx.beginPath()
      ctx.arc(0,0,11,0,Math.PI*2)
      ctx.fill();ctx.stroke()
      ctx.rotate(edge.angle)
      ctx.fillStyle='#171126'
      ctx.beginPath()
      ctx.moveTo(6,0);ctx.lineTo(-3,-4);ctx.lineTo(-3,4);ctx.closePath();ctx.fill()
      ctx.restore()
      ctx.save()
      ctx.font='bold 11px system-ui';ctx.textAlign=edge.side==='right'?'right':edge.side==='left'?'left':'center'
      ctx.textBaseline='middle'
      ctx.fillStyle='#fff2cf'
      const labelOffset=edge.side==='right'?-16:edge.side==='left'?16:0
      const labelY=edge.side==='bottom'?-18:edge.side==='top'?18:0
      ctx.fillText(entry.name.slice(0,12),edge.x+labelOffset,edge.y+labelY)
      ctx.restore()
    }
    if(visibleWaypoint(activeGoto,player)){
      const edge=computeOffscreenIndicator(activeGoto,x,y,w,h,28)
      if(edge){
        ctx.save()
        ctx.translate(edge.x,edge.y)
        ctx.fillStyle='#7bf6d1'
        ctx.strokeStyle='#171126'
        ctx.lineWidth=2
        ctx.beginPath()
        ctx.arc(0,0,10,0,Math.PI*2)
        ctx.fill();ctx.stroke()
        ctx.rotate(edge.angle)
        ctx.fillStyle='#171126'
        ctx.beginPath()
        ctx.moveTo(5.5,0);ctx.lineTo(-3,-3.5);ctx.lineTo(-3,3.5);ctx.closePath();ctx.fill()
        ctx.restore()
      }
    }
    for(const p of visibleActors){
      const trophy=p.emote==='trophy'
      const hasSticker=stickers.includes(p.emote)
      const hasBadge=Boolean(marks?.isValidBadge?.(p.badge))
      if(!trophy&&!hasSticker&&!hasBadge)continue
      if(!marks){
        if(!trophy&&!hasSticker)continue
        tag(p,trophy?'🏆 Court top ten':p.emote,92,true)
        continue
      }
      const badgeBox=trophy||(!hasSticker&&hasBadge)
      const box=placeLabel(p.x,p.y-(p.jump||0)-81,badgeBox?112:30,badgeBox?45:40,labelView,placed)
      if(!box)continue
      ctx.save()
      const frozen=p.id!==player.id&&resolveSyncState(p,api.online())!=='live'
      if(frozen)applyGrayscale(ctx)
      marks.drawMark(ctx,p,box,time,reduced||frozen)
      ctx.restore()
    }
    canvas.dataset.x=Math.round(player.x);canvas.dataset.y=Math.round(player.y)
    const mode=tube.riding()?'riding':travel.seat()?'seated':walker.active()?'walking':player.jump?'jumping':player.moving?'moving':'idle'
    if(canvas.dataset.motion!==mode)canvas.dataset.motion=mode
  }
  let lastReduced=mediaReduced
  function frame(t){
    rafId=0
    clearIdlePoll()
    if(roomClosed||document.hidden)return
    const now=performance.now()
    const dt=previous?Math.max(0,Math.min(.05,(t-previous)/1000)):0
    previous=Math.max(previous,t)
    const curReduced=isReduced()
    if(curReduced!==lastReduced){lastReduced=curReduced;scheduler?.setReducedMotion(curReduced)}
    const p=player
    const canMove=!api.validating()&&!dialog.open&&compose.hidden&&!tube.riding()&&p.emote!=='fall'
    const rawPad=pollGamepad(preferences,()=>navigator.getGamepads?.())
    padState=canMove?rawPad:{x:0,y:0,fast:false,sprint:false,jump:false,action:false}
    const padJumpEdge=rawPad.jump&&!prevPadJump
    const padActionEdge=rawPad.action&&!prevPadAction
    prevPadJump=rawPad.jump;prevPadAction=rawPad.action
    if(canMove&&padActionEdge)interact()
    if(canMove&&padJumpEdge&&!tube.riding()){walker.cancel();travel.jump(Boolean(padState.fast||keyOwners.has('shift')));log('input',{action:'jump'});wake()}
    const rawInput=directions()
    if(canMove&&rawInput.fast&&!touch.edgeActive()&&Math.hypot(rawInput.x,rawInput.y)>0.1)runHoldSec+=dt
    else runHoldSec=0
    const input={...rawInput,sprint:Boolean(rawInput.sprint||runHoldSec>=SPRINT_HOLD_SEC)}
    atmo.step(dt);player.drunk=atmo.drunk()
    const poolState=api.read('pool',null)
    const poolShotKey=poolState?.shot?JSON.stringify([poolState.id??'',poolState.shot.angle,poolState.shot.power]):''
    if(poolState&&(poolState.id!==lastPoolId||poolShotKey!==lastPoolShotKey)){
      const hadPrev=lastPoolId!==null||lastPoolShotKey!==''
      lastPoolId=poolState.id??null
      lastPoolShotKey=poolShotKey
      if(hadPrev&&poolState.shot&&Array.isArray(poolState.shot.from)){
        const frames=shoot(poolState.shot.from,poolState.shot.angle,poolState.shot.power)
        poolAnimator?.play(frames,{racked:!!poolState.racked})
      }
    }
    nearby=gatherNearby(p,p.y<310?tube.objects(p.x,p.y):[],hotel.objects)
    if(!canMove)walker.cancel()
    const effectiveInput=canMove?walker.steer(dt,input):input
    if(!tube.step(dt,effectiveInput)&&!tube.riding()&&!api.validating()&&!dialog.open&&compose.hidden){
      if(!walker.active())atmo.approachDoor(effectiveInput)
      travel.step(dt,effectiveInput,nearby)
      // Sample offline corners before the next 150 ms network tick can
      // replace a valid turn around an obstacle with a chord through it.
      if(!api.online())api.pose(dt)
    }else p.moving=false
    if(p.emote==='fall'||p.emote==='sit')emoteUntil=0
    else if((emoteUntil&&now>=emoteUntil)||interrupt(p.emote,p.moving,p.jump>0)||tube.riding()){
      p.emote='';emoteUntil=0
    }
    active=near(p,nearby)
    if(activeGoto){
      const arrived=active?.kind==='cabinet'&&active.game?.id&&String(active.game.id).toLowerCase()===activeGoto.gameId.toLowerCase()
      const closeEnough=Math.hypot(p.x-activeGoto.x,p.y-activeGoto.y)<64
      if(arrived||closeEnough)clearGoto()
      else updateGotoBanner()
    }
    const kick=atmo.canKick()
    const speed=canMove&&p.moving?(travel.sprinting()?'Sprint':effectiveInput.fast?'Run':'Walk'):''
    if($('stick').dataset.speed!==speed)$('stick').dataset.speed=speed
    touch.context(active,!!travel.seat(),tube.riding(),kick)
    if(now-lastPose>=150||now<lastPose){
      api.contacts.poll()
      refreshArcade()
      api.pose();lastPose=now
      session.capture(now,p,api.people(),api.online())
      const pose={x:Math.round(p.x),y:Math.round(p.y),jump:Math.round(p.jump),emote:p.emote,game:p.game,seat:p.seat}
      const s=JSON.stringify(pose)
      if(s!==lastSample){log('pose',pose);lastSample=s}
      const zone=api.room(p.x,p.y)
      if(zone!==lastRoom){visit(api,zone);lastRoom=zone}
      $('room').textContent=zone
      $('status').textContent=api.validating()?'Checking route…':api.online()?'● Online · '+(api.people().length+1):'○ Offline *'
    }
    if(till&&now>=till){notice='';till=0}
    const seatedAct=seatActivity(travel.seat())
    const hint=now<till?notice:tube.riding()?'':kick?'X · Kick':travel.seat()?(seatedAct?'X · '+seatedAct.label+' · Stand (move)':'X · Stand'):active?'X · '+active.label:''
    if(hint!==$('hint').textContent)$('hint').textContent=hint
    const motionEl=$('motion-note')
    if(motionEl){
      const alarmInfo=atmo.alarmState?.()
      const alarmBanner=alarmInfo?.active?alarmInfo.banner:''
      const motionText=alarmBanner||formatReducedMotionIndicator(atmo.reducedMotionIndicator?.())
      motionEl.textContent=motionText
      motionEl.dataset.alarm=alarmBanner?'1':''
      motionEl.hidden=!motionText
    }
    const movingInput=Boolean(effectiveInput.x||effectiveInput.y||walker.active()||p.moving||p.jump>0||tube.riding()||poolAnimator?.isRunning())
    const activeAnim=Boolean((emoteUntil&&now<emoteUntil)||p.emote==='fall'||p.drunk>0||atmo.alarmState?.()?.active||atmo.alarmState?.()?.dimming||(!curReduced))
    const sig=curReduced?visualSignature(now):''
    if(curReduced&&sig!==lastIdleVisualSig)scheduler?.markDirty()
    const plan=scheduler?scheduler.step(now,lastWorkMs,movingInput||activeAnim):{shouldDraw:true,requestIdleStop:false}
    if(ctx&&plan.shouldDraw){
      render(dt)
      if(curReduced)lastIdleVisualSig=sig
      lastWorkMs=Math.max(0,performance.now()-now)
    }else{
      lastWorkMs=null
    }
    if(!plan.requestIdleStop)scheduleFrame()
    else scheduleIdlePoll()
  }
  async function boot(){
    // Match the HTML preload's CORS and same-origin credentials defaults.
    // Never put the personalized response in the service worker's shell cache.
    const store=await fetchBootStore({
      canAutoSignIn:location.protocol==='https:'&&window===window.top,
      openSession:()=>import('/try/store/device-id.mjs').then(m=>m.openDeviceSession()),
    })
    scope=hotelScope(store?.actor)
    if(destination&&(destination.invalid||!account(scope)||!navigator.onLine))return roomDenied()
    attachIdentityWatcher()
    try {
      api.results=resultArchive({
        storage:localStorage,prefix:storageKey(scope,place,'records.round.v1.'),owner:scope,room:place,
        current:api.owner,ready:()=>!identityLocked&&!roomClosed&&navigator.onLine!==false,
        page:account(scope)?privatePage:null,
      })
      const retry=()=>{void api.results.sync()}
      window.addEventListener('online',retry)
      identityListeners.push([window,'online',retry])
      retry()
    } catch { say('Private result storage unavailable') }
    const listings=store?.listings?.filter(x=>!x.hidden).map(({
      id,title,launch,namespace,featured,category,surface,primaryGenre,qualityTier,qualityScore,
      verified,playable,degraded,hasReplayOverlay,hasProgression,graphIntegrated,cabinetIcon,screenshot,
      demoGif,demoMp4,demoFrames,mediaTiers,
      kind,vmFamily,systemId,origin,isVmHost,runtimeKind,programKind,package:pkg,genres,tags,placement,cabinetPlacement,
      license,licenseSource,licenseUrl,author,copyright,sourcePath,sourceCommit,sourceUrl,
      upstreamSourceUrl,upstreamRevision,vendorUrl,vendorRevision,
    })=>({
      id,title,launch,namespace,featured:featured===true,category,surface,primaryGenre,qualityTier,qualityScore,
      verified,playable,degraded,hasReplayOverlay,hasProgression,graphIntegrated,cabinetIcon,screenshot,
      demoGif,demoMp4,demoFrames,mediaTiers,
      kind,vmFamily,systemId,origin,isVmHost,runtimeKind,programKind,package:pkg,genres,tags,placement,cabinetPlacement,
      license,licenseSource,licenseUrl,author,copyright,sourcePath,sourceCommit,sourceUrl,
      upstreamSourceUrl,upstreamRevision,vendorUrl,vendorRevision,
    }))
    const initialPlacements=Array.isArray(store?.cabinetPlacements)?store.cabinetPlacements:
      Array.isArray(store?.placements)?store.placements:null
    if(initialPlacements?.length){
      for(const pl of initialPlacements)if(pl&&typeof pl.id==='string')livePlacements.set(pl.id,pl)
      api.cabinetPlacements=initialPlacements
    }
    if(Array.isArray(store?.arcadeLayout)){
      liveArcadeLayout=store.arcadeLayout
      api.arcadeLayout=liveArcadeLayout
    }
    if(!initialPlacements){
      fetch('/try/store/api?placements=1',{credentials:'same-origin',cache:'no-store'}).then(r=>r.ok?r.json():null).then(data=>{
        const list=Array.isArray(data?.placements)?data.placements:Array.isArray(data?.cabinetPlacements)?data.cabinetPlacements:null
        if(list?.length&&!livePlacements.size)api.onCabinetSync?.(list)
      }).catch(()=>{})
    }
    if(!liveArcadeLayout){
      fetch('/try/store/api?arcade_layout=1',{credentials:'same-origin',cache:'no-store'}).then(r=>r.ok?r.json():null).then(data=>{
        const slots=Array.isArray(data?.slots)?data.slots:Array.isArray(data?.arcadeLayout)?data.arcadeLayout:null
        if(slots&&!liveArcadeLayout)api.onArcadeLayout?.(slots)
      }).catch(()=>{})
    }
    if(listings?.length)save('catalog',listings)
    const available=listings?.length?listings:local('catalog',[])
    const provenanceById=new Map(available.map(o=>[o.id,o]))
    api.catalog=catalog(available.filter(o=>o.id!=='lanterns'))
    api.catalog.push({id:'lanterns',title:'Lanterns'})
    for(const entry of api.catalog){
      const meta=provenanceById.get(entry.id)
      entry.license=meta?.license||entry.license||'MIT OR Apache-2.0'
      entry.licenseSource=meta?.licenseSource||entry.licenseSource||'repo-default'
      if(meta?.licenseUrl)entry.licenseUrl=meta.licenseUrl
      entry.author=meta?.author||entry.author||'developing.today LLC & contributors'
      entry.copyright=meta?.copyright||entry.copyright||'Copyright developing.today LLC & contributors to the project.'
      if(meta?.sourcePath)entry.sourcePath=meta.sourcePath
      if(meta?.sourceCommit)entry.sourceCommit=meta.sourceCommit
      if(meta?.sourceUrl)entry.sourceUrl=meta.sourceUrl
      if(meta?.upstreamSourceUrl)entry.upstreamSourceUrl=meta.upstreamSourceUrl
      if(meta?.upstreamRevision)entry.upstreamRevision=meta.upstreamRevision
      if(meta?.vendorUrl)entry.vendorUrl=meta.vendorUrl
      if(meta?.vendorRevision)entry.vendorRevision=meta.vendorRevision
    }
    const id=scope==='guest'?local('seed','u-'+crypto.randomUUID().replaceAll('-','').repeat(2)):scope
    save('seed',id)
    const n=parseInt(id.slice(-6),16)||101
    const identity=resolvePlayerIdentity({
      scope,
      actor:store?.actor,
      savedName:local('name',null),
      savedNameEdited:local('nameEdited',false),
      savedColor:local('color',null),
      defaultName:defaultAlias(n),
      defaultColor:colors[n%colors.length],
      defaultAvatar:encodePortrait(portraitFor(id)),
    })
    Object.assign(player,{id,name:identity.name,color:identity.color,avatar:identity.avatar,hue:n%360})
    const profileBtn=$('profile')
    let profileBadge=null
    function paintProfileChip(){
      if(!profileBtn)return
      const avatarSlot=profileBtn.querySelector('.profile-avatar')
      const nameSlot=profileBtn.querySelector('.profile-name')
      const label=profileBadge?.name||player.name||'Player'
      if(nameSlot)nameSlot.textContent=label
      if(avatarSlot){
        avatarSlot.replaceChildren()
        if(profileBadge?.svg&&typeof profileBadge.svg==='string'){
          const img=document.createElement('img')
          img.alt=''
          img.width=24
          img.height=24
          img.src='data:image/svg+xml,'+encodeURIComponent(profileBadge.svg)
          avatarSlot.append(img)
        }else if(profileBadge?.rgb&&typeof profileBadge.rgb==='string'&&profileBadge.rgb.length===4096){
          avatarSlot.textContent=label.slice(0,1).toUpperCase()
        }else if(profileBadge?.symbol&&typeof profileBadge.symbol==='string'){
          avatarSlot.textContent=profileBadge.symbol.slice(0,2)
        }else{
          avatarSlot.textContent=label.slice(0,1).toUpperCase()
        }
      }
      profileBtn.setAttribute('aria-label','Profile and linked accounts · '+label)
      profileBtn.hidden=false
    }
    async function openProfilePanel(){
      const signed=account(scope)
      const root=panel('Profile & linked accounts')
      const card=add(root,'div','')
      card.className='profile-card-summary'
      const heading=add(card,'strong',profileBadge?.name||player.name||'Player')
      if(signed){
        add(card,'small',' · ID '+scope.slice(0,10)+'…'+scope.slice(-6))
        const actions=add(root,'div','')
        actions.className='profile-actions'
        link(actions,'Open full profile & edit links','/try/community/?from=super')
        const linkedBox=add(root,'section','')
        linkedBox.className='profile-linked-section'
        add(linkedBox,'h3','Linked accounts')
        const statusEl=add(linkedBox,'p','Loading linked accounts…')
        statusEl.setAttribute('role','status')
        try{
          const res=await fetch('/try/store/auth',{
            method:'POST',
            credentials:'same-origin',
            headers:{'content-type':'application/json'},
            cache:'no-store',
            body:JSON.stringify({op:'ids',owner:scope}),
          })
          if(!res.ok)throw Error('HTTP '+res.status)
          const data=await res.json()
          if(!root.isConnected||account(scope)!==signed)return
          if(!data||data.ok===false)throw Error('Unavailable')
          const links=Array.isArray(data.links)?data.links:[]
          const ids=Array.isArray(data.ids)?data.ids:Array.isArray(data.peers)?data.peers:[]
          const others=(links.length?links:ids).filter(item=>(typeof item==='string'?item:item?.peer||item?.id)!==scope)
          linkedBox.replaceChildren()
          add(linkedBox,'h3',others.length?'Linked accounts ('+others.length+')':'Linked accounts')
          if(!others.length){
            add(linkedBox,'p','No other accounts linked yet. Manage links and 6-digit codes from your full profile.')
          }else{
            const list=add(linkedBox,'ul','')
            list.className='profile-linked-list'
            const rows=others.map(item=>typeof item==='string'?{peer:item}:item)
            for(const row of rows){
              const li=add(list,'li','')
              const peer=String(row?.peer||row?.id||'')
              const label=row?.alias||(peer?peer.slice(0,10)+'…'+peer.slice(-6):'Account')
              add(li,'strong',label)
              if(row?.relation)add(li,'span',' · '+String(row.relation).replaceAll('_',' '))
              if(row?.note)add(li,'small',' — '+String(row.note))
              if(Array.isArray(row?.supersedes)&&row.supersedes.length){
                add(li,'small',' · supersedes '+row.supersedes.map(x=>String(x).slice(-6)).join(', '))
              }
              if(Array.isArray(row?.supersededBy)&&row.supersededBy.length){
                add(li,'small',' · superseded by '+row.supersededBy.map(x=>String(x).slice(-6)).join(', '))
              }
            }
          }
          if(heading&&data?.alias)heading.textContent=data.alias
        }catch{
          if(!root.isConnected)return
          statusEl.textContent='Linked accounts temporarily unavailable. Open your full profile to manage links.'
        }
      }else{
        add(card,'p','Playing as a guest right now. Link or sign in to sync your profile across devices.')
        const actions=add(root,'div','')
        actions.className='profile-actions'
        link(actions,'Open profile','/try/community/?from=super')
        link(actions,'Sign in or link device','/try/store/?signin=1')
      }
    }
    if(profileBtn){
      paintProfileChip()
      profileBtn.onclick=()=>{void openProfilePanel()}
      if(account(scope)){
        fetch('/try/player/profile',{
          headers:{Accept:'application/vnd.launchpad.badge+json'},
          credentials:'same-origin',
          cache:'no-store',
        }).then(r=>r.ok?r.json():null).then(badge=>{
          if(badge&&badge.id===scope){
            profileBadge=badge
            if(typeof badge.name==='string'&&badge.name.trim())player.name=badge.name.trim()
            paintProfileChip()
          }
        }).catch(()=>{})
      }
    }
    const reportOnline=()=>{
      emitSyncState(navigator.onLine===false?'offline':account(scope)?'synced':'local-cache',{pending:0})
    }
    reportOnline()
    window.addEventListener('online',reportOnline)
    window.addEventListener('offline',reportOnline)
    identityListeners.push([window,'online',reportOnline],[window,'offline',reportOnline])
    hide=local('hide',false)
    Object.assign(api,connect(api,destination))
    // Do not paint Reception while the profile-bound checkpoint is verified.
    await api.positionReady
    const rawWrite=api.write
    if(typeof rawWrite==='function'){
      api.write=(k,v)=>rawWrite(k,k==='chess'?trimChessHistory(v,7500):v)
    }
    api.contacts=contacts(api,()=>{$('spoken').textContent=''})
    addEventListener('storage',api.contacts.storage)
    document.addEventListener('visibilitychange',api.contacts.poll)
    addEventListener('pagehide',api.contacts.lock)
    if(place){
      $('exit').hidden=true
      dialog.oncancel=e=>e.preventDefault()
      roomGate(api,'Entering room','Checking access…')
      const timeout=setTimeout(()=>{api.stop();roomDenied()},15000)
      const admitted=await api.rooms.ready
      clearTimeout(timeout)
      if(!admitted||roomClosed)return
      close()
      document.querySelector('.sign b').textContent='ROOM'
      $('exit').hidden=false
      dialog.oncancel=e=>{e.preventDefault();handleSuperBack()}
      $('talk').setAttribute('aria-label','Chat in this room')
      field.setAttribute('aria-label','Room message')
      field.placeholder='Message this room'
      compose.querySelector('small').textContent='This room records chat.'
    }
    session=journal(api)
    api.skin=skin(api);if(api.skin&&!api.skin.overrides)api.skin.overrides={};api.palette=api.skin.palette
    sprites=art(api,wake);api.cabinet=sprites.cabinet;api.avatar=sprites.avatar;api.drawCabinetScreen=sprites.drawCabinetScreen
    hotel=floor(api);api.objects=hotel.objects;api.room=hotel.room
    for(const o of hotel.objects){
      baseLabels.set(o,o.label)
      if(api.skin.labels?.[o.kind])o.label=api.skin.labels[o.kind]
    }
    tube=warehouse(api);atmo=atmosphere(api);travel=movement(player,api)
    let lastAdminTheme=undefined
    const syncAdminTheme=flags=>{
      const nextTheme=typeof flags?.themeOverride==='string'?flags.themeOverride:''
      if(nextTheme===lastAdminTheme)return
      lastAdminTheme=nextTheme
      applySkin(skin(api,nextTheme))
    }
    syncAdminTheme(api.read?.('adminFlags',null))
    api.watch?.('adminFlags',syncAdminTheme,{persistent:true})
    poolAnimator=createPoolAnimator({
      reducedMotion:()=>isReduced(),
      onFrame:balls=>{livePoolBalls=balls;wake()},
      onDone:()=>{livePoolBalls=null;wake()},
    })
    api.stand=travel.stand
    Object.assign(preferences,options(local('controls',{tapWalk:local('tapWalk',false)})))
    applyShortcuts()
    walker=clickWalk(api,tube,o=>{travel.stand();interact(o,true)})
    cam={x:player.x,y:player.y}
    refreshArcade=arcadeRefresh(api,available.filter(o=>o.featured===true).map(o=>o.id))
    refreshArcade()
    const gotoId=parseGotoTarget(location.search)
    if(gotoId){
      const cleanURL=new URL(location.href)
      cleanURL.searchParams.delete('goto')
      history.replaceState(history.state,'',cleanURL)
      const target=locateCabinetByGameId(gotoId,hotel.objects,api.catalog,api.cabinetPlacements)
      if(target)setGoto(target)
    }
    directions=startInput()
    api.layout=layoutControls(api,preferences)
    scheduler=createFrameScheduler({prefersReducedMotion:isReduced()})
    log('start',{game:'super'});log('settings',{sound:!atmo.muted(),...preferences})
    try{startPlayerPresence({appId:'super'})}catch{}
    say((api.rooms.current()?.name||'Public room')+' · Chat and movement are recorded')
    rafId=requestAnimationFrame(t=>{
      if(roomClosed)return
      frame(t)
      if(!ctx){readRoom();return}
      performance.mark('super:first-frame')
      import('./marks.mjs').then(module=>{
        marks=module
        chrome=hydrateSkinMarks({api,module,explicitSkinApplied})
        wake()
      }).catch(()=>{})
    })
    if('serviceWorker' in navigator)navigator.serviceWorker.register('./sw.mjs',{scope:'./'}).catch(()=>{})
  }
  boot().catch(e=>{$('hint').textContent='Could not enter Super. Reload to try again.';console.error(e)})
}
