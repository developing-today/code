// Pure Deterministic 2.5D Avatar Physics (8-way walk/run, Z-parabola, table prohibition,
// chair jumping + deterministic heavy fall, alcohol sway/reduced-motion safety, soccer wall jump/trip).
import {
  HOTEL_WIDTH,
  HOTEL_HEIGHT,
  circleIntersectsAabb,
  clamp,
  resolveCircleAabb,
  vectorToFacing,
} from "./coords.mjs";
import {
  HOTEL_ROOMS,
  RECEPTION_SPAWN,
  SEAT_HEIGHT,
  SOCCER_WALL_HEIGHT,
  canEnterRoom,
  roomAt,
} from "./topology.mjs";

export { SEAT_HEIGHT, SOCCER_WALL_HEIGHT };

export const GRAVITY = 28;
export const JUMP_VZ = 9.5;
export const WALK_SPEED = 4.5;
export const RUN_SPEED = 8.0;
export const CHAIR_FALL_PROBABILITY = 0.88; // >= 0.85 per A4-P03 & m3a SCOPE
export const FALL_STUN_MS = 1200;
export const DRUNK_DECAY_PER_SEC = 0.025;
export const SOCCER_GATE_SPEED_FACTOR = 0.72;

export const AVATAR_RADIUS = Object.freeze({
  small: 0.29,
  medium: 0.35,
  large: 0.45,
});

export function avatarRadius(scaleClass = "medium") {
  return AVATAR_RADIUS[scaleClass] ?? AVATAR_RADIUS.medium;
}

export function nextSeed(seed) {
  return (Math.imul(seed >>> 0, 1664525) + 1013904223) >>> 0;
}

export function seedFloat(seed) {
  return (seed >>> 0) / 4294967296;
}

export function createAvatarState(overrides = {}) {
  const ov = overrides && typeof overrides === "object" ? overrides : {};
  const onChairId = ov.onChairId ?? null;
  const x = Number.isFinite(ov.x) ? ov.x : RECEPTION_SPAWN.x;
  const y = Number.isFinite(ov.y) ? ov.y : RECEPTION_SPAWN.y;
  const safeZ = Number.isFinite(ov.z) ? Math.max(0, ov.z) : 0;
  return {
    id: ov.id ?? "local",
    displayName: ov.displayName ?? "Visitor",
    portraitP2: ov.portraitP2 ?? "p2:00000000",
    hue: ov.hue ?? null,
    colorMode: ov.colorMode ?? "standard",
    scaleClass: ov.scaleClass ?? "medium",
    room: ov.room ?? roomAt(x, y) ?? "Reception",
    x,
    y,
    z: safeZ,
    vx: Number.isFinite(ov.vx) ? ov.vx : 0,
    vy: Number.isFinite(ov.vy) ? ov.vy : 0,
    vz: Number.isFinite(ov.vz) ? ov.vz : 0,
    facing: ov.facing ?? RECEPTION_SPAWN.facing,
    run: Boolean(ov.run),
    posture: ov.posture ?? "stand",
    onChairId,
    onChair: Boolean(onChairId),
    onTable: false, // Hard invariant A4-P02: avatars can NEVER stand on tables.
    stunUntilMs: Number.isFinite(ov.stunUntilMs) ? Math.max(0, ov.stunUntilMs) : 0,
    drunkDegree: clamp(Number.isFinite(ov.drunkDegree) ? ov.drunkDegree : 0, 0, 1),
    action: ov.action ?? null,
    sticker: ov.sticker ?? null,
    activeAchievement: ov.activeAchievement ?? null,
    role: ov.role ?? "guest",
    muted: Boolean(ov.muted),
    simTimeMs: Number.isFinite(ov.simTimeMs) ? ov.simTimeMs : 0,
    rngSeed: (ov.rngSeed ?? 0x9e3779b9) >>> 0,
    jumpRun: Boolean(ov.jumpRun ?? (safeZ > 0 && ov.run)),
  };
}

const ZERO_ALCOHOL_EFFECTS = Object.freeze({
  swayVx: 0,
  swayVy: 0,
  wobbleRad: 0,
  chromaPx: 0,
  blurPx: 0,
  reducedMotionIndicator: null,
  tellLevel: 0,
  hiccup: false,
  rosyTintAlpha: 0,
});

// Pure deterministic alcohol model driven strictly by simulation time (never wall clock).
export function computeAlcoholEffects(drunkDegree = 0, simTimeSec = 0, prefersReducedMotion = false) {
  const d = clamp(Number.isFinite(drunkDegree) ? drunkDegree : 0, 0, 1);
  const t = Number.isFinite(simTimeSec) ? simTimeSec : 0;

  if (d <= 0.01) {
    return ZERO_ALCOHOL_EFFECTS;
  }

  // Control drift / sway always affects input regardless of reduced-motion preference.
  const swayVx = Math.sin(t * 2.7) * d * 0.42 + Math.cos(t * 1.3) * d * 0.14;
  const swayVy = Math.cos(t * 2.1) * d * 0.36;

  // Peer-visible tells scale with drunkDegree.
  const tellLevel = d >= 0.7 ? 3 : d >= 0.35 ? 2 : d >= 0.08 ? 1 : 0;
  const hiccup = tellLevel >= 2 && Math.sin(t * 4.5) > 0.92;
  const rosyTintAlpha = Number((d * 0.45).toFixed(3));

  // Local client visual distortion suppresses screen wobble/blur/chroma when reduced-motion is set.
  if (prefersReducedMotion) {
    return {
      swayVx,
      swayVy,
      wobbleRad: 0,
      chromaPx: 0,
      blurPx: 0,
      reducedMotionIndicator: {
        level: Number(d.toFixed(2)),
        label: d >= 0.65 ? "heavy_intoxication" : d >= 0.25 ? "tipsy" : "mild",
      },
      tellLevel,
      hiccup,
      rosyTintAlpha,
    };
  }

  return {
    swayVx,
    swayVy,
    wobbleRad: Number((Math.sin(t * 3.1) * d * 0.12).toFixed(5)),
    chromaPx: Number((d * 3.5).toFixed(3)),
    blurPx: Number((d * 1.8).toFixed(3)),
    reducedMotionIndicator: null,
    tellLevel,
    hiccup,
    rosyTintAlpha,
  };
}

export function canLandOnCollider(collider, z, vz = 0) {
  if (!collider || collider.solid === false) return false;
  if (
    collider.blocksJump === true ||
    collider.fullHeight === true ||
    collider.allowStandOn !== true ||
    collider.kind === "table" ||
    collider.kind === "desk" ||
    collider.kind === "pool" ||
    collider.kind === "counter" ||
    collider.kind === "fridge"
  ) {
    return false;
  }
  const seatHeight = collider.seatHeight ?? SEAT_HEIGHT;
  return z >= seatHeight - 0.05 && vz <= 0;
}

function isFullHeightBlock(c) {
  if (c.kind === "soccer_wall" || c.kind === "bumper_rail") return false;
  if (c.allowStandOn === true) return false;
  return (
    c.blocksJump === true ||
    c.fullHeight === true ||
    c.height === Infinity ||
    c.kind === "wall" ||
    c.kind === "door" ||
    c.kind === "gate" ||
    c.kind === "table" ||
    c.kind === "desk" ||
    c.kind === "pool" ||
    c.kind === "counter" ||
    c.kind === "fridge" ||
    c.kind === "cabinet" ||
    c.kind === "fireplace" ||
    c.kind === "plant" ||
    c.kind === "jukebox" ||
    c.kind === "shop" ||
    c.kind === "music_wall" ||
    c.kind === "map_pillar" ||
    c.kind === "column" ||
    c.kind === "button" ||
    c.kind === "flower" ||
    c.kind === "net_panel"
  );
}

export function stepAvatar(avatar, input = {}, topology, dtSec = 1 / 60, ctx = {}) {
  const safeAvatar = avatar && typeof avatar === "object" ? avatar : createAvatarState();
  const safeInput = input && typeof input === "object" ? input : {};
  const safeCtx = ctx && typeof ctx === "object" ? ctx : {};
  const dt = clamp(Number.isFinite(dtSec) ? dtSec : 0, 0, 0.1);
  const nextX = Number.isFinite(safeAvatar.x) ? safeAvatar.x : RECEPTION_SPAWN.x;
  const nextY = Number.isFinite(safeAvatar.y) ? safeAvatar.y : RECEPTION_SPAWN.y;
  const nextZ = Number.isFinite(safeAvatar.z) ? Math.max(0, safeAvatar.z) : 0;
  const prevSimMs = Number.isFinite(safeAvatar.simTimeMs) ? safeAvatar.simTimeMs : 0;
  const next = {
    ...safeAvatar,
    x: nextX,
    y: nextY,
    z: nextZ,
    vx: Number.isFinite(safeAvatar.vx) ? safeAvatar.vx : 0,
    vy: Number.isFinite(safeAvatar.vy) ? safeAvatar.vy : 0,
    vz: Number.isFinite(safeAvatar.vz) ? safeAvatar.vz : 0,
    drunkDegree: clamp(Number.isFinite(safeAvatar.drunkDegree) ? safeAvatar.drunkDegree : 0, 0, 1),
    stunUntilMs: Number.isFinite(safeAvatar.stunUntilMs) ? Math.max(0, safeAvatar.stunUntilMs) : 0,
    simTimeMs: prevSimMs,
    room: roomAt(nextX, nextY) ?? (canEnterRoom(safeAvatar.room) ? safeAvatar.room : "Reception"),
    onChairId: safeAvatar.onChairId ?? null,
    onChair: Boolean(safeAvatar.onChairId),
    onTable: false,
  };
  const events = [];

  const nowMs = Number.isFinite(safeCtx.nowMs) ? safeCtx.nowMs : prevSimMs + dt * 1000;
  next.simTimeMs = nowMs;
  const simTimeSec = nowMs / 1000;
  let seed = (safeCtx.seed !== undefined ? safeCtx.seed : next.rngSeed ?? 0x9e3779b9) >>> 0;
  const prefersReducedMotion = Boolean(safeCtx.prefersReducedMotion);
  const r = avatarRadius(next.scaleClass);

  // Decay alcohol smoothly over simulation time.
  next.drunkDegree = clamp(next.drunkDegree - DRUNK_DECAY_PER_SEC * dt, 0, 1);
  const localEffects = computeAlcoholEffects(next.drunkDegree, simTimeSec, prefersReducedMotion);

  // Handle active fall stun without ever freezing mid-air.
  if (next.posture === "fall") {
    if (next.z > 0) {
      next.vz = next.vz - GRAVITY * dt;
      next.z = Math.max(0, next.z + next.vz * dt);
      if (next.z === 0) next.vz = 0;
    } else {
      next.z = 0;
      next.vz = 0;
    }
    next.vx = 0;
    next.vy = 0;
    next.onChairId = null;
    next.onChair = false;
    next.onTable = false;
    if (nowMs < next.stunUntilMs) {
      next.rngSeed = seed;
      return { avatar: next, events, seed, localEffects };
    }
    next.posture = "stand";
    next.stunUntilMs = 0;
    events.push({ type: "recover", sfx: "recover", atMs: nowMs });
  }

  let inX = Number.isFinite(safeInput.moveX) ? safeInput.moveX : 0;
  let inY = Number.isFinite(safeInput.moveY) ? safeInput.moveY : 0;
  const inMag = Math.hypot(inX, inY);
  if (inMag > 1) {
    inX /= inMag;
    inY /= inMag;
  }

  const rawVx = inX + localEffects.swayVx;
  const rawVy = inY + localEffects.swayVy;
  const rawMag = Math.hypot(rawVx, rawVy);

  if (inMag > 0.05) {
    next.facing = vectorToFacing(inX, inY, next.facing);
  }

  // Slow down reliably when passing through raised FieldB walk-through gates (A4-S03).
  const activeGates = topology?.getSoccerGates ? topology.getSoccerGates() : [];
  let inGate = false;
  for (const g of activeGates) {
    if (g.active !== false && circleIntersectsAabb(next.x, next.y, r + 0.15, g)) {
      inGate = true;
      break;
    }
  }

  const colliders = topology?.getColliders ? topology.getColliders() : [];
  const standingChair = next.onChairId ? colliders.find((c) => c.id === next.onChairId) : null;
  const supportZ = standingChair ? standingChair.seatHeight ?? SEAT_HEIGHT : 0;

  const wantsRun = Boolean(safeInput.run);
  const isTakeoff = Boolean(safeInput.jump) && next.z <= supportZ + 0.04 && next.vz <= 0;
  const isAirborne = next.z > 0.05 && !next.onChair && !isTakeoff;
  const effectiveRun = isAirborne ? Boolean(next.jumpRun) : wantsRun;
  const speedScale = (effectiveRun ? RUN_SPEED : WALK_SPEED) * (inGate ? SOCCER_GATE_SPEED_FACTOR : 1);

  let vx = 0;
  let vy = 0;
  if (rawMag > 1e-6) {
    const scale = rawMag > 1 ? speedScale / rawMag : speedScale;
    vx = rawVx * scale;
    vy = rawVy * scale;
  }

  // Jump initiation (only from ground or standing on chair).
  if (isTakeoff) {
    next.vz = JUMP_VZ;
    next.jumpRun = wantsRun && inMag > 0.1;
    next.onChairId = null;
    next.onChair = false;
    next.posture = "jump";
    events.push({ type: "jump", sfx: "jump", atMs: nowMs });
  } else if (next.onChairId != null && Math.hypot(vx, vy) > 0.05) {
    // Moving horizontally (including alcohol sway!) while standing on a chair risks a heavy fall (A4-P03).
    seed = nextSeed(seed);
    const roll = seedFloat(seed);
    const fallProb = Math.min(0.99, CHAIR_FALL_PROBABILITY + next.drunkDegree * 0.11);
    if (roll < fallProb) {
      const chairId = next.onChairId;
      next.posture = "fall";
      next.stunUntilMs = nowMs + FALL_STUN_MS;
      next.onChairId = null;
      next.onChair = false;
      next.onTable = false;
      next.z = 0;
      next.vz = 0;
      next.vx = 0;
      next.vy = 0;
      next.jumpRun = false;
      next.rngSeed = seed;
      events.push({
        type: "fall",
        reason: "chair_slip",
        chairId,
        sfx: "fall",
        peerBroadcast: true,
        atMs: nowMs,
      });
      return { avatar: next, events, seed, localEffects };
    }
  }

  // Integrate vertical Z parabola.
  const prevZ = next.z;
  if (next.z > 0 || next.vz !== 0) {
    next.vz -= GRAVITY * dt;
    next.z = prevZ + next.vz * dt;
  }

  // Sub-step horizontal movement to guarantee 0 wall/table/gate tunneling.
  const totalDx = vx * dt;
  const totalDy = vy * dt;
  const moveDist = Math.hypot(totalDx, totalDy);
  const steps = Number.isFinite(moveDist) ? Math.min(256, Math.max(1, Math.ceil(moveDist / 0.12))) : 1;
  const subDx = totalDx / steps;
  const subDy = totalDy / steps;

  for (let s = 0; s < steps; s++) {
    let cx = next.x + subDx;
    let cy = next.y + subDy;

    // Enforce outer bounds & Warehouse infinite +X / -Y domain.
    if (cx - r < 0) cx = r;
    if (cy >= 0) {
      if (cx + r > HOTEL_WIDTH) cx = HOTEL_WIDTH - r;
      if (cy + r > HOTEL_HEIGHT) cy = HOTEL_HEIGHT - r;
    }

    // Hard LockedRoom exclusion invariant.
    if (circleIntersectsAabb(cx, cy, r, HOTEL_ROOMS.LockedRoom)) {
      const res = resolveCircleAabb(cx, cy, r, HOTEL_ROOMS.LockedRoom);
      cx = res.x;
      cy = res.y;
    }

    for (const c of colliders) {
      if (c.solid === false) continue;

      if (isFullHeightBlock(c)) {
        if (circleIntersectsAabb(cx, cy, r, c)) {
          const res = resolveCircleAabb(cx, cy, r, c);
          cx = res.x;
          cy = res.y;
        }
        continue;
      }

      if (c.kind === "soccer_wall" || c.kind === "bumper_rail") {
        if (!circleIntersectsAabb(cx, cy, r, c)) continue;
        const wallH = c.height ?? SOCCER_WALL_HEIGHT;
        const runningJumpClear = Boolean(next.jumpRun) && next.z >= wallH;
        if (runningJumpClear) continue;

        const res = resolveCircleAabb(cx, cy, r, c);
        cx = res.x;
        cy = res.y;

        // Mistimed or walking jump against a raised indoor soccer wall triggers a fall & clean Z=0 drop.
        if (c.kind === "soccer_wall" && (next.z > 0.02 || next.vz > 0)) {
          next.x = cx;
          next.y = cy;
          next.room = roomAt(next.x, next.y) ?? next.room;
          next.posture = "fall";
          next.stunUntilMs = nowMs + FALL_STUN_MS;
          next.z = 0;
          next.vz = 0;
          next.vx = 0;
          next.vy = 0;
          next.jumpRun = false;
          next.onChairId = null;
          next.onChair = false;
          next.onTable = false;
          next.rngSeed = seed;
          events.push({
            type: "fall",
            reason: "soccer_wall_trip",
            wallId: c.id,
            sfx: "fall",
            peerBroadcast: true,
            atMs: nowMs,
          });
          return { avatar: next, events, seed, localEffects };
        }
        continue;
      }

      if (c.allowStandOn === true) {
        const seatH = c.seatHeight ?? SEAT_HEIGHT;
        // Standing on chair or jumping above cushion height lets avatar pass over footprint to land.
        if (next.onChairId === c.id || next.z >= seatH - 0.1) continue;
        if (circleIntersectsAabb(cx, cy, r, c)) {
          const res = resolveCircleAabb(cx, cy, r, c);
          cx = res.x;
          cy = res.y;
        }
      }
    }

    // Safety check: never land inside LockedRoom.
    const candidateRoom = roomAt(cx, cy);
    if (candidateRoom && !canEnterRoom(candidateRoom)) {
      const res = resolveCircleAabb(cx, cy, r, HOTEL_ROOMS.LockedRoom);
      cx = res.x;
      cy = res.y;
    }

    next.x = cx;
    next.y = cy;
  }

  // Resolve landing on standable chair/stool/booth vs ground.
  let landedChair = null;
  for (const c of colliders) {
    if (c.solid === false || c.allowStandOn !== true) continue;
    if (circleIntersectsAabb(next.x, next.y, r * 0.75, c)) {
      landedChair = c;
      break;
    }
  }

  if (landedChair && canLandOnCollider(landedChair, prevZ, next.vz)) {
    const seatH = landedChair.seatHeight ?? SEAT_HEIGHT;
    if (next.z <= seatH) {
      const newlyLanded = next.onChairId !== landedChair.id;
      next.z = seatH;
      next.vz = 0;
      next.onChairId = landedChair.id;
      next.onChair = true;
      next.jumpRun = false;
      if (newlyLanded) {
        events.push({ type: "land_chair", chairId: landedChair.id, sfx: "land", atMs: nowMs });
      }
    }
  } else if (next.onChairId != null) {
    const stillOnSame = landedChair && landedChair.id === next.onChairId;
    if (stillOnSame && next.z <= (landedChair.seatHeight ?? SEAT_HEIGHT)) {
      next.z = landedChair.seatHeight ?? SEAT_HEIGHT;
      next.vz = 0;
    } else {
      // Stepped off chair footprint.
      next.onChairId = null;
      next.onChair = false;
      if (next.z <= 0) {
        next.z = 0;
        next.vz = 0;
        next.jumpRun = false;
      }
    }
  } else if (next.z <= 0) {
    next.z = 0;
    next.vz = 0;
    next.jumpRun = false;
  }

  next.vx = vx;
  next.vy = vy;
  next.run = effectiveRun && inMag > 0.1;
  next.onChair = Boolean(next.onChairId);
  next.onTable = false; // Hard invariant: never stand on tables.
  next.room = roomAt(next.x, next.y) ?? next.room;
  next.rngSeed = seed;

  if (next.z > 0.05 && !next.onChair) {
    next.posture = "jump";
  } else if (Math.hypot(vx, vy) > 0.1) {
    next.posture = next.run ? "run" : next.drunkDegree >= 0.35 ? "drunk" : "walk";
  } else if (next.posture !== "sit") {
    next.posture = "stand";
  }

  if (safeInput.action) {
    events.push({ type: "action", x: next.x, y: next.y, room: next.room, atMs: nowMs });
  }

  return { avatar: next, events, seed, localEffects };
}
