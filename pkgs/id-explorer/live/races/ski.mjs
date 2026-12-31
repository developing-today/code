import { clip, bend, say, findDrafting, sampleWake, updateAirborne, advanceRivals, checkGates } from './world.mjs'

// SkiFree-inspired downhill physics:
// - Gravity acceleration down the fall line
// - Carving edge angle & snow spray drag
// - Tuck aerodynamics for top speed
// - High-speed slalom slashing / skidding sheds speed (and edge-catch risk)
// - Ramps & wakes launch skier into air
// - Drafting behind other skiers helps
export function stepSki(s, dt, axis, action, brake) {
  const old = s.z
  const steer = clip(axis, -1, 1)
  const tuck = action && !brake
  s.edge += (steer - s.edge) * Math.min(1, dt * (tuck ? 4.5 : 7.2))
  s.tilt = s.edge
  s.energy = clip(s.energy + dt * (tuck ? -.05 : .08), 0, 1)

  const speedFrac = s.v / s.limit
  const highSpeedTurn = Math.abs(steer) > 0.72 && speedFrac > 0.78 && s.jump === 0
  s.slashing = highSpeedTurn || (brake && Math.abs(s.edge) > 0.35)
  s.spray = s.slashing ? clip(Math.abs(s.edge) * speedFrac, 0, 1) : 0

  // Drafting helps ski
  const draft = findDrafting(s, 28, 0.28)
  s.drafting = draft.active
  const draftBonus = draft.active ? 1 + 0.14 * draft.strength : 1

  // Gravity downhill + tuck aero + carve/slash drag
  const gravityAccel = 9.5 + s.stage * 0.9
  const carveDrag = Math.abs(s.edge) * (s.slashing ? 0.32 : 0.14)
  const tuckMult = tuck ? 1.26 : 1.0
  const max = s.limit * tuckMult * draftBonus * (1 - carveDrag * 0.45)
  const goal = brake ? max * 0.34 : max
  s.v += ((goal - s.v) * (brake ? 2.8 : 1.15) + gravityAccel * (tuck ? 0.32 : 0.18)) * dt
  s.v = clip(s.v, 0, s.limit * 1.48)

  // Carving edge force vs fall-line curve
  const force = bend(s, s.z) * speedFrac * speedFrac
  const targetVx = s.edge * (tuck ? 1.38 : 2.35) - force * 0.62
  s.vx += (targetVx - s.vx) * dt * (s.slashing ? 4.2 : 6.8)
  s.x += s.vx * dt
  s.z += s.v * dt

  // Edge catch spinout if slashing too hard off-balance at max speed
  if (s.slashing && Math.abs(s.edge) > 0.92 && speedFrac > 1.08 && s.spinout <= 0) {
    s.spinout = 0.55
    s.v *= 0.78
    say(s, 'Slash! Edge catch')
  }
  s.spinout = Math.max(0, s.spinout - dt)

  // Ramps and wakes launch skier into the air
  const wake = sampleWake(s)
  s.wakeEffect = wake
  if (s.jump === 0) {
    for (const ramp of s.ramps) {
      if (old < ramp.z && s.z >= ramp.z && Math.abs(s.x - ramp.x) < ramp.width) {
        s.vy = ramp.height
        s.airTricks++
        say(s, 'Big air!')
      }
    }
    if (wake > 0.55 && s.v > s.limit * 0.6 && s.vy === 0) {
      s.vy = 4.4 * wake
      s.airTricks++
      say(s, 'Wake launch!')
    }
  }
  updateAirborne(s, dt, 14)

  s.shield = Math.max(0, s.shield - dt)
  s.offTrack = Math.abs(s.x) > 1.0
  if (Math.abs(s.x) > 1.25) {
    s.x = Math.sign(s.x) * 1.25
    s.vx *= 0.2
    s.v *= 0.92
  } else if (s.offTrack) {
    // Deep powder slows skier without hard stop
    s.v *= Math.max(0.85, 1 - dt * 0.55)
  }

  advanceRivals(s, dt)
  checkGates(
    s,
    old,
    () => say(s, s.jump > 0.2 ? 'Air gate!' : 'Gate cleared'),
    () => { s.penalty += 3; say(s, 'Missed gate  +3 s') }
  )
  s.finished = s.z >= s.length
}
