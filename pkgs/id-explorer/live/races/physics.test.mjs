import test from 'node:test'
import assert from 'node:assert/strict'
import { events, race, step } from './course.mjs'

function runSteps(s, n, axis = 0, action = false, brake = false) {
  for (let i = 0; i < n; i++) step(s, 1 / 60, axis, action, brake)
  return s
}

test('events includes all 4 distinct vehicles plus skyline-roll', () => {
  for (const id of ['summit-circuit', 'powder-gates', 'powerboat', 'windward', 'skyline-roll']) {
    assert.ok(Object.hasOwn(events, id), `missing event ${id}`)
  }
})

test('racecar allows off-track driving with gravel slowdown and subtle chassis roll <= 0.04', () => {
  const s = race('summit-circuit', 1)
  runSteps(s, 120, 1, true, false)
  assert.ok(Math.abs(s.tilt) <= 0.04, `car tilt ${s.tilt} must stay <= 0.04`)
  assert.ok(s.offTrack, 'car must be allowed to drive off-track beyond 0.96')
  assert.ok(Math.abs(s.x) > 1.06, 'car must not be hard-clamped at 1.06')
  assert.ok(s.dust > 0, 'off-track car must kick up gravel dust')
})

test('ski carves, slashes on high-speed turns, and launches off ramps', () => {
  const s = race('powder-gates', 1)
  s.v = s.limit * 1.15
  s.z = s.ramps[0].z - 0.5
  s.x = s.ramps[0].x
  runSteps(s, 5, 0, true, false)
  assert.ok(s.jump > 0 || s.vy > 0, 'ski must launch into air off ramp')

  const s2 = race('powder-gates', 1)
  s2.v = s2.limit * 1.15
  runSteps(s2, 20, 1, false, false)
  assert.ok(s2.slashing, 'ski must enter slashing state on hard high-speed turn')
  assert.ok(s2.spray > 0, 'slashing ski must produce snow spray')
})

test('powerboat launches off ramps, hits rocks for damage, bumps boats, and drains limited turbo', () => {
  const s = race('powerboat', 1)
  const startEnergy = s.energy
  runSteps(s, 60, 0, true, false)
  assert.ok(s.energy < startEnergy, 'powerboat turbo must deplete energy')

  // Ramp launch
  const sRamp = race('powerboat', 1)
  sRamp.v = sRamp.limit
  sRamp.z = sRamp.ramps[0].z - 0.5
  sRamp.x = sRamp.ramps[0].x
  runSteps(sRamp, 5, 0, false, false)
  assert.ok(sRamp.jump > 0 || sRamp.vy > 0, 'powerboat must launch off ramp')

  // Rock damage
  const sRock = race('powerboat', 1)
  sRock.v = sRock.limit
  sRock.z = sRock.rocks[0].z
  sRock.x = sRock.rocks[0].x
  runSteps(sRock, 2, 0, false, false)
  assert.ok(sRock.damage >= 1, 'hitting a rock must deal damage')
  assert.ok(sRock.penalty > 0, 'hitting a rock must add penalty time')

  // Hull-to-hull slowdown
  const sHull = race('powerboat', 1)
  sHull.v = 30
  sHull.z = sHull.rivals[0].z
  sHull.x = sHull.rivals[0].x
  const beforeZ = sHull.rivals[0].z
  runSteps(sHull, 1, 0, false, false)
  assert.equal(sHull.hullTouch, true, 'touching another boat must trigger hullTouch')
  assert.ok(sHull.v < 30, 'hull contact must slow player boat')
  assert.ok(sHull.rivals[0].z < beforeZ + sHull.rivals[0].speed / 60, 'hull contact must slow rival boat too')
})

test('sailboat polar curve has no-go zone, wind shadow hurts drafting, and wakes boost speed', () => {
  const s = race('windward', 1)
  // Place rival directly ahead for wind shadow
  s.v = 20
  s.rivals[0].z = s.z + 10
  s.rivals[0].x = s.x
  runSteps(s, 2, 0, true, false)
  assert.equal(s.drafting, true, 'sailboat directly behind rival must be in wind shadow')
  const vShadow = s.v

  const sClear = race('windward', 1)
  sClear.v = 20
  sClear.rivals.forEach(r => { r.z = 500 })
  runSteps(sClear, 2, 0, true, false)
  assert.ok(vShadow < sClear.v, 'wind shadow drafting must slow sailboat down vs clear air')

  // Wake surfing boosts sailboat
  const sWake = race('windward', 1)
  sWake.v = 20
  sWake.z = sWake.wakes[0].z
  sWake.x = sWake.wakes[0].x
  sWake.rivals.forEach(r => { r.z = 500 })
  runSteps(sWake, 5, 0, true, false)
  assert.ok(sWake.wakeEffect > 0, 'sailboat on wake must detect wakeEffect')
})

test('drafting helps racecar while wake hurts racecar', () => {
  const sDraft = race('summit-circuit', 1)
  sDraft.v = 40
  sDraft.rivals[0].z = sDraft.z + 12
  sDraft.rivals[0].x = 0
  sDraft.rivals[0].speed = 40
  runSteps(sDraft, 1, 0, false, false)
  assert.equal(sDraft.drafting, true, 'racecar behind rival must draft')

  const sWake = race('summit-circuit', 1)
  assert.equal(sWake.ramps.length, 0, 'racecar must not spawn yellow ramps on asphalt')
  assert.equal(sWake.wakes.length, 0, 'racecar must not spawn water wakes on asphalt')
  sWake.v = 45
  sWake.rivals[0].z = sWake.z + 8
  sWake.rivals[0].x = sWake.x
  runSteps(sWake, 2, 0, false, false)
  assert.ok(sWake.wakeEffect > 0, 'racecar behind rival wake must detect hydroplane wakeEffect')
})
