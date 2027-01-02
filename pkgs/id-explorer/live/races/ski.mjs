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

  // Ramps, moguls, and wakes launch skier into the air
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
    for (const mogul of s.moguls || []) {
      if (old < mogul.z && s.z >= mogul.z && Math.abs(s.x - mogul.x) < mogul.r + 0.1) {
        s.vy = Math.max(s.vy, 4.2 + speedFrac * 1.8)
        s.airTricks++
        say(s, 'Mogul hop!')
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

  // SkiFree on-slope obstacles: stumps (jumpable), rocks, and trees
  if (!s.shield) {
    let crashed = false
    if (s.jump < 0.25) {
      for (const stump of s.stumps || []) {
        if (Math.abs(s.z - stump.z) < 3.5 && Math.abs(s.x - stump.x) < stump.r + 0.1) {
          stump.hit = true
          s.damage++
          s.spinout = 0.5
          s.v *= 0.48
          s.shield = 0.9
          s.penalty += 1.5
          say(s, 'Stump tumble!  +1.5 s')
          crashed = true
          break
        }
      }
    }
    if (!crashed && s.jump < 0.35) {
      for (const rock of s.rocks || []) {
        if (Math.abs(s.z - rock.z) < 3.8 && Math.abs(s.x - rock.x) < rock.r + 0.1) {
          rock.hit = true
          s.damage++
          s.spinout = 0.6
          s.v *= 0.42
          s.shield = 1.0
          s.penalty += 2
          say(s, 'Rock crash!  +2 s')
          crashed = true
          break
        }
      }
    }
    if (!crashed && s.jump < 0.75) {
      for (const tree of s.trees || []) {
        if (Math.abs(s.z - tree.z) < 3.8 && Math.abs(s.x - tree.x) < tree.r + 0.1) {
          tree.hit = true
          s.damage++
          s.spinout = 0.65
          s.v *= 0.38
          s.shield = 1.1
          s.penalty += 2.5
          say(s, 'Tree crash!  +2.5 s')
          break
        }
      }
    }
  }

  // Escalating SkiFree Yeti chaser past 65% of the course (and earlier/faster on stage 2/3)
  if (s.yeti) {
    if (!s.yeti.active && s.z >= s.yeti.triggerZ) {
      s.yeti.active = true
      s.yeti.z = Math.max(0, s.z - 42)
      s.yeti.x = s.x
      say(s, 'YETI! Tuck & carve!')
    }
    if (s.yeti.active) {
      const progress = clip((s.z - s.yeti.triggerZ) / Math.max(1, s.length - s.yeti.triggerZ), 0, 1)
      const airEvade = s.jump > 0.35 ? 0.82 : 1.0
      const chaseSpeed = s.yeti.speed * (1 + 0.12 * progress) * airEvade
      s.yeti.z += chaseSpeed * dt
      s.yeti.x += clip(s.x - s.yeti.x, -1, 1) * dt * (1.25 + s.stage * 0.2)
      if (!s.shield && s.jump < 0.45 && Math.abs(s.yeti.z - s.z) < 4.5 && Math.abs(s.yeti.x - s.x) < 0.24) {
        s.yeti.caught = true
        s.damage++
        s.penalty += 4
        s.v *= 0.4
        s.shield = 1.6
        s.yeti.z = Math.max(0, s.z - 28)
        say(s, 'Yeti grab!  +4 s')
      }
    }
  }

  s.offTrack = Math.abs(s.x) > 0.92
  if (Math.abs(s.x) > 1.06) {
    s.x = Math.sign(s.x) * 1.06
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
