// 2D + Z Soccer Ball Physics across all open Hotel rooms + Warehouse,
// 4-net goal detection, raised FieldB walls (height = 1.1) & zero invisible air ceilings.
import {
  HOTEL_WIDTH,
  HOTEL_HEIGHT,
  aabbContains,
  circleIntersectsAabb,
  clamp,
  dist2D,
  facingToVector,
  resolveCircleAabb,
} from "./coords.mjs";
import { HOTEL_ROOMS, SOCCER_WALL_HEIGHT, canEnterRoom, roomAt } from "./topology.mjs";
import { avatarRadius } from "./physics.mjs";

export const BALL_RADIUS = 0.35;
export const BALL_GRAVITY = 24;
export const BALL_GROUND_FRICTION = 2.6;
export const BALL_AIR_DRAG = 0.35;
export const BALL_BOUNCE_RESTITUTION = 0.58;
export const BALL_WALL_RESTITUTION = 0.78;
export const KICK_SPEED = 11.5;
export const LOFT_VZ = 9.0;
export const MAX_BALL_SPEED = 200;
export const MAX_SUBSTEPS = 256;

function clampVelocityInPlace(obj, rawVx, rawVy) {
  const sx = Number.isFinite(rawVx) ? rawVx : 0;
  const sy = Number.isFinite(rawVy) ? rawVy : 0;
  const speed = Math.hypot(sx, sy);
  if (!Number.isFinite(speed)) {
    obj.vx = 0;
    obj.vy = 0;
    return;
  }
  if (speed > MAX_BALL_SPEED) {
    const scale = MAX_BALL_SPEED / speed;
    obj.vx = sx * scale;
    obj.vy = sy * scale;
    return;
  }
  obj.vx = sx;
  obj.vy = sy;
}

export function createBall(id = "ball-1", x = 40, y = 30, z = 0, overrides = {}) {
  const ov = overrides && typeof overrides === "object" ? overrides : {};
  const rawX = ov.x !== undefined ? ov.x : x;
  const rawY = ov.y !== undefined ? ov.y : y;
  const rawZ = ov.z !== undefined ? ov.z : z;
  const safeX = Number.isFinite(rawX) ? rawX : 40;
  const safeY = Number.isFinite(rawY) ? rawY : 30;
  const safeZ = Number.isFinite(rawZ) ? Math.max(0, rawZ) : 0;
  const vz = clamp(Number.isFinite(ov.vz) ? ov.vz : 0, -MAX_BALL_SPEED, MAX_BALL_SPEED);
  const ball = {
    ...ov,
    id: ov.id ?? id ?? "ball-1",
    x: safeX,
    y: safeY,
    z: safeZ,
    vx: 0,
    vy: 0,
    vz,
    room: typeof ov.room === "string" && ov.room.length > 0 ? ov.room : roomAt(safeX, safeY) ?? "BigRoom",
    lastKickerId: ov.lastKickerId ?? null,
    lastGoalNetId: ov.lastGoalNetId ?? null,
  };
  clampVelocityInPlace(ball, ov.vx, ov.vy);
  return ball;
}

export function kickBall(ball, avatar, opts = {}) {
  const safeBall = createBall(ball?.id ?? "ball-1", ball?.x, ball?.y, ball?.z, ball);
  if (!avatar || typeof avatar !== "object") {
    return { ball: safeBall, kicked: false };
  }
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const finitePositions =
    Number.isFinite(ball?.x) &&
    Number.isFinite(ball?.y) &&
    Number.isFinite(avatar.x) &&
    Number.isFinite(avatar.y);
  if (!safeOpts.force && !finitePositions) {
    return { ball: safeBall, kicked: false };
  }

  const ax = Number.isFinite(avatar.x) ? avatar.x : safeBall.x;
  const ay = Number.isFinite(avatar.y) ? avatar.y : safeBall.y;
  const az = Number.isFinite(avatar.z) ? Math.max(0, avatar.z) : 0;
  const maxRange = Number.isFinite(safeOpts.maxRange) ? safeOpts.maxRange : 1.65;
  const maxZDiff = Number.isFinite(safeOpts.maxZDiff) ? safeOpts.maxZDiff : 2.2;
  const dist = dist2D(safeBall.x, safeBall.y, ax, ay);
  const zDiff = Math.abs(safeBall.z - az);

  if (!safeOpts.force && (dist > maxRange || zDiff > maxZDiff)) {
    return { ball: safeBall, kicked: false };
  }

  let dirX;
  let dirY;
  if (Number.isFinite(safeOpts.dx) || Number.isFinite(safeOpts.dy)) {
    dirX = Number.isFinite(safeOpts.dx) ? safeOpts.dx : 0;
    dirY = Number.isFinite(safeOpts.dy) ? safeOpts.dy : 0;
  } else if (dist > 1e-4) {
    dirX = safeBall.x - ax;
    dirY = safeBall.y - ay;
  } else {
    const fv = facingToVector(avatar.facing);
    dirX = fv.x;
    dirY = fv.y;
  }

  const mag = Math.hypot(dirX, dirY);
  if (Number.isFinite(mag) && mag > 1e-6) {
    dirX /= mag;
    dirY /= mag;
  } else {
    dirX = 1;
    dirY = 0;
  }

  const rawSpeed = Number.isFinite(safeOpts.speed) ? safeOpts.speed : KICK_SPEED;
  const speed = clamp(rawSpeed, -MAX_BALL_SPEED, MAX_BALL_SPEED);
  const addVz = safeOpts.loft
    ? (Number.isFinite(safeOpts.vz) ? safeOpts.vz : LOFT_VZ)
    : (Number.isFinite(safeOpts.vz) ? safeOpts.vz : 0);
  const baseVz = safeBall.z > 0 ? Math.max(0, safeBall.vz) : 0;
  const nextVz = clamp(baseVz + addVz, -MAX_BALL_SPEED, MAX_BALL_SPEED);
  safeBall.vz = nextVz;
  safeBall.lastKickerId = avatar.id ?? null;
  clampVelocityInPlace(safeBall, dirX * speed, dirY * speed);

  return {
    ball: safeBall,
    kicked: true,
  };
}

function getObstacleHeight(c) {
  if (c.kind === "soccer_wall" || c.kind === "bumper_rail") {
    return Number.isFinite(c.height) ? c.height : SOCCER_WALL_HEIGHT;
  }
  if (Number.isFinite(c.height)) return c.height;
  return Infinity;
}

function stepSanitizedBallInPlace(next, topology, dt, events) {
  if (dt <= 0) return next;

  // Vertical ballistics with ground bounce (no invisible air ceilings!).
  if (next.z > 0 || next.vz !== 0) {
    next.vz = clamp(next.vz - BALL_GRAVITY * dt, -MAX_BALL_SPEED, MAX_BALL_SPEED);
    next.z = next.z + next.vz * dt;
    if (next.z <= 0) {
      next.z = 0;
      if (Math.abs(next.vz) > 1.2) {
        next.vz = clamp(-next.vz * BALL_BOUNCE_RESTITUTION, -MAX_BALL_SPEED, MAX_BALL_SPEED);
        events.push({ type: "bounce", ballId: next.id, x: next.x, y: next.y });
      } else {
        next.vz = 0;
      }
    }
  }

  // Ground vs air horizontal drag.
  if (next.vx !== 0 || next.vy !== 0) {
    const damp =
      next.z > 0.05 ? Math.exp(-BALL_AIR_DRAG * dt) : Math.exp(-BALL_GROUND_FRICTION * dt);
    clampVelocityInPlace(next, next.vx * damp, next.vy * damp);
    if (Math.hypot(next.vx, next.vy) < 0.03) {
      next.vx = 0;
      next.vy = 0;
    }
  }

  const colliders = topology?.getColliders ? topology.getColliders() : [];
  const nets = topology?.getNets ? topology.getNets() : [];

  const totalDx = next.vx * dt;
  const totalDy = next.vy * dt;
  const dist = Math.hypot(totalDx, totalDy);
  const steps = Number.isFinite(dist)
    ? Math.min(MAX_SUBSTEPS, Math.max(1, Math.ceil(dist / 0.12)))
    : 1;

  const subDt = dt / steps;
  for (let s = 0; s < steps; s++) {
    const prevX = next.x;
    const prevY = next.y;
    next.x += next.vx * subDt;
    next.y += next.vy * subDt;

    // Outer world bounds (Hotel + infinite Warehouse x >= 0, y <= 64).
    if (next.x - BALL_RADIUS < 0) {
      next.x = BALL_RADIUS;
      if (next.vx < 0) next.vx = -next.vx * BALL_WALL_RESTITUTION;
    }
    if (next.y >= 0) {
      if (next.x + BALL_RADIUS > HOTEL_WIDTH) {
        next.x = HOTEL_WIDTH - BALL_RADIUS;
        if (next.vx > 0) next.vx = -next.vx * BALL_WALL_RESTITUTION;
      }
      if (next.y + BALL_RADIUS > HOTEL_HEIGHT) {
        next.y = HOTEL_HEIGHT - BALL_RADIUS;
        if (next.vy > 0) next.vy = -next.vy * BALL_WALL_RESTITUTION;
      }
    }

    // Hard LockedRoom exclusion at ALL Z heights (0 tunneling).
    if (circleIntersectsAabb(next.x, next.y, BALL_RADIUS, HOTEL_ROOMS.LockedRoom)) {
      const res = resolveCircleAabb(next.x, next.y, BALL_RADIUS, HOTEL_ROOMS.LockedRoom);
      next.x = res.x;
      next.y = res.y;
      const dot = next.vx * res.nx + next.vy * res.ny;
      if (dot < 0) {
        next.vx -= (1 + BALL_WALL_RESTITUTION) * dot * res.nx;
        next.vy -= (1 + BALL_WALL_RESTITUTION) * dot * res.ny;
      }
    }

    // Collide against solid obstacles whose height >= ball.z.
    for (const c of colliders) {
      if (c.solid === false || c.kind === "net_panel") continue;
      const colHeight = getObstacleHeight(c);
      if (next.z > colHeight) continue;

      if (!circleIntersectsAabb(next.x, next.y, BALL_RADIUS, c)) continue;
      const res = resolveCircleAabb(next.x, next.y, BALL_RADIUS, c);
      if (!res.hit) continue;

      next.x = res.x;
      next.y = res.y;
      const dot = next.vx * res.nx + next.vy * res.ny;
      if (dot < 0) {
        next.vx -= (1 + BALL_WALL_RESTITUTION) * dot * res.nx;
        next.vy -= (1 + BALL_WALL_RESTITUTION) * dot * res.ny;
        events.push({
          type: "wall_bounce",
          ballId: next.id,
          wallId: c.id,
          kind: c.kind,
          x: next.x,
          y: next.y,
          z: next.z,
        });
      }
    }

    // Safety guard against entering LockedRoom.
    const curRoom = roomAt(next.x, next.y);
    if (curRoom && !canEnterRoom(curRoom)) {
      next.x = prevX;
      next.y = prevY;
      next.vx = -next.vx * BALL_WALL_RESTITUTION;
      next.vy = -next.vy * BALL_WALL_RESTITUTION;
    }

    // Check all 4 nets for goal scoring or rear-frame deflection.
    let insideAnyNet = null;
    for (const net of nets) {
      const netH = net.height ?? 1.5;
      if (next.z > netH) continue;
      if (!aabbContains(net, next.x, next.y)) continue;

      insideAnyNet = net.id;
      const enteredFromMouth =
        (net.goalDir < 0 && prevX >= net.x + net.w - 0.3 && next.vx <= 0) ||
        (net.goalDir > 0 && prevX <= net.x + 0.3 && next.vx >= 0) ||
        next.lastGoalNetId === net.id;

      if (!enteredFromMouth) {
        // Hit exterior back of net from outside field: bounce gently.
        next.x = prevX;
        next.y = prevY;
        next.vx = -next.vx * 0.45;
        next.vy = -next.vy * 0.45;
        insideAnyNet = null;
        break;
      }

      if (next.lastGoalNetId !== net.id) {
        next.lastGoalNetId = net.id;
        events.push({
          type: "goal",
          fieldId: net.fieldId,
          netId: net.id,
          ballId: next.id,
          scorerId: next.lastKickerId,
          x: next.x,
          y: next.y,
          z: next.z,
        });
      }

      // Soft net mesh backstop inside the net pocket.
      if (net.goalDir < 0 && next.x < net.x + BALL_RADIUS * 0.6) {
        next.x = net.x + BALL_RADIUS * 0.6;
        next.vx = Math.abs(next.vx) * 0.25;
      } else if (net.goalDir > 0 && next.x > net.x + net.w - BALL_RADIUS * 0.6) {
        next.x = net.x + net.w - BALL_RADIUS * 0.6;
        next.vx = -Math.abs(next.vx) * 0.25;
      }
      if (next.y < net.y + BALL_RADIUS * 0.4) {
        next.y = net.y + BALL_RADIUS * 0.4;
        next.vy = Math.abs(next.vy) * 0.3;
      } else if (next.y > net.y + net.h - BALL_RADIUS * 0.4) {
        next.y = net.y + net.h - BALL_RADIUS * 0.4;
        next.vy = -Math.abs(next.vy) * 0.3;
      }
      break;
    }

    if (!insideAnyNet) {
      next.lastGoalNetId = null;
    }
  }

  const nextRoom = roomAt(next.x, next.y);
  if (nextRoom && nextRoom !== next.room) {
    const prevRoom = next.room;
    next.room = nextRoom;
    events.push({
      type: "room_change",
      ballId: next.id,
      from: prevRoom,
      to: nextRoom,
    });
  }

  return next;
}

export function stepBall(ball, topology, dtSec = 1 / 60) {
  const dt = clamp(Number.isFinite(dtSec) ? dtSec : 0, 0, 0.1);
  const next = createBall(ball?.id ?? "ball-1", ball?.x, ball?.y, ball?.z, ball);
  const events = [];
  stepSanitizedBallInPlace(next, topology, dt, events);
  return { ball: next, events };
}

export function stepSoccerWorld(balls = [], avatars = [], topology, dtSec = 1 / 60) {
  const dt = clamp(Number.isFinite(dtSec) ? dtSec : 0, 0, 0.1);
  const events = [];
  const nextBalls = [];
  const ballList = Array.isArray(balls) ? balls : [];
  const avatarList = Array.isArray(avatars) ? avatars : [];

  for (const rawBall of ballList) {
    const b = createBall(rawBall?.id ?? "ball-1", rawBall?.x, rawBall?.y, rawBall?.z, rawBall);
    for (const a of avatarList) {
      if (!a || typeof a !== "object" || a.posture === "fall") continue;
      if (!Number.isFinite(a.x) || !Number.isFinite(a.y)) continue;
      const aZ = Number.isFinite(a.z) ? Math.max(0, a.z) : 0;
      if (b.z > 0.85 || aZ > 0.7) continue;
      const rA = avatarRadius(a.scaleClass);
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const dist = Math.hypot(dx, dy);
      const minDist = rA + BALL_RADIUS;
      if (dist < minDist) {
        const nx = dist > 1e-5 ? dx / dist : facingToVector(a.facing).x;
        const ny = dist > 1e-5 ? dy / dist : facingToVector(a.facing).y;
        b.x = a.x + nx * (minDist + 0.02);
        b.y = a.y + ny * (minDist + 0.02);
        const aVx = Number.isFinite(a.vx) ? a.vx : 0;
        const aVy = Number.isFinite(a.vy) ? a.vy : 0;
        const aSpeed = Math.hypot(aVx, aVy);
        const speed = clamp(
          Math.max(4.5, (Number.isFinite(aSpeed) ? aSpeed : 0) * 1.35),
          0,
          MAX_BALL_SPEED
        );
        b.vx = nx * speed;
        b.vy = ny * speed;
        b.lastKickerId = a.id ?? b.lastKickerId;
        events.push({
          type: "dribble",
          ballId: b.id,
          avatarId: a.id ?? null,
        });
      }
    }

    stepSanitizedBallInPlace(b, topology, dt, events);
    nextBalls.push(b);
  }

  return { balls: nextBalls, events };
}
