import { clip, bend, say, findDrafting, sampleWake, updateAirborne, advanceRivals, checkGates } from './world.mjs'

// Powered Boat physics (Hydro Thunder / arcade powerboat):
// - Planing hull drag & bow pitch
// - Ramps launch boat into the air
// - Rocks deal damage and bounce/slow the boat
// - Hull-to-hull contact slows BOTH boats
// - Limited turbo gauge (charges slowly + pickups)
// - Limited drafting (small slipstream, disturbed water penalty)
export function stepPowerboat(s, dt, axis, action, brake) {
  const old = s.z
  const steer = clip(axis, -1, 1)
  s.tilt += (steer * 0.65 - s.tilt) * Math.min(1, dt * 4.2)

  // Limited turbo charges + gauge (burst activation consumes 1 charge from turboLeft)
  if (action && !s.turboActive && s.jump === 0 && s.energy > 0.08) {
    if (s.turboLeft > 0) {
      s.turboLeft = Math.max(0, s.turboLeft - 1)
      s.turboActive = true
      say(s, 'Turbo! (' + s.turboLeft + ' left)')
    } else if (!s.prev) {
      say(s, 'No turbo charges!')
    }
  }
  if (!action || s.energy <= 0.02 || s.jump > 0) {
    s.turboActive = false
  }
  s.prev = Boolean(action)
  const turbo = Boolean(s.turboActive)
  if (turbo) {
    s.energy = clip(s.energy - dt * 0.36, 0, 1)
  } else {
    s.energy = clip(s.energy + dt * 0.055, 0, 1)
  }

  // Limited drafting (modest prop-wash benefit minus chop)
  const draft = findDrafting(s, 22, 0.22)
  s.drafting = draft.active
  const draftMult = draft.active ? 1 + 0.045 * draft.strength : 1

  // Wake can launch powerboat into the air at high speed
  const wake = sampleWake(s)
  s.wakeEffect = wake
  if (s.jump === 0 && wake > 0.6 && s.v > s.limit * 0.68 && s.vy === 0) {
    s.vy = 5.4 * wake
    s.airTricks++
    say(s, 'Wake jump!')
  }

  // Planing hull drag (less drag at high speed while planing)
  const speedFrac = s.v / s.limit
  const planing = speedFrac > 0.55 ? 1.08 : 0.92
  const damageDrag = 1 - clip(s.damage * 0.06, 0, 0.25)
  const max = s.limit * (turbo ? 1.38 : 1.0) * draftMult * planing * damageDrag
  const goal = brake ? max * 0.28 : max
  const waterAccel = s.jump > 0 ? 0.3 : (brake ? 2.4 : 1.35)
  s.v += (goal - s.v) * dt * waterAccel

  const force = bend(s, s.z) * speedFrac * speedFrac
  const targetVx = steer * (s.jump > 0 ? 1.2 : 1.95) - force * 0.55
  s.vx += (targetVx - s.vx) * dt * (s.jump > 0 ? 1.5 : 3.6)
  s.x += s.vx * dt
  s.z += s.v * dt

  // Ramps launch boat into the air
  if (s.jump === 0) {
    for (const ramp of s.ramps) {
      if (old < ramp.z && s.z >= ramp.z && Math.abs(s.x - ramp.x) < ramp.width) {
        s.vy = ramp.height + (turbo ? 1.5 : 0)
        s.airTricks++
        say(s, 'Ramp launch!')
      }
    }
  }
  updateAirborne(s, dt, 15)

  // Turbo pickups
  for (const p of s.pickups) {
    if (!p.taken && Math.abs(s.z - p.z) < 6 && Math.abs(s.x - p.x) < 0.26) {
      p.taken = true
      s.energy = Math.min(1, s.energy + 0.45)
      s.turboLeft++
      say(s, 'Turbo pickup!')
    }
  }

  // Rocks: damage + bounce
  s.shield = Math.max(0, s.shield - dt)
  if (s.jump < 0.35 && !s.shield) {
    for (const rock of s.rocks) {
      if (Math.abs(s.z - rock.z) < 5 && Math.abs(s.x - rock.x) < rock.r + 0.14) {
        s.damage++
        s.v *= 0.45
        s.vx = -Math.sign(s.x - rock.x || 1) * 1.1
        s.shield = 1.0
        s.penalty += 1.5
        say(s, 'Rock hit!  +1.5 s')
        break
      }
    }
  }

  // Hull-to-hull slowdown touching other boats
  s.hullTouch = false
  advanceRivals(s, dt)
  for (const r of s.rivals) {
    if (s.jump < 0.4 && Math.abs(r.x - s.x) < 0.3 && Math.abs(r.z - s.z) < 5) {
      s.hullTouch = true
      s.v *= Math.max(0.75, 1 - dt * 1.8)
      r.z -= dt * 4.5
      s.x += Math.sign(s.x - r.x || 1) * dt * 0.9
      say(s, 'Hull bump!')
    }
  }

  if (Math.abs(s.x) > 1.06) {
    s.x = Math.sign(s.x) * 1.06
    s.vx *= 0.15
    s.v *= 0.94
  }

  checkGates(
    s,
    old,
    () => { s.energy = Math.min(1, s.energy + 0.12); say(s, 'Buoy cleared') },
    () => { s.penalty += 2; say(s, 'Missed buoy  +2 s') }
  )
  s.finished = s.z >= s.length
}
