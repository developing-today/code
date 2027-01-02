import { clip, bend, say, findDrafting, sampleWake, advanceRivals, checkGates } from './world.mjs'

// Pole Position-inspired racecar physics:
// - Tire grip vs lateral slip angle
// - Subtle chassis roll (max <= 0.04 rad visually; NOT boat lean)
// - Off-track driving ALLOWED with dirt/gravel slowdown & dust (NO hard wall clamp)
// - High-speed oversteer / spinout / skidding
// - Drafting behind rivals gives slipstream boost
// - Wake hurts cars (hydroplane drag & lateral grip loss)
export function stepRacecar(s, dt, axis, action, brake) {
  const old = s.z
  const steer = clip(axis, -1, 1)
  const boost = action && s.energy > 0
  s.energy = clip(s.energy + dt * (boost ? -.24 : action ? 0 : .09), 0, 1)

  // Subtle chassis roll — capped strictly <= 0.04
  const rollTarget = clip(steer * 0.036, -0.04, 0.04)
  s.tilt += (rollTarget - s.tilt) * Math.min(1, dt * 10)

  // Off-track driving allowed (dirt/gravel margin up to ±1.75)
  s.offTrack = Math.abs(s.x) > 0.96
  s.dust = s.offTrack ? clip(s.v / s.limit, 0, 1) : 0

  // Drafting helps cars
  const draft = findDrafting(s, 30, 0.25)
  s.drafting = draft.active
  const draftMult = draft.active ? 1 + 0.16 * draft.strength : 1

  // Wake hurts cars (hydroplane drag + loss of tire grip)
  const wake = sampleWake(s)
  s.wakeEffect = wake
  const wakeDrag = wake > 0 ? 1 - wake * 0.28 : 1
  const wakeGrip = wake > 0 ? 1 - wake * 0.42 : 1

  const speedFrac = s.v / s.limit
  const grip = (s.offTrack ? 0.56 : 1.0) * wakeGrip

  // High-speed oversteer / skidding / spinout
  const force = bend(s, s.z) * speedFrac * speedFrac
  const lateralDemand = Math.abs(steer * speedFrac) + Math.abs(force) * 0.45
  if (lateralDemand > grip * 1.18 && speedFrac > 0.72) {
    s.slip = clip(s.slip + dt * 2.2, 0, 1)
    if (s.slip > 0.85 && s.spinout <= 0) {
      s.spinout = 0.7
      s.v *= 0.72
      say(s, 'Oversteer! Spinout')
    }
  } else {
    s.slip = clip(s.slip - dt * 2.8, 0, 1)
  }
  s.spinout = Math.max(0, s.spinout - dt)
  s.slashing = s.slip > 0.35

  const offTrackMult = s.offTrack ? 0.62 : 1.0
  const max = s.limit * (boost ? 1.33 : 1) * draftMult * wakeDrag * offTrackMult
  const goal = brake ? max * 0.34 : max * (s.slip > 0.4 ? 0.84 : 1)
  s.v += (goal - s.v) * dt * (brake ? 3.4 : s.offTrack ? 1.6 : 1.45)

  const spinPush = s.spinout > 0 ? Math.sin(s.t * 14) * 0.9 : 0
  const targetVx = steer * (2.15 + s.slip * 0.65) - force * (0.78 + s.slip * 0.45) + spinPush
  s.vx += (targetVx - s.vx) * dt * (grip * 8.2)
  s.x += s.vx * dt
  // Soft outer safety barrier far beyond gravel shoulder (no tight hard clamp at 1.06)
  if (Math.abs(s.x) > 1.75) {
    s.x = Math.sign(s.x) * 1.75
    s.vx *= -0.15
    s.v *= 0.82
  }
  s.z += s.v * dt

  s.shield = Math.max(0, s.shield - dt)
  checkGates(
    s,
    old,
    () => { s.energy = Math.min(1, s.energy + 0.18); say(s, 'Charge +18%') },
    () => {}
  )

  advanceRivals(s, dt)
  for (const r of s.rivals) {
    if (!s.shield && Math.abs(r.x - s.x) < 0.29 && Math.abs(r.z - s.z) < 4) {
      s.v *= 0.48
      s.shield = 1.2
      say(s, 'Contact')
    }
  }
  s.finished = s.z >= s.length
}
