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

export function createBall(id = "ball-1", x = 40, y = 30, z = 0, overrides = {}) {
  return {
    id,
    x: Number.isFinite(x) ? x : 40,
    y: Number.isFinite(y) ? y : 30,
    z: Number.isFinite(z) ? Math.max(0, z) : 0,
    vx: Number.isFinite(overrides.vx) ? overrides.vx : 0,
    vy: Number.isFinite(overrides.vy) ? overrides.vy : 0,
    vz: Number.isFinite(overrides.vz) ? overrides.vz : 0,
    room: overrides.room ?? roomAt(x, y) ?? "BigRoom",
    lastKickerId: overrides.lastKickerId ?? null,
    lastGoalNetId: overrides.lastGoalNetId ?? null,
    ...overrides,
  };
}

export function kickBall(ball, avatar, opts = {}) {
  const maxRange = opts.maxRange ?? 1.65;
  const maxZDiff = opts.maxZDiff ?? 2.2;
  const dist = dist2D(ball.x, ball.y, avatar.x, avatar.y);
  const zDiff = Math.abs((ball.z ?? 0) - (avatar.z ?? 0));

  if (!opts.force && (dist > maxRange || zDiff > maxZDiff)) {
    return { ball, kicked: false };
  }

  let dirX;
  let dirY;
  if (Number.isFinite(opts.dx) || Number.isFinite(opts.dy)) {
    dirX = Number.isFinite(opts.dx) ? opts.dx : 0;
    dirY = Number.isFinite(opts.dy) ? opts.dy : 0;
  } else if (dist > 1e-4) {
    dirX = ball.x - avatar.x;
    dirY = ball.y - avatar.y;
  } else {
    const fv = facingToVector(avatar.facing);
    dirX = fv.x;
    dirY = fv.y;
  }

  const mag = Math.hypot(dirX, dirY);
  if (mag > 1e-6) {
    dirX /= mag;
    dirY /= mag;
  } else {
    dirX = 1;
    dirY = 0;
  }

  const speed = Number.isFinite(opts.speed) ? opts.speed : KICK_SPEED;
  const addVz = opts.loft ? (Number.isFinite(opts.vz) ? opts.vz : LOFT_VZ) : (opts.vz ?? 0);
  const nextVz = (ball.z > 0 ? Math.max(0, ball.vz ?? 0) : 0) + addVz;

  return {
    ball: {
      ...ball,
      vx: dirX * speed,
      vy: dirY * speed,
      vz: nextVz,
      lastKickerId: avatar.id ?? null,
    },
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

export function stepBall(ball, topology, dtSec = 1 / 60) {
  const dt = clamp(Number.isFinite(dtSec) ? dtSec : 0, 0, 0.1);
  const next = { ...ball };
  const events = [];

  if (dt <= 0) return { ball: next, events };

  // Vertical ballistics with ground bounce (no invisible air ceilings!).
  next.vz = (next.vz ?? 0) - BALL_GRAVITY * dt;
  next.z = (next.z ?? 0) + next.vz * dt;
  if (next.z <= 0) {
    next.z = 0;
    if (Math.abs(next.vz) > 1.2) {
      next.vz = -next.vz * BALL_BOUNCE_RESTITUTION;
      events.push({ type: "bounce", ballId: next.id, x: next.x, y: next.y });
    } else {
      next.vz = 0;
    }
  }

  // Ground vs air horizontal drag.
  const damp =
    next.z > 0.05 ? Math.exp(-BALL_AIR_DRAG * dt) : Math.exp(-BALL_GROUND_FRICTION * dt);
  next.vx = (next.vx ?? 0) * damp;
  next.vy = (next.vy ?? 0) * damp;
  if (Math.hypot(next.vx, next.vy) < 0.03) {
    next.vx = 0;
    next.vy = 0;
  }

  const colliders = topology?.getColliders ? topology.getColliders() : [];
  const nets = topology?.getNets ? topology.getNets() : [];

  const totalDx = next.vx * dt;
  const totalDy = next.vy * dt;
  const dist = Math.hypot(totalDx, totalDy);
  const steps = Math.max(1, Math.ceil(dist / 0.12));

  for (let s = 0; s < steps; s++) {
    const prevX = next.x;
    const prevY = next.y;
    next.x += (next.vx * dt) / steps;
    next.y += (next.vy * dt) / steps;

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
      if (c.solid === false) continue;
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

  return { ball: next, events };
}

export function stepSoccerWorld(balls = [], avatars = [], topology, dtSec = 1 / 60) {
  const events = [];
  const nextBalls = [];

  for (const rawBall of balls) {
    let b = { ...rawBall };
    for (const a of avatars) {
      if (!a || a.posture === "fall") continue;
      if ((b.z ?? 0) > 0.85 || (a.z ?? 0) > 0.7) continue;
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
        const speed = Math.max(4.5, Math.hypot(a.vx ?? 0, a.vy ?? 0) * 1.35);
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

    const res = stepBall(b, topology, dtSec);
    nextBalls.push(res.ball);
    if (res.events.length) events.push(...res.events);
  }

  return { balls: nextBalls, events };
}
