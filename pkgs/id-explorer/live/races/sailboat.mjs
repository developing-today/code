import { clip, bend, say, findDrafting, sampleWake, advanceRivals, checkGates } from './world.mjs'

// Sailboat physics (Regatta / Windward):
// - True tacking & apparent wind polar curve:
//   * No-go zone directly upwind (~±40°)
//   * Beam reach fastest (~90° to wind)
//   * Running downwind moderate
// - Heel/lean angle driven by wind pressure & sail trim
// - Drafting hurts sailboat (wind shadow / dirty air slows boat)
// - Surfing wakes gives a downhill speed boost!
export function stepSailboat(s, dt, axis, action, brake) {
  const old = s.z
  const steer = clip(axis, -1, 1)
  s.wind = 0.68 * Math.sin(s.z / 83 + s.stage)
  s.windAngle = s.wind * Math.PI * 0.45

  // Heading angle relative to course center (-1..1 rad)
  s.heading += (steer * 0.85 - s.heading) * Math.min(1, dt * 3.1)
  const relWind = Math.abs(s.heading - s.windAngle)
  const noGoLimit = (40 * Math.PI) / 180
  s.inNoGo = relWind < noGoLimit

  // Track tack switches
  const curTack = s.heading >= s.windAngle ? 1 : -1
  s.tacking = curTack !== s.prevTack
  if (s.tacking && s.v > s.limit * 0.4) {
    say(s, 'Tacking!')
  }
  s.prevTack = curTack

  // Polar curve: dead upwind stalls (0.28), beam reach fastest (1.16), downwind (0.88)
  const polar = s.inNoGo
    ? 0.28 + 0.35 * (relWind / noGoLimit)
    : 0.72 + 0.44 * Math.sin(clip(relWind, noGoLimit, Math.PI))
  const trimTarget = action ? 1.0 : 0.72
  s.sailTrim += (trimTarget - s.sailTrim) * Math.min(1, dt * 3.5)

  // Wind pressure drives heel / lean angle
  const heelTarget = clip((s.wind - s.heading * 0.4) * (0.65 + s.sailTrim * 0.35), -0.95, 0.95)
  s.heel += (heelTarget - s.heel) * Math.min(1, dt * 2.9)
  s.tilt = s.heel

  // Drafting HURTS sailboat (wind shadow / dirty air)
  const draft = findDrafting(s, 30, 0.28)
  s.drafting = draft.active
  const shadowPenalty = draft.active ? 1 - 0.24 * draft.strength : 1

  // Surfing a wake gives sailboats a downhill speed boost!
  const wake = sampleWake(s)
  s.wakeEffect = wake
  const wakeSurfBoost = wake > 0 ? 1 + wake * 0.22 : 1
  if (wake > 0.5 && s.t > s.until) {
    say(s, 'Surfing wake!')
  }

  const max = s.limit * polar * (0.68 + 0.32 * s.sailTrim) * shadowPenalty * wakeSurfBoost
  const goal = brake ? max * 0.32 : max
  s.v += (goal - s.v) * dt * (brake ? 2.4 : 1.05)

  const drift = s.wind * 0.48 + bend(s, s.z) * 0.14
  const targetVx = steer * 1.9 - drift
  s.vx += (targetVx - s.vx) * dt * 3.4
  s.x += s.vx * dt
  s.z += s.v * dt

  if (Math.abs(s.x) > 1.06) {
    s.x = Math.sign(s.x) * 1.06
    s.vx *= 0.15
    s.v *= 0.95
  }

  s.windShadow = {
    x: s.x,
    z: s.z,
    wind: s.wind,
    windAngle: s.windAngle,
    range: 34,
    halfWidth: 0.34,
    strength: 0.32 + 0.14 * s.sailTrim
  }

  s.shield = Math.max(0, s.shield - dt)
  advanceRivals(s, dt)
  checkGates(
    s,
    old,
    () => say(s, s.inNoGo ? 'Buoy (in irons)' : 'Buoy cleared'),
    () => { s.penalty += 3; say(s, 'Missed buoy  +3 s') }
  )
  s.finished = s.z >= s.length
}
