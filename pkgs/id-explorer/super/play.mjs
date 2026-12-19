// One collision model for both touch and keyboard. Footprints stay in world pixels.
export const SCALE_FACTORS = Object.freeze({ small: 0.82, medium: 1.0, large: 1.28 })
export const AVATAR_RADIUS_RATIO = Object.freeze({ small: 0.29 / 0.35, medium: 1, large: 0.45 / 0.35 })
export const SOCCER_GATE_SPEED_FACTOR = 0.72
export const MAX_SUBSTEPS = 256

export function avatarRadiusPx(scaleClass = 'medium') {
  const ratio = Object.hasOwn(AVATAR_RADIUS_RATIO, scaleClass)
    ? AVATAR_RADIUS_RATIO[scaleClass]
    : AVATAR_RADIUS_RATIO.medium
  return 10 * ratio
}

const nextSeed = seed => (Math.imul(seed >>> 0, 1664525) + 1013904223) >>> 0
const seedFloat = seed => (seed >>> 0) / 4294967296

function segmentHitsBox(x1, y1, x2, y2, o) {
  const w = Number.isFinite(o?.w) ? o.w : 0
  const h = Number.isFinite(o?.h) ? o.h : 0
  if (!Number.isFinite(o?.x) || !Number.isFinite(o?.y) || w < 0 || h < 0) return null
  let tMin = 0, tMax = 1
  for (const [a1, a2, center, half] of [[x1, x2, o.x, w / 2], [y1, y2, o.y, h / 2]]) {
    const d = a2 - a1
    const min = center - half, max = center + half
    if (Math.abs(d) < 1e-12) {
      if (a1 < min || a1 > max) return null
    } else {
      let t1 = (min - a1) / d, t2 = (max - a1) / d
      if (t1 > t2) { const tmp = t1; t1 = t2; t2 = tmp }
      tMin = Math.max(tMin, t1)
      tMax = Math.min(tMax, t2)
      if (tMin > tMax) return null
    }
  }
  return { t: tMin, exitT: tMax }
}

const isOccluder = o => Boolean(
  o && o.solid && (o.kind === 'wall' || o.kind === 'shutter' || o.kind === 'locked' || (o.kind === 'door' && o.locked))
)

export const gap = (p, o) => {
  const px = Number.isFinite(p?.x) ? p.x : 0
  const py = Number.isFinite(p?.y) ? p.y : 0
  const ox = Number.isFinite(o?.x) ? o.x : 0
  const oy = Number.isFinite(o?.y) ? o.y : 0
  const ow = Number.isFinite(o?.w) ? o.w : 0
  const oh = Number.isFinite(o?.h) ? o.h : 0
  return Math.hypot(Math.max(0, Math.abs(px - ox) - ow / 2), Math.max(0, Math.abs(py - oy) - oh / 2))
}

export function near(p, objects) {
  if (!p || !Number.isFinite(p.x) || !Number.isFinite(p.y) || !Array.isArray(objects)) return undefined
  let best, range = 86
  for (const o of objects) {
    if (!o || !o.label || o.kind === 'wall') continue
    if (!Number.isFinite(o.x) || !Number.isFinite(o.y)) continue
    const d = gap(p, o)
    if (d >= range) continue
    if (d > 1e-6) {
      const ow = Number.isFinite(o.w) ? o.w : 0
      const oh = Number.isFinite(o.h) ? o.h : 0
      const nx = Math.max(o.x - ow / 2, Math.min(p.x, o.x + ow / 2))
      const ny = Math.max(o.y - oh / 2, Math.min(p.y, o.y + oh / 2))
      let occluded = false
      for (const h of objects) {
        if (h === o || !isOccluder(h)) continue
        const hit = segmentHitsBox(p.x, p.y, nx, ny, h)
        if (hit && hit.t < 1 - 1e-6 && hit.exitT > 1e-6) { occluded = true; break }
      }
      if (occluded) continue
    }
    range = d
    best = o
  }
  return best
}

// Only the seat center travels with the pose. Movement receipts stay
// anchored to the visitor's actual footsteps.
const seatReach = 88
const hasPosition = p => Number.isFinite(p?.x) && Number.isFinite(p?.y)
export function chairAt(actor, objects, requested) {
  if (!hasPosition(actor) || !Array.isArray(objects)) return undefined
  let best, range = seatReach
  for (const o of objects) {
    if (o?.kind !== 'chair' || !hasPosition(o)) continue
    // Only infer the closest chair for legacy poses that omit the seat.
    if (requested !== undefined && (requested?.x !== o.x || requested?.y !== o.y)) continue
    const d = gap(actor, o)
    if (d < range) { range = d; best = o }
  }
  return best
}

export function movement(p, api = {}) {
  let air = 0, fall = 0, seated = null, perch = null, jumpingFast = false, jumpRun = false, pendingTakeoff = false
  let simTimeSec = Number.isFinite(api?.simTimeSec) ? api.simTimeSec : 0
  let lastApiSim = Number.isFinite(api?.simTimeSec) ? api.simTimeSec : null
  let rngSeed = Number.isFinite(api?.rngSeed) ? (api.rngSeed >>> 0) : null
  const readState = (k, d) => (typeof api?.read === 'function' ? api.read(k, d) : d)
  const playSound = name => api?.sound?.(name)
  const rollRandom = () => {
    if (typeof api?.random === 'function') return api.random()
    if (rngSeed !== null) {
      rngSeed = nextSeed(rngSeed)
      return seedFloat(rngSeed)
    }
    return Math.random()
  }
  function jump(fast) {
    if (air || fall || seated) return
    air = .54; perch = null; jumpingFast = Boolean(fast); jumpRun = false; pendingTakeoff = true
    playSound('jump')
  }
  function sit(o) {
    if (seated) { stand(); return }
    if (air || fall || !chairAt(p, [o])) return
    seated = o; perch = null; p.moving = false; p.emote = 'sit'
    p.seat = { x: o.x, y: o.y }
  }
  function stand() {
    if (!seated) return
    p.emote = ''; delete p.seat; seated = null
  }
  function trip() {
    // An impact ends the jump. Never resume a half-finished arc on recovery.
    air = 0; fall = .72; perch = null; pendingTakeoff = false; jumpRun = false; jumpingFast = false
    p.jump = 0; p.moving = false; p.emote = 'fall'
    playSound('click')
  }
  function step(dt, input, objects) {
    if (!p || typeof p !== 'object') return
    p.x = Number.isFinite(p.x) ? p.x : 0
    p.y = Number.isFinite(p.y) ? p.y : 0
    p.jump = Number.isFinite(p.jump) ? Math.max(0, p.jump) : 0
    const safeDt = Number.isFinite(dt) && dt > 0 ? Math.min(0.1, dt) : 0
    if (Number.isFinite(api?.simTimeSec) && api.simTimeSec !== lastApiSim) {
      simTimeSec = api.simTimeSec
      lastApiSim = api.simTimeSec
    } else {
      simTimeSec += safeDt
    }
    if (fall > 0) {
      fall = Math.max(0, fall - safeDt)
      if (!fall) p.emote = ''
      return
    }
    const list = Array.isArray(objects) ? objects : []
    const inX = Number.isFinite(input?.x) ? input.x : 0
    const inY = Number.isFinite(input?.y) ? input.y : 0
    const wantsFast = Boolean(input?.fast)
    const buzz = Math.max(0, Math.min(1, Number.isFinite(p.drunk) ? p.drunk : 0))
    const x = inX + Math.sin(simTimeSec * 4) * buzz * .28
    const y = inY + Math.cos(simTimeSec * (1000 / 360)) * buzz * .17
    if (seated) {
      // A server correction can move the anchor away from the old seat.
      if (!inX && !inY && gap(p, seated) < seatReach) return
      stand()
    }
    const r = avatarRadiusPx(p.scaleClass)
    if (pendingTakeoff && safeDt > 0) {
      pendingTakeoff = false
      jumpRun = Boolean(jumpingFast && wantsFast && Math.hypot(inX, inY) > 0.1)
    }
    const airborne = air > 0
    const effectiveFast = airborne ? jumpRun : wantsFast
    const inOpenGate = !airborne && list.some(o => o && o.kind === 'gate' && !o.solid && gap(p, o) < r)
    const length = Math.max(1, Math.hypot(x, y))
    const baseSpeed = (effectiveFast ? 278 : 155) * (inOpenGate ? SOCCER_GATE_SPEED_FACTOR : 1)
    const speed = baseSpeed * safeDt / length
    air = Math.max(0, air - safeDt)
    p.jump = air ? Math.sin(air / .54 * Math.PI) * 58 : 0
    const oldX = p.x, oldY = p.y
    const totalDx = x * speed, totalDy = y * speed
    const moveDist = Math.hypot(totalDx, totalDy)
    const steps = Number.isFinite(moveDist) && moveDist > 0
      ? Math.min(MAX_SUBSTEPS, Math.max(1, Math.ceil(moveDist / 8)))
      : 1
    const subDx = totalDx / steps, subDy = totalDy / steps
    let tripped = false
    for (let s = 0; s < steps; s++) {
      const stepStartX = p.x, stepStartY = p.y
      for (const [axis, delta] of [['x', subDx], ['y', subDy]]) {
        if (!delta) continue
        const q = { x: p.x, y: p.y }
        q[axis] += delta
        if (q.y < 220 && (q.x < -524 || q.x > 1088 * 2147483647 || q.y < -896 * 2147483647 || (q.y > 195 && Math.abs(q.x) > 49))) continue
        if (q.y >= 220 && ((q.x <= -60 && q.y <= 1852 && readState('arcade', false)) || (q.x >= 1888 && q.y <= 1312 && readState('den', false)))) continue
        if (q.y >= 220 && (q.x < -1440 || q.x > 3052 || q.y > 5316)) continue
        let blocked = false
        for (const o of list) {
          if (!o || !o.solid || gap(q, o) >= r) continue
          const inside = gap(p, o) < r
          if (o.kind === 'chair' && (inside || p.jump > 18)) continue
          if (o.kind === 'rail' || o.kind === 'gate') {
            if (inside || (jumpRun && p.jump > 32)) continue
            // Intentional parity with aaac1bfa & movement.test.mjs:262-295: mid-air Shift press trips even after walk takeoff.
            if (air && (jumpRun || wantsFast) && Math.abs(delta) > 0) {
              p.x = stepStartX
              p.y = stepStartY
              trip()
              tripped = true
              break
            }
          }
          if (!inside || gap(q, o) <= gap(p, o)) { blocked = true; break }
        }
        if (tripped) break
        if (!blocked) p[axis] = q[axis]
      }
      if (tripped) break
    }
    if (tripped) return
    p.moving = safeDt > 0 && Math.hypot(p.x - oldX, p.y - oldY) > safeDt
    if (p.moving && Math.abs(x) > .15) p.face = Math.sign(x)
    // Resolve balance once per landing, on the first actual movement.
    // A held direction or drink-induced sway can be moving on touchdown.
    if (airborne && !air) perch = list.find(o => o && o.solid && o.kind === 'chair' && gap(p, o) < r)
    if (perch && p.moving) {
      perch = null
      if (rollRandom() < .8 + buzz * .2) trip()
    }
  }
  return { step, jump, sit, stand, seat: () => seated, rngSeed: () => rngSeed, simTimeSec: () => simTimeSec }
}
export function createTapWalk(p){
  let target=null,stuckTime=0,lastX=p.x,lastY=p.y
  function cancel(){target=null;stuckTime=0}
  function set(pos,object=null,onArrive=null){
    if(!pos||!Number.isFinite(pos.x)||!Number.isFinite(pos.y)){cancel();return false}
    target={x:pos.x,y:pos.y,object,onArrive}
    stuckTime=0;lastX=p.x;lastY=p.y
    return true
  }
  function steer(dt,manual){
    if(!target)return manual
    if(Math.abs(manual.x)>.05||Math.abs(manual.y)>.05){cancel();return manual}
    const arrived=target.object
      ? gap(p,target.object)<76
      : Math.hypot(target.x-p.x,target.y-p.y)<=14
    if(arrived){
      const done=target
      cancel()
      done.onArrive?.(done.object)
      return {x:0,y:0,fast:false}
    }
    const dx=target.x-p.x,dy=target.y-p.y,dist=Math.hypot(dx,dy)
    return {x:dx/dist,y:dy/dist,fast:false}
  }
  function afterStep(dt,moved){
    if(!target)return
    const delta=Math.hypot(p.x-lastX,p.y-lastY)
    lastX=p.x;lastY=p.y
    if(!moved||delta<.25){
      stuckTime+=dt
      if(stuckTime>=.14)cancel()
    }else stuckTime=0
  }
  return {set,cancel,steer,afterStep,target:()=>target}
}
export function catalog(listings){
  const first='rally driftline aurora-reach sky-courier asteroids comet-rally cave-copter bricks brass-darts artillery-wind checkers chess backgammon bridge battleship crank-castle burrow-bell dockyard-dash domino-topple falling-sand-lab garden freecell connect-four ant-colony-sim'.split(' ')
  const items=new Map([['rally',{id:'rally',title:'Rally'}]])
  for(const o of listings){
    if(o.namespace==='id'&&!o.hidden&&o.id!=='rally'&&o.id!=='super'&&/^\/try\/(?:(?:player|reach|live|haven|realms|sprites|services|platforms|tables|crew|signal|flight|graph|peers)\/|#[a-z0-9-]+$|$)/.test(o.launch))
      items.set(o.id,{id:o.id,title:o.title,launch:o.launch})
  }
  if(items.size===1)for(const id of first.slice(1)){
    const place={driftline:'live','aurora-reach':'reach','sky-courier':'haven'}[id]
    items.set(id,{id,title:id.replaceAll('-',' '),launch:place?'/try/'+place+'/':'/try/player/?app='+id})
  }
  return [...new Set([...first,...items.keys()])].map(id=>items.get(id)).filter(Boolean)
}
