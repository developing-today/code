// One collision model for both touch and keyboard. Footprints stay in world pixels.
import {WAREHOUSE_W,WAREHOUSE_H,WAREHOUSE_HALF_W} from './tube.mjs'
import {pitches} from './floor.mjs'
import {CABINET_REGISTRY} from './cabinet-registry.mjs'
export const SCALE_FACTORS = Object.freeze({ small: 0.82, medium: 1.0, large: 1.28 })
export const AVATAR_RADIUS_RATIO = Object.freeze({ small: 0.29 / 0.35, medium: 1, large: 0.45 / 0.35 })
export const SOCCER_GATE_SPEED_FACTOR = 0.72
export const MAX_SUBSTEPS = 256
export const WALK_SPEED = 155
export const RUN_SPEED = 278
export const SPRINT_SPEED = 380
export const SPRINT_HOLD_SEC = 1.1
export const SPRINT_ACCEL = 220
export const SPRINT_DECEL = 420
export const SPRINT_TURN_RATE = 2.6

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

const hasPosition = p => Number.isFinite(p?.x) && Number.isFinite(p?.y)

// Prevent triggering Sit from behind a chair/couch backrest. Chairs without an
// explicit facing stay approach-neutral for legacy furniture compatibility.
export function canSitFrom(actor, chair) {
  if (!hasPosition(actor) || !hasPosition(chair)) return false
  const hw = Number.isFinite(chair.w) ? chair.w / 2 : 0
  const hh = Number.isFinite(chair.h) ? chair.h / 2 : 0
  switch (chair.facing) {
    case 's': return actor.y >= chair.y - hh + 2
    case 'n': return actor.y <= chair.y + hh - 2
    case 'e': return actor.x >= chair.x - hw + 2
    case 'w': return actor.x <= chair.x + hw - 2
    default: return true
  }
}

export function near(p, objects) {
  if (!p || !Number.isFinite(p.x) || !Number.isFinite(p.y) || !Array.isArray(objects)) return undefined
  let best, range = 86
  for (const o of objects) {
    if (!o || !o.label || o.kind === 'wall') continue
    if (!Number.isFinite(o.x) || !Number.isFinite(o.y)) continue
    if (o.kind === 'chair' && !canSitFrom(p, o)) continue
    const d = gap(p, o)
    const maxRange = o.kind === 'gate' ? 64 : 86
    if (d >= maxRange || d >= range) continue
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
  let stride = 0, air = 0, fall = 0, seated = null, perch = null, jumpingFast = false, jumpRun = false, pendingTakeoff = false
  let vx = 0, vy = 0, coasting = false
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
    if (air || fall || !chairAt(p, [o]) || !canSitFrom(p, o)) return
    seated = o; perch = null; vx = 0; vy = 0; coasting = false
    p.moving = false; p.emote = 'sit'
    p.facing = o.facing || 's'
    p.seat = o.facing ? { x: o.x, y: o.y, facing: o.facing } : { x: o.x, y: o.y }
  }
  function stand() {
    if (!seated) return
    p.emote = ''; delete p.seat; seated = null
  }
  function trip() {
    // An impact ends the jump. Never resume a half-finished arc on recovery.
    air = 0; fall = .72; perch = null; pendingTakeoff = false; jumpRun = false; jumpingFast = false
    vx = 0; vy = 0; coasting = false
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
      vx = 0; vy = 0; coasting = false
      if (!fall) p.emote = ''
      return
    }
    const list = Array.isArray(objects) ? objects : []
    const inX = Number.isFinite(input?.x) ? input.x : 0
    const inY = Number.isFinite(input?.y) ? input.y : 0
    const inMag = Math.hypot(inX, inY)
    const wantsFast = Boolean(input?.fast || input?.sprint)
    const explicitSprint = Boolean(input?.sprint)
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
      jumpRun = Boolean(jumpingFast && wantsFast && inMag > 0.1)
    }
    const airborne = air > 0
    const effectiveFast = airborne ? jumpRun : wantsFast
    const inOpenGate = !airborne && list.some(o => o && o.kind === 'gate' && !o.solid && gap(p, o) < r)
    const gateScale = inOpenGate ? SOCCER_GATE_SPEED_FACTOR : 1
    if (!Number.isFinite(vx) || !Number.isFinite(vy)) { vx = 0; vy = 0 }
    let curSpeed = Math.hypot(vx, vy)
    const wantsSprint = !inOpenGate && (
      (explicitSprint && inMag > 0.1) ||
      (airborne && curSpeed > RUN_SPEED + 1)
    )
    const inputLength = Math.hypot(x, y)
    const length = Math.max(1, inputLength)
    const hasDir = inputLength > 1e-6
    const desiredVx = (x / length) * (effectiveFast ? RUN_SPEED : WALK_SPEED) * gateScale
    const desiredVy = (y / length) * (effectiveFast ? RUN_SPEED : WALK_SPEED) * gateScale
    let stepVx = desiredVx, stepVy = desiredVy
    if (safeDt > 0) {
      if (wantsSprint && !airborne) {
        coasting = true
        const desiredAngle = Math.atan2(y, x)
        if (curSpeed > RUN_SPEED + 1) {
          const curAngle = Math.atan2(vy, vx)
          const diff = Math.atan2(Math.sin(desiredAngle - curAngle), Math.cos(desiredAngle - curAngle))
          const maxTurn = SPRINT_TURN_RATE * safeDt
          const nextAngle = curAngle + Math.max(-maxTurn, Math.min(maxTurn, diff))
          const hardVeer = Math.abs(diff) > Math.PI * 0.6
          const nextSpeed = hardVeer
            ? Math.max(RUN_SPEED, curSpeed - SPRINT_DECEL * 0.6 * safeDt)
            : Math.min(SPRINT_SPEED, curSpeed + SPRINT_ACCEL * safeDt)
          vx = Math.cos(nextAngle) * nextSpeed
          vy = Math.sin(nextAngle) * nextSpeed
        } else {
          const nextSpeed = Math.min(SPRINT_SPEED, Math.max(curSpeed, RUN_SPEED) + SPRINT_ACCEL * safeDt)
          vx = Math.cos(desiredAngle) * nextSpeed
          vy = Math.sin(desiredAngle) * nextSpeed
        }
        stepVx = vx; stepVy = vy
      } else if (airborne && curSpeed > RUN_SPEED + 1) {
        stepVx = vx; stepVy = vy
      } else if (curSpeed > RUN_SPEED + 1) {
        coasting = true
        const curAngle = Math.atan2(vy, vx)
        if (inMag > 0.05 && hasDir) {
          const desiredAngle = Math.atan2(y, x)
          const diff = Math.atan2(Math.sin(desiredAngle - curAngle), Math.cos(desiredAngle - curAngle))
          const maxTurn = SPRINT_TURN_RATE * safeDt
          const nextAngle = curAngle + Math.max(-maxTurn, Math.min(maxTurn, diff))
          const target = (effectiveFast ? RUN_SPEED : WALK_SPEED) * gateScale
          const nextSpeed = Math.max(target, curSpeed - SPRINT_DECEL * safeDt)
          vx = Math.cos(nextAngle) * nextSpeed
          vy = Math.sin(nextAngle) * nextSpeed
        } else {
          const nextSpeed = Math.max(0, curSpeed - SPRINT_DECEL * 1.5 * safeDt)
          vx = Math.cos(curAngle) * nextSpeed
          vy = Math.sin(curAngle) * nextSpeed
        }
        if (Math.hypot(vx, vy) <= RUN_SPEED) {
          if (inMag <= 0.05) {
            if (Math.hypot(vx, vy) <= 1) { vx = 0; vy = 0; coasting = false }
          } else {
            coasting = false
          }
        }
        stepVx = vx; stepVy = vy
      } else if (coasting && inMag <= 0.05) {
        const nextSpeed = Math.max(0, curSpeed - SPRINT_DECEL * 1.5 * safeDt)
        if (nextSpeed <= 1) {
          vx = 0; vy = 0; coasting = false
        } else {
          const curAngle = Math.atan2(vy, vx)
          vx = Math.cos(curAngle) * nextSpeed
          vy = Math.sin(curAngle) * nextSpeed
        }
        stepVx = vx; stepVy = vy
      } else {
        coasting = false
        vx = stepVx; vy = stepVy
      }
    }
    air = Math.max(0, air - safeDt)
    p.jump = air ? Math.sin(air / .54 * Math.PI) * 58 : 0
    const oldX = p.x, oldY = p.y
    const totalDx = stepVx * safeDt, totalDy = stepVy * safeDt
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
        const hitBounds =
          (q.y < 220 && (q.x < -WAREHOUSE_HALF_W + 20 || q.x > WAREHOUSE_W * 2147483647 || q.y < -WAREHOUSE_H * 2147483647 || (q.y > 195 && Math.abs(q.x) > 49))) ||
          (q.y >= 220 && (
            (q.x <= -60 && q.y <= 1852 && readState('arcade', false) && !(p.x > -72 && q.x > p.x)) ||
            (q.x >= 828 && q.y <= 1312 && readState('den', false) && !(p.x < 840 && q.x < p.x))
          )) ||
          (q.y >= 220 && (q.x < -1440 || q.x > 3052 || q.y > 5316))
        // Cancel only the blocked component so a held stick slides along
        // walls and furniture without storing momentum or disabling controls.
        if (hitBounds) {
          if (axis === 'x') vx = 0
          else vy = 0
          continue
        }
        let blocked = false
        for (const o of list) {
          if (!o) continue
          if (o.kind === 'net') {
            const field = pitches.find(f =>
              Math.abs(o.x - f.x) <= f.w / 2 + 55 && Math.abs(o.y - f.y) <= f.h / 2 + 55
            )
            if (!field) continue
            const dir = Math.sign(o.x - field.x)
            const panels = [
              { x: o.x + dir * o.w / 2, y: o.y, w: 4, h: o.h },
              { x: o.x, y: o.y - o.h / 2, w: o.w, h: 4 },
              { x: o.x, y: o.y + o.h / 2, w: o.w, h: 4 },
            ]
            for (const panel of panels) {
              if (gap(q, panel) >= r) continue
              const inside = gap(p, panel) < r
              if (!inside || gap(q, panel) <= gap(p, panel)) {
                blocked = true
                break
              }
            }
            if (blocked) break
            continue
          }
          if (!o.solid || gap(q, o) >= r) continue
          const inside = gap(p, o) < r
          if (o.kind === 'chair' && (inside || p.jump > 18)) continue
          if (o.surfaceHeight && (inside || p.jump >= o.surfaceHeight)) continue
          if (o.kind === 'rail' || o.kind === 'gate') {
            if (inside || p.jump > 32) continue
            // Low rail/gate impact while running or sprinting trips.
            if (air && (jumpRun || wantsFast) && Math.abs(delta) > 0) {
              p.x = stepStartX
              p.y = stepStartY
              trip()
              tripped = true
              break
            }
          }
          if (!inside || gap(q, o) <= gap(p, o)) {
            blocked = true
            break
          }
        }
        if (tripped) break
        if (!blocked) p[axis] = q[axis]
        else if (axis === 'x') vx = 0
        else vy = 0
      }
      if (tripped) break
    }
    if (tripped) return
    // Advance the local walk cycle from distance actually travelled. A
    // blocked stick or a dropped render frame must not skate the feet.
    const travelled = Math.hypot(p.x - oldX, p.y - oldY)
    p.moving = safeDt > 0 && travelled > safeDt
    if (!airborne && travelled > 0) stride = (stride + travelled / 84) % 1
    // A restored sit emote without internal seat state must not suppress
    // the walking pose while the avatar is actually travelling (#37162).
    if (p.moving && !seated && p.emote === 'sit') { p.emote = ''; delete p.seat }
    if (p.moving) {
      const mag = Math.hypot(vx, vy)
      const faceDir = mag > RUN_SPEED + 1 ? vx / mag : x
      const vertDir = mag > RUN_SPEED + 1 ? vy / mag : y
      if (Math.abs(faceDir) > .15) p.face = Math.sign(faceDir)
      if (vertDir < -.35 && Math.abs(vertDir) >= Math.abs(faceDir)) p.facing = 'n'
      else if (vertDir > .35 && Math.abs(vertDir) >= Math.abs(faceDir)) p.facing = 's'
      else if (Math.abs(faceDir) > .15) p.facing = faceDir < 0 ? 'w' : 'e'
    }
    // Feet can land on a low tabletop, then walk off either edge. A
    // grounded approach still collides with the base, even at full sprint.
    for (const o of list) {
      if (o?.surfaceHeight && o.solid && gap(p, o) < r)
        p.jump = Math.max(p.jump, o.surfaceHeight)
    }
    // Resolve balance once per landing, on the first actual movement.
    // A held direction or drink-induced sway can be moving on touchdown.
    if (airborne && !air) perch = list.find(o => o && o.solid && o.kind === 'chair' && gap(p, o) < r)
    if (perch && p.moving) {
      perch = null
      if (rollRandom() < .8 + buzz * .2) trip()
    }
  }
  return {
    step,
    jump,
    sit,
    stand,
    seat: () => seated,
    stride: () => stride,
    speed: () => Math.hypot(vx, vy),
    sprinting: () => Math.hypot(vx, vy) > RUN_SPEED + 1,
    resetMotion: () => { vx = 0; vy = 0; air = 0; fall = 0; perch = null; jumpRun = false; p.jump = 0; p.moving = false },
    rngSeed: () => rngSeed,
    simTimeSec: () => simTimeSec,
  }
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
const CATALOG_META_FIELDS = ['namespace','kind','vmFamily','systemId','origin','isVmHost','runtimeKind','programKind','package','placement','cabinetPlacement','surface','qualityScore','qualityTier','hasReplayOverlay','hasProgression','graphIntegrated','featured','verified','playable','degraded','cabinetIcon','genres','tags','category','primaryGenre','image','screenshot','demoGif','demoMp4','demoFrames','mediaTiers','licenseUrl']
const SAME_ORIGIN_LAUNCH_RE = /^\/try\/(?:(?:player|reach|live|haven|realms|sprites|services|platforms|runtimes|system|tables|crew|signal|flight|graph|peers|store|warehouse-sim)\/|#[a-z0-9-]+$|$)/
const UNSAFE_LAUNCH_CHARS_RE = /[\s\u0000-\u001f\u007f\\]/
const EXPLICIT_LAUNCH_CREDS_RE = /^https?:\/\/[^/?#]*@/i
const SAFE_SYSTEM_ID_RE = /^[a-z0-9][a-z0-9-]{0,63}$/

function resolveCatalogLaunch(o){
  const raw=typeof o?.launch==='string'?o.launch:''
  if(raw){
    if(raw.length>2048||UNSAFE_LAUNCH_CHARS_RE.test(raw)||raw.startsWith('//')||EXPLICIT_LAUNCH_CREDS_RE.test(raw))return null
    if(raw.startsWith('/')){
      const rawPath=raw.split(/[?#]/,1)[0]
      if(rawPath.includes('..'))return null
      let decodedRaw=rawPath
      for(let pass=0;pass<2;pass++){
        let next
        try{next=decodeURIComponent(decodedRaw)}catch{return null}
        if(next.includes('..')||UNSAFE_LAUNCH_CHARS_RE.test(next)||next.includes('//'))return null
        if(next===decodedRaw)break
        decodedRaw=next
      }
      let u
      try{
        u=new URL(raw,'https://example.invalid')
      }catch{return null}
      if(u.origin!=='https://example.invalid'||u.username||u.password)return null
      let decodedPath
      try{decodedPath=decodeURIComponent(u.pathname)}catch{return null}
      if(UNSAFE_LAUNCH_CHARS_RE.test(decodedPath)||decodedPath.includes('..'))return null
      if(SAME_ORIGIN_LAUNCH_RE.test(u.pathname))return raw
      return null
    }
    const isWebPublished=(typeof o.namespace==='string'&&o.namespace!==''&&o.namespace!=='id')||o.origin==='web'
    if(isWebPublished&&/^https:\/\//i.test(raw)){
      try{
        const u=new URL(raw)
        if(u.protocol==='https:'&&!u.username&&!u.password&&Boolean(u.hostname))return raw
      }catch{return null}
    }
    return null
  }
  if(o?.kind==='cartridge'&&typeof o.systemId==='string'&&SAFE_SYSTEM_ID_RE.test(o.systemId)){
    const slug=typeof o.cartridgeSlug==='string'&&o.cartridgeSlug.trim()?o.cartridgeSlug.trim():o.id
    return `/try/system/?system=${encodeURIComponent(o.systemId)}&cartridge=${encodeURIComponent(slug)}`
  }
  if(o?.package===true&&typeof o.id==='string'&&o.id){
    return `/try/store/?app=${encodeURIComponent(o.id)}`
  }
  return null
}
const CATEGORY_PRIMARY_GENRE = Object.freeze({
  game: 'arcade',
  tool: 'productivity',
  utility: 'utility',
  social: 'social',
  simulation: 'simulation',
  platform: 'platform',
  'arcade-action': 'arcade',
  'puzzle-logic': 'puzzle',
  'tabletop-cards': 'tabletop',
  simulations: 'simulation',
  'strategy-roguelikes': 'strategy',
  finance: 'calculator',
  'home-everyday': 'everyday-tool',
  'dev-electronics': 'dev-tool',
  'notes-productivity': 'productivity',
  'reference-tools': 'utility',
  'viewers-media': 'utility',
  platforms: 'platform',
  'cartridge-machine': 'programming',
  'cartridge-machines': 'programming',
  'fixture-subset': 'simulation',
  'examples-fixtures': 'simulation',
  tools: 'productivity',
  community: 'social',
})
const FALLBACK_GENRES = Object.freeze({
  rally: ['arcade', 'racing'],
  driftline: ['arcade', 'racing'],
  'aurora-reach': ['utility'],
  'sky-courier': ['arcade', 'strategy'],
  asteroids: ['arcade', 'action'],
  'comet-rally': ['arcade', 'action'],
  'cave-copter': ['arcade', 'action'],
  bricks: ['arcade', 'action'],
  'brass-darts': ['dice', 'push-your-luck'],
  'artillery-wind': ['arcade', 'strategy'],
  checkers: ['board', 'strategy'],
  chess: ['board', 'strategy'],
  backgammon: ['board', 'strategy'],
  bridge: ['card', 'tabletop'],
  battleship: ['board', 'strategy'],
  'crank-castle': ['puzzle', 'strategy'],
  'burrow-bell': ['roguelike', 'adventure'],
  'dockyard-dash': ['arcade', 'action'],
  'domino-topple': ['board', 'strategy'],
  'falling-sand-lab': ['simulation', 'sandbox'],
  garden: ['simulation', 'cozy'],
  freecell: ['card', 'tabletop'],
  'connect-four': ['board', 'strategy'],
  'ant-colony-sim': ['simulation', 'sandbox'],
})
function fallbackMeta(id){
  const genres=[...(FALLBACK_GENRES[id]||['arcade'])]
  return {
    primaryGenre: genres[0],
    genres,
    cabinetIcon: `/try/store/cabinet-icons/${id}.svg`,
  }
}
function derivePrimaryGenre(o){
  if(typeof o?.primaryGenre==='string'&&o.primaryGenre.trim())return o.primaryGenre.trim().toLowerCase()
  const firstGenre=Array.isArray(o?.genres)&&typeof o.genres[0]==='string'?o.genres[0].trim().toLowerCase():''
  if(firstGenre)return firstGenre
  const cat=typeof o?.category==='string'?o.category.trim().toLowerCase():''
  if(Object.hasOwn(CATEGORY_PRIMARY_GENRE,cat))return CATEGORY_PRIMARY_GENRE[cat]
  const kind=typeof o?.kind==='string'?o.kind.trim().toLowerCase():''
  return Object.hasOwn(CATEGORY_PRIMARY_GENRE,kind)?CATEGORY_PRIMARY_GENRE[kind]:'arcade'
}
const normKindToken=v=>typeof v==='string'?v.trim().toLowerCase().replace(/[\s_]+/g,'-'):''
const NON_GAME_KINDS=new Set(['fixture-subset','platform','fixture','id-roc-platform','roc-app-platform'])
const SEMANTIC_DUPLICATE_ALIASES=new Map([['chip-8','chip8']])
function isNonGameListing(o){
  return NON_GAME_KINDS.has(normKindToken(o.kind))||
    NON_GAME_KINDS.has(normKindToken(o.runtimeKind))||
    NON_GAME_KINDS.has(normKindToken(o.programKind))||
    NON_GAME_KINDS.has(normKindToken(o.category))
}
export function catalog(listings){
  const first='rally driftline aurora-reach sky-courier asteroids comet-rally cave-copter bricks brass-darts artillery-wind checkers chess backgammon bridge battleship crank-castle burrow-bell dockyard-dash domino-topple falling-sand-lab garden freecell connect-four ant-colony-sim'.split(' ')
  const items=new Map([['rally',{id:'rally',title:'Rally',...fallbackMeta('rally')}]])
  const rawList=Array.isArray(listings)?listings:[]
  const presentIds=new Set()
  for(const o of rawList){
    if(o&&typeof o==='object'&&!o.hidden&&typeof o.id==='string'&&o.id) presentIds.add(o.id)
  }
  for(const o of rawList){
    if(!o||typeof o!=='object'||o.hidden||typeof o.id!=='string'||!o.id||o.id==='rally'||o.id==='super')continue
    if(isNonGameListing(o))continue
    const canonicalAlias=SEMANTIC_DUPLICATE_ALIASES.get(o.id)
    if(canonicalAlias&&(presentIds.has(canonicalAlias)||o.id==='chip-8'))continue
    const launch=resolveCatalogLaunch(o)
    if(!launch)continue
    const item={id:o.id,title:o.title,launch}
    for(const field of CATALOG_META_FIELDS) if(o[field]!==undefined) item[field]=o[field]
    if(typeof item.primaryGenre!=='string'||!item.primaryGenre.trim()) item.primaryGenre=derivePrimaryGenre(o)
    items.set(o.id,item)
  }
  if(items.size===1)for(const id of first.slice(1)){
    const place={driftline:'live','aurora-reach':'reach','sky-courier':'haven'}[id]
    items.set(id,{id,title:id.replaceAll('-',' '),launch:place?'/try/'+place+'/':'/try/player/?app='+id,...fallbackMeta(id)})
  }
  // Immutable pinned order keeps every existing cabinet's registryIndex stable
  // even when other apps are added, hidden, or removed (no .filter(Boolean) index shift).
  const pinnedOrder=[...new Set([...first,...CABINET_REGISTRY])]
  const pinnedSet=new Set(pinnedOrder)
  const extras=[...items.keys()].filter(id=>!pinnedSet.has(id))
  const out=[]
  for(let i=0;i<pinnedOrder.length;i++){
    const entry=items.get(pinnedOrder[i])
    if(entry)out.push({...entry,registryIndex:i})
  }
  for(let j=0;j<extras.length;j++){
    const entry=items.get(extras[j])
    if(entry)out.push({...entry,registryIndex:pinnedOrder.length+j})
  }
  return out
}
