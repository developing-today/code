import { events, clip, bend, createWorld, say, updateAirborne, checkGates, result } from './world.mjs'
import { stepSki } from './ski.mjs'
import { stepRacecar } from './racecar.mjs'
import { stepPowerboat } from './powerboat.mjs'
import { stepSailboat } from './sailboat.mjs'

export { events, clip, bend, result }

export function race(id, stage = 1) {
  return createWorld(id, stage)
}

function stepBall(s, dt, axis, action, brake) {
  const old = s.z
  const steer = clip(axis, -1, 1)
  s.tilt += (steer - s.tilt) * Math.min(1, dt * 8)
  if (action && !s.prev && s.jump === 0) s.vy = 6.5
  s.prev = action
  updateAirborne(s, dt, 16)
  const goal = brake ? s.limit * .38 : s.limit * (Math.abs(s.x) > .96 ? .49 : 1)
  s.v += (goal - s.v) * dt * (brake ? 3 : 1.3)
  const force = bend(s, s.z) * (s.v / s.limit) ** 2
  const target = s.tilt * 2.05 - force * .75
  s.vx += (target - s.vx) * dt * 3
  s.x += s.vx * dt
  s.z += s.v * dt
  s.shield = Math.max(0, s.shield - dt)
  const fall = () => {
    s.v *= .38; s.penalty += 2; s.shield = 1; s.x = 0; s.vx = 0; s.jump = 0; s.vy = 0; say(s, 'Recovery  +2 s')
  }
  if (Math.abs(s.x) > 1.06) fall()
  checkGates(
    s,
    old,
    () => say(s, 'Clean jump'),
    () => { if (!s.shield) fall() }
  )
  s.finished = s.z >= s.length
}

export function step(s, dt, axis, action, brake) {
  if (s.finished) return
  s.t += dt
  if (s.ski) return stepSki(s, dt, axis, action, brake)
  if (s.powerboat) return stepPowerboat(s, dt, axis, action, brake)
  if (s.boat) return stepSailboat(s, dt, axis, action, brake)
  if (s.ball) return stepBall(s, dt, axis, action, brake)
  return stepRacecar(s, dt, axis, action, brake)
}
