export const events = {
  'summit-circuit': ['Summit Circuit', 'Pole Position mountain pass. Off-track gravel slows you—draft rivals, hold Boost, watch high-speed oversteer.', 'Boost'],
  'powder-gates': ['Powder Gates', 'SkiFree downhill slalom. Carve flags, tuck for speed, hit ramps for air, and watch edge-catch slashing.', 'Tuck'],
  'powerboat': ['Wake Thunder', 'Powered boat run. Hit ramps for air, dodge rocks, manage limited Turbo, and avoid hull-to-hull bumps.', 'Turbo'],
  windward: ['Windward', 'True tacking regatta. Avoid the ±40° upwind no-go zone, trim on the beam reach, surf wakes, dodge wind shadow.', 'Trim'],
  'skyline-roll': ['Skyline Roll', 'Balance on the elevated track. Jump the striped gaps and land on the road.', 'Jump']
}

export const clip = (a, l, h) => Math.max(l, Math.min(h, a))

export function bend(s, z) {
  const a = z / 95 + s.stage
  return (.74 * Math.sin(a) + .38 * Math.cos(1.47 * a)) * (s.stage + 2) / 4
}

export function createWorld(id, stage = 1) {
  const powerboat = id === 'powerboat'
  const boat = id === 'windward'
  const ski = id === 'powder-gates'
  const ball = id === 'skyline-roll'
  const car = !boat && !powerboat && !ski && !ball
  const length = 1100 + stage * 280
  const limit = car ? 52 : powerboat ? 44 : ski ? 38 : boat ? 29 : 35
  const gates = Array.from({ length: 14 + stage * 3 }, (_, i) => ({
    z: (i + 1) * length / (15 + stage * 3),
    x: .54 * Math.sin(i * 1.83 + stage),
    hit: null
  }))
  const rivals = Array.from({ length: 5 }, (_, i) => ({
    z: 24 + 24 * i,
    x: 0,
    speed: (powerboat ? 26 : 27) + i * 2.2 + stage * 1.6,
    speedMult: 1,
    shadowed: false,
    i,
    wakeStrength: powerboat ? 1.0 : boat ? 0.65 : ski ? 0.45 : 0.35
  }))
  const ramps = (ski || powerboat)
    ? Array.from({ length: 5 + stage }, (_, i) => ({
        z: 110 + i * (length - 200) / (5 + stage),
        x: .42 * Math.cos(i * 2.1 + stage),
        width: powerboat ? .28 : .24,
        height: powerboat ? 7.2 : 6.4
      }))
    : []
  const avoidGate = (z, x) => {
    for (const g of gates) {
      if (Math.abs(g.z - z) < 18 && Math.abs(g.x - x) < 0.34) {
        return clip(g.x >= 0 ? g.x - 0.48 : g.x + 0.48, -0.88, 0.88)
      }
    }
    return clip(x, -0.88, 0.88)
  }
  const rocks = powerboat
    ? Array.from({ length: 7 + stage * 2 }, (_, i) => ({
        z: 95 + i * (length - 160) / (7 + stage * 2),
        x: .72 * Math.sin(i * 2.7 + stage * 1.3),
        r: .16
      }))
    : ski
      ? Array.from({ length: 5 + stage * 2 }, (_, i) => {
          const z = 120 + i * (length - 200) / (5 + stage * 2)
          return { z, x: avoidGate(z, .68 * Math.sin(i * 2.9 + stage * 1.4)), r: .13, hit: false }
        })
      : []
  const trees = ski
    ? Array.from({ length: 10 + stage * 4 }, (_, i) => {
        const z = 80 + i * (length - 150) / (10 + stage * 4)
        return {
          z,
          x: avoidGate(z, .78 * Math.cos(i * 2.3 + stage * 1.1)),
          r: .12,
          kind: i % 3 === 0 ? 'dead' : 'pine',
          hit: false
        }
      })
    : []
  const stumps = ski
    ? Array.from({ length: 5 + stage * 2 }, (_, i) => {
        const z = 145 + i * (length - 230) / (5 + stage * 2)
        return { z, x: avoidGate(z, .62 * Math.sin(i * 3.1 + stage * 0.8)), r: .11, hit: false }
      })
    : []
  const moguls = ski
    ? Array.from({ length: 6 + stage * 2 }, (_, i) => ({
        z: 95 + i * (length - 180) / (6 + stage * 2),
        x: .58 * Math.cos(i * 1.9 + stage * 1.6),
        r: .18
      }))
    : []
  const yeti = ski
    ? {
        active: false,
        z: 0,
        x: 0,
        speed: limit * (1.02 + (stage - 1) * 0.08),
        caught: false,
        triggerZ: length * (stage === 1 ? 0.65 : stage === 2 ? 0.6 : 0.55)
      }
    : null
  const wakes = (powerboat || boat || ski)
    ? Array.from({ length: 4 + stage }, (_, i) => ({
        z: 160 + i * (length - 240) / (4 + stage),
        x: .38 * Math.sin(i * 1.7 + stage),
        width: .34,
        strength: 0.9
      }))
    : []
  const pickups = powerboat
    ? Array.from({ length: 4 + stage }, (_, i) => ({
        z: 140 + i * (length - 220) / (4 + stage),
        x: .52 * Math.cos(i * 1.9 + stage),
        taken: false
      }))
    : []
  return {
    id, stage, boat, powerboat, ski, ball, car, limit, length,
    gates, rivals, ramps, rocks, trees, stumps, moguls, yeti, wakes, pickups,
    z: 0, x: 0, vx: 0, v: 0, t: 0, penalty: 0,
    hits: 0, energy: 1, jump: 0, vy: 0, prev: false,
    wind: 0, windAngle: 0, heading: 0, sailTrim: 0.7, windShadow: null,
    heel: 0, tilt: 0, slip: 0, edge: 0, spinout: 0,
    offTrack: false, slashing: false, drafting: false,
    wakeEffect: 0, hullTouch: false, turboLeft: 3, turboActive: false, damage: 0,
    inNoGo: false, tacking: false, prevTack: 1, airTricks: 0,
    dust: 0, spray: 0, shield: 0, notice: '', until: 0, finished: false
  }
}

export function say(s, text) {
  s.notice = text
  s.until = s.t + .85
}

export function findDrafting(s, maxDist = 26, halfWidth = 0.24) {
  for (const r of s.rivals) {
    const dz = r.z - s.z
    if (dz > 3 && dz < maxDist && Math.abs(r.x - s.x) < halfWidth) {
      return { active: true, rival: r, strength: clip(1 - dz / maxDist, 0.15, 1) }
    }
  }
  return { active: false, rival: null, strength: 0 }
}

export function sampleWake(s) {
  let strength = 0
  for (const w of s.wakes || []) {
    if (Math.abs(s.z - w.z) < 12 && Math.abs(s.x - w.x) < w.width) {
      strength = Math.max(strength, w.strength)
    }
  }
  for (const r of s.rivals || []) {
    const dz = r.z - s.z
    if (dz > 4 && dz < 22 && Math.abs(s.x - r.x) < 0.22 + dz * 0.01) {
      strength = Math.max(strength, (r.wakeStrength || 0.5) * clip(1 - dz / 22, 0.2, 1))
    }
  }
  return strength
}

export function updateAirborne(s, dt, gravity = 16) {
  s.vy -= dt * gravity
  const wasAir = s.jump > 0
  s.jump = Math.max(0, s.jump + s.vy * dt)
  if (!s.jump) {
    s.vy = 0
    if (wasAir && s.airTricks > 0) {
      say(s, 'Clean landing!')
      s.airTricks = 0
    }
  }
}

export function advanceRivals(s, dt) {
  const ws = s.boat ? s.windShadow : null
  for (const r of s.rivals) {
    if (ws) {
      const dz = ws.z - r.z
      const shadowCenterX = ws.x - Math.sin(ws.windAngle) * Math.max(0, dz) * 0.012
      const coneHalf = ws.halfWidth + Math.max(0, dz) * 0.004
      const aheadShadow = dz > 1.5 && dz < ws.range && Math.abs(r.x - shadowCenterX) < coneHalf
      const abeamShadow = Math.abs(dz) <= 6 && Math.abs(ws.wind) > 0.15 &&
        Math.sign(ws.x - r.x) === Math.sign(ws.wind) && Math.abs(ws.x - r.x) < 0.38
      const shadowed = aheadShadow || abeamShadow
      r.shadowed = shadowed
      if (shadowed) {
        r.speedMult = clip((r.speedMult ?? 1) - dt * (1.2 + ws.strength), 0.56, 1)
      } else {
        r.speedMult = clip((r.speedMult ?? 1) + dt * 0.85, 0.56, 1)
      }
    } else {
      r.shadowed = false
      r.speedMult = 1
    }
    r.z += r.speed * (r.speedMult ?? 1) * dt
    r.x = .62 * Math.sin(r.i * 2.3 + r.z / 156)
  }
}

export function checkGates(s, old, onHit, onMiss) {
  for (const g of s.gates) {
    if (old < g.z && s.z >= g.z) {
      g.hit = s.ball ? s.jump > .24 : Math.abs(s.x - g.x) < .36
      if (g.hit) {
        s.hits++
        onHit(g)
      } else {
        onMiss(g)
      }
    }
  }
}

export function result(s) {
  const rank = 1 + s.rivals.filter(r => r.z >= s.length).length
  const time = s.t + s.penalty
  const target = s.length / s.limit * (s.boat ? 1.58 : s.powerboat ? 1.42 : 1.34) + 4
  const stars = (s.car || s.powerboat)
    ? (rank === 1 ? 3 : rank <= 3 ? 2 : 1)
    : (time < target && s.hits >= s.gates.length - 2 ? 3 : time < target + 12 ? 2 : 1)
  return { rank, time, target, stars, hits: s.hits, stage: s.stage }
}
