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
    i,
    wakeStrength: powerboat ? 1.0 : boat ? 0.65 : ski ? 0.45 : 0.35
  }))
  const ramps = (ski || powerboat || car)
    ? Array.from({ length: 5 + stage }, (_, i) => ({
        z: 110 + i * (length - 200) / (5 + stage),
        x: .42 * Math.cos(i * 2.1 + stage),
        width: powerboat ? .28 : .24,
        height: powerboat ? 7.2 : 6.4
      }))
    : []
  const rocks = powerboat
    ? Array.from({ length: 7 + stage * 2 }, (_, i) => ({
        z: 95 + i * (length - 160) / (7 + stage * 2),
        x: .72 * Math.sin(i * 2.7 + stage * 1.3),
        r: .16
      }))
    : []
  const wakes = (powerboat || boat || car || ski)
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
    gates, rivals, ramps, rocks, wakes, pickups,
    z: 0, x: 0, vx: 0, v: 0, t: 0, penalty: 0,
    hits: 0, energy: 1, jump: 0, vy: 0, prev: false,
    wind: 0, windAngle: 0, heading: 0, sailTrim: 0.7,
    heel: 0, tilt: 0, slip: 0, edge: 0, spinout: 0,
    offTrack: false, slashing: false, drafting: false,
    wakeEffect: 0, hullTouch: false, turboLeft: 3, damage: 0,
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
  for (const r of s.rivals) {
    r.z += r.speed * dt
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
