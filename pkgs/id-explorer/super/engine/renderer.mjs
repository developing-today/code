// Fixed-North 2.5D Y-Sorted Canvas Renderer & Adaptive 60Hz/30Hz Frame Scheduler.
import { HOTEL_WIDTH, HOTEL_HEIGHT, TILE_PX, clamp } from "./coords.mjs";
import { computeViewportScale } from "./camera.mjs";
import { HOTEL_ROOMS, SKYLIGHTS, SOCCER_FIELDS, WINDOWS } from "./topology.mjs";

const DEFAULT_PALETTE = Object.freeze({
  exterior: "#10192b",
  warehouseFloor: "#d9d4ad",
  warehouseStripe: "#cbc49a",
  Reception: "#5b4146",
  SouthBar: "#463144",
  PlantHall: "#244743",
  Arcade: "#272044",
  Backroom: "#3c3e4d",
  NERoom: "#1e1b36",
  BigRoom: "#4e3947",
  LockedRoom: "#120f23",
  wall: "#151226",
  wallTop: "#2f2a4a",
  desk: "#f5f4ee",
  table: "#9d6245",
  chair: "#7d3e52",
  plant: "#3a8f46",
  palm: "#2a6d37",
  flower: "#e57aa8",
  soccerGrassA: "#25665d",
  soccerGrassB: "#2a7368",
  soccerLine: "#b7f1d2",
  soccerWall: "#f2c15a",
  net: "#e8eff7",
  ball: "#ffffff",
  ballShadow: "rgba(10, 15, 28, 0.45)",
  avatarBody: "#66d9b8",
  avatarShadow: "rgba(8, 12, 22, 0.45)",
  shroud: "#10192b",
});

function fin(v, fallback = 0) {
  return Number.isFinite(v) ? v : fallback;
}

export function shouldRequestIdleRaf({ prefersReducedMotion = false, moving = false, activeAnimation = false } = {}) {
  return !prefersReducedMotion || Boolean(moving) || Boolean(activeAnimation);
}

export function createFrameScheduler(opts = {}) {
  const simHz = opts.simHz ?? 60;
  const drawHz = opts.drawHz ?? 60;
  const fallbackDrawHz = opts.fallbackDrawHz ?? 30;
  const slowFrameMs = opts.slowFrameMs ?? 18;
  const slowStreakThreshold = opts.slowStreakThreshold ?? 3;
  const fastRecoverThreshold = opts.fastRecoverThreshold ?? 12;
  const maxSubsteps = opts.maxSubsteps ?? 4;
  const simStepMs = 1000 / simHz;

  let lastSimMs = null;
  let simAccumMs = 0;
  let lastDrawMs = null;
  let effectiveDrawHz = drawHz;
  let slowStreak = 0;
  let fastStreak = 0;
  let targetHzOverride = opts.targetHz ?? null;
  let prefersReducedMotion = Boolean(opts.prefersReducedMotion);
  let dirty = true;
  let wasActive = Boolean(opts.initialActive);

  function setTargetHz(hz) {
    targetHzOverride = hz === 30 || hz === 60 ? hz : null;
    if (targetHzOverride !== null) effectiveDrawHz = targetHzOverride;
  }

  function setReducedMotion(enabled) {
    const next = Boolean(enabled);
    if (next !== prefersReducedMotion) {
      prefersReducedMotion = next;
      dirty = true;
    }
  }

  function markDirty() {
    dirty = true;
  }

  function reset(nowMs = 0) {
    lastSimMs = Number.isFinite(nowMs) ? nowMs : 0;
    simAccumMs = 0;
    lastDrawMs = null;
    slowStreak = 0;
    fastStreak = 0;
    effectiveDrawHz = targetHzOverride ?? drawHz;
    dirty = true;
    wasActive = Boolean(opts.initialActive);
  }

  function step(nowMs, lastWorkMs = null, hasActivity = true) {
    const t = Number.isFinite(nowMs) ? nowMs : 0;
    if (lastSimMs === null) {
      lastSimMs = t;
      lastDrawMs = t;
      dirty = false;
      wasActive = Boolean(hasActivity);
      return {
        simSteps: 0,
        simDtSec: 1 / simHz,
        shouldDraw: true,
        effectiveHz: targetHzOverride ?? effectiveDrawHz,
        droppedTicks: 0,
        requestIdleStop: Boolean(prefersReducedMotion && !hasActivity),
      };
    }

    const elapsed = Math.max(0, t - lastSimMs);
    lastSimMs = t;
    simAccumMs += elapsed;

    let rawSteps = Math.floor(simAccumMs / simStepMs);
    let droppedTicks = 0;
    if (rawSteps > maxSubsteps) {
      droppedTicks = rawSteps - maxSubsteps;
      rawSteps = maxSubsteps;
      simAccumMs = 0;
    } else {
      simAccumMs -= rawSteps * simStepMs;
    }

    const idleStop = Boolean(prefersReducedMotion && !hasActivity);
    if (hasActivity) {
      wasActive = true;
    } else if (wasActive) {
      dirty = true;
      wasActive = false;
    }
    if (idleStop) {
      simAccumMs = 0;
    }

    // Monitor frame cost to auto-fallback 60 Hz -> 30 Hz under sustained load.
    // Explicitly allow 0ms fast frames so sub-millisecond frames recover from 30Hz -> 60Hz.
    if (
      targetHzOverride === null &&
      lastWorkMs != null &&
      Number.isFinite(lastWorkMs) &&
      lastWorkMs >= 0
    ) {
      if (lastWorkMs > slowFrameMs) {
        slowStreak += 1;
        fastStreak = 0;
        if (slowStreak >= slowStreakThreshold) {
          effectiveDrawHz = fallbackDrawHz;
        }
      } else if (lastWorkMs <= 10) {
        fastStreak += 1;
        slowStreak = 0;
        if (fastStreak >= fastRecoverThreshold) {
          effectiveDrawHz = drawHz;
        }
      }
    }

    const activeHz = targetHzOverride ?? effectiveDrawHz;
    const drawIntervalMs = 1000 / activeHz;
    const drawReady = lastDrawMs === null || t - lastDrawMs >= drawIntervalMs - 0.5;
    const shouldDraw = dirty || (!idleStop && drawReady);

    if (shouldDraw) {
      lastDrawMs = t;
      dirty = false;
    }

    return {
      simSteps: rawSteps,
      simDtSec: 1 / simHz,
      shouldDraw,
      effectiveHz: activeHz,
      droppedTicks,
      requestIdleStop: idleStop,
    };
  }

  return {
    step,
    reset,
    markDirty,
    setTargetHz,
    setReducedMotion,
    getEffectiveHz: () => targetHzOverride ?? effectiveDrawHz,
  };
}

function defaultDrawProp(ctx, prop, px, py, palette) {
  const w = fin(prop.w * TILE_PX, 8);
  const h = fin(prop.h * TILE_PX, 8);
  if (prop.kind === "wall" || prop.kind === "gate" || prop.kind === "door") {
    ctx.fillStyle = palette.wall;
    ctx.fillRect(fin(px), fin(py - 8), w, h + 8);
    ctx.fillStyle = palette.wallTop;
    ctx.fillRect(fin(px), fin(py - 8), w, Math.min(6, h + 6));
    return;
  }
  if (prop.kind === "soccer_wall" || prop.kind === "bumper_rail") {
    ctx.fillStyle = palette.soccerWall;
    ctx.fillRect(fin(px), fin(py - 10), w, h + 10);
    return;
  }
  if (prop.kind === "net") {
    ctx.strokeStyle = palette.net;
    ctx.strokeRect(fin(px), fin(py - 12), w, h + 12);
    return;
  }
  if (prop.kind === "plant") {
    ctx.fillStyle = prop.variant === "palm" ? palette.palm : palette.plant;
    ctx.fillRect(fin(px), fin(py - 6), w, h + 4);
    return;
  }
  if (prop.kind === "flower") {
    ctx.fillStyle = palette.flower;
    ctx.fillRect(fin(px + w * 0.2), fin(py + h * 0.2), Math.max(4, w * 0.6), Math.max(4, h * 0.6));
    return;
  }
  if (prop.kind === "desk") {
    ctx.fillStyle = palette.desk;
    ctx.fillRect(fin(px), fin(py - 10), w, h + 10);
    return;
  }
  if (prop.kind === "chair" || prop.kind === "stool" || prop.kind === "booth") {
    ctx.fillStyle = palette.chair;
    ctx.fillRect(fin(px), fin(py - 6), w, h + 6);
    return;
  }
  ctx.fillStyle = palette.table;
  ctx.fillRect(fin(px), fin(py - 10), w, h + 10);
}

function defaultDrawAvatar(ctx, entity, px, py, palette) {
  const scale = entity.scaleClass === "large" ? 1.28 : entity.scaleClass === "small" ? 0.82 : 1.0;
  const rPx = 11 * scale;
  const zLift = fin(entity.z, 0) * TILE_PX;

  // Ground shadow
  ctx.fillStyle = palette.avatarShadow;
  ctx.beginPath();
  ctx.ellipse(fin(px), fin(py + 2), fin(rPx), fin(rPx * 0.45), 0, 0, Math.PI * 2);
  ctx.fill();

  // Elevated body
  ctx.save();
  try {
    ctx.translate(fin(px), fin(py - zLift));
    if (entity.posture === "fall") {
      ctx.rotate(Math.PI / 2);
    }
    ctx.fillStyle = palette.avatarBody;
    ctx.fillRect(fin(-rPx), fin(-rPx * 2.1), fin(rPx * 2), fin(rPx * 2.1));
  } finally {
    ctx.restore();
  }
}

export function renderWorld(ctx, frame, viewport, camState, opts = {}) {
  if (!ctx || !viewport || !(viewport.width > 0) || !(viewport.height > 0)) {
    return { drawnItems: 0, skipped: true };
  }

  const palette = { ...DEFAULT_PALETTE, ...opts.palette };
  const vw = fin(viewport.width, 640);
  const vh = fin(viewport.height, 360);
  const camX = fin(camState?.x, 0);
  const camY = fin(camState?.y, 0);
  const viewW = Number.isFinite(camState?.viewW) && camState.viewW > 0 ? camState.viewW : vw / TILE_PX;
  const viewH = Number.isFinite(camState?.viewH) && camState.viewH > 0 ? camState.viewH : vh / TILE_PX;
  const minX = camX - 2;
  const maxX = camX + viewW + 2;
  const minY = camY - 2;
  const maxY = camY + viewH + 2;

  let drawnItems = 0;

  ctx.save();
  try {
    ctx.fillStyle = palette.exterior;
    ctx.fillRect(0, 0, vw, vh);

    // Local alcohol wobble around viewport center (suppressed under prefersReducedMotion).
    const wobble = !opts.prefersReducedMotion ? fin(frame?.localEffects?.wobbleRad, 0) : 0;
    if (Math.abs(wobble) > 1e-4) {
      ctx.translate(fin(vw / 2), fin(vh / 2));
      ctx.rotate(wobble);
      ctx.translate(fin(-vw / 2), fin(-vh / 2));
    }

    ctx.translate(fin(-camX * TILE_PX), fin(-camY * TILE_PX));

    // 1. Viewport-culled Warehouse floor (y < 0, x >= 0)
    if (minY < 0 && maxX > 0) {
      const fx = Math.max(0, minX);
      const fw = Math.max(0, maxX - fx);
      const fy = minY;
      const fh = Math.max(0, Math.min(0, maxY) - fy);
      if (fw > 0 && fh > 0) {
        ctx.fillStyle = palette.warehouseFloor;
        ctx.fillRect(fin(fx * TILE_PX), fin(fy * TILE_PX), fin(fw * TILE_PX), fin(fh * TILE_PX));
        drawnItems += 1;
      }
    }

    // 2. Viewport-culled Hotel rooms
    for (const [roomId, room] of Object.entries(HOTEL_ROOMS)) {
      if (roomId === "Warehouse") continue;
      if (room.x + room.w <= minX || room.x >= maxX || room.y + room.h <= minY || room.y >= maxY) continue;
      ctx.fillStyle = palette[roomId] ?? palette.BigRoom;
      ctx.fillRect(fin(room.x * TILE_PX), fin(room.y * TILE_PX), fin(room.w * TILE_PX), fin(room.h * TILE_PX));
      drawnItems += 1;
    }

    // 3. Soccer Fields A & B turf & lines
    for (const field of Object.values(SOCCER_FIELDS)) {
      if (field.x + field.w <= minX || field.x >= maxX || field.y + field.h <= minY || field.y >= maxY) continue;
      ctx.fillStyle = palette.soccerGrassA;
      ctx.fillRect(fin(field.x * TILE_PX), fin(field.y * TILE_PX), fin(field.w * TILE_PX), fin(field.h * TILE_PX));
      ctx.strokeStyle = palette.soccerLine;
      ctx.strokeRect(fin(field.x * TILE_PX), fin(field.y * TILE_PX), fin(field.w * TILE_PX), fin(field.h * TILE_PX));
      drawnItems += 1;
    }

    // 4. Skylight floor projections & window light shafts
    for (const sky of SKYLIGHTS) {
      if (sky.x + sky.rx < minX || sky.x - sky.rx > maxX || sky.y + sky.ry < minY || sky.y - sky.ry > maxY) continue;
      ctx.fillStyle = "rgba(255, 244, 194, 0.16)";
      ctx.beginPath();
      ctx.ellipse(fin(sky.x * TILE_PX), fin(sky.y * TILE_PX), fin(sky.rx * TILE_PX), fin(sky.ry * TILE_PX), 0, 0, Math.PI * 2);
      ctx.fill();
      drawnItems += 1;
    }
    for (const w of WINDOWS) {
      if (w.x + w.w < minX || w.x > maxX || w.y + w.h < minY || w.y > maxY) continue;
      ctx.fillStyle = "rgba(186, 232, 255, 0.35)";
      ctx.fillRect(fin(w.x * TILE_PX), fin(w.y * TILE_PX), fin(w.w * TILE_PX), fin(w.h * TILE_PX));
      drawnItems += 1;
    }

    // 5. Collect Y-sorted depth items (walls, props, nets, balls, avatars)
    const topology = frame?.topology;
    const renderItems = [];

    if (topology) {
      for (const obj of topology.getAllObjects?.() ?? []) {
        if (
          !obj ||
          !Number.isFinite(obj.x) ||
          !Number.isFinite(obj.y) ||
          !Number.isFinite(obj.w ?? 0) ||
          !Number.isFinite(obj.h ?? 0)
        ) {
          continue;
        }
        if (obj.kind === "wall" && (obj.w > 1000 || obj.h > 1000)) {
          // Clip huge warehouse boundaries to visible slice so all draw args stay small & finite.
          const cx = clamp(obj.x, minX, maxX);
          const cy = clamp(obj.y, minY, maxY);
          const cw = clamp(obj.x + obj.w, minX, maxX) - cx;
          const ch = clamp(obj.y + obj.h, minY, maxY) - cy;
          if (cw <= 0 || ch <= 0) continue;
          renderItems.push({
            id: obj.id,
            sortY: obj.w < obj.h ? cy : cy + ch,
            sortOrder: 0,
            kind: "prop",
            prop: { ...obj, x: cx, y: cy, w: cw, h: ch },
          });
          continue;
        }
        if (obj.x + (obj.w ?? 0) < minX || obj.x > maxX || obj.y + (obj.h ?? 0) < minY || obj.y > maxY) continue;
        renderItems.push({
          id: obj.id,
          sortY: (obj.kind === "wall" || obj.kind === "door" || obj.kind === "gate") && (obj.w ?? 0) < (obj.h ?? 0) ? obj.y : obj.y + (obj.h ?? 0),
          sortOrder: 1,
          kind: "prop",
          prop: obj,
        });
      }
      for (const net of topology.getNets?.() ?? []) {
        if (
          !net ||
          !Number.isFinite(net.x) ||
          !Number.isFinite(net.y) ||
          !Number.isFinite(net.w ?? 0) ||
          !Number.isFinite(net.h ?? 0)
        ) {
          continue;
        }
        if (net.x + net.w < minX || net.x > maxX || net.y + net.h < minY || net.y > maxY) continue;
        renderItems.push({
          id: net.id,
          sortY: net.y + net.h,
          sortOrder: 1,
          kind: "prop",
          prop: { ...net, kind: "net" },
        });
      }
    }

    const balls = Array.isArray(frame?.balls) ? frame.balls : [];
    for (const ball of balls) {
      if (!ball || !Number.isFinite(ball.x) || !Number.isFinite(ball.y)) continue;
      if (ball.x + 1 < minX || ball.x - 1 > maxX || ball.y + 1 < minY || ball.y - 1 > maxY) continue;
      renderItems.push({
        id: ball.id ?? "ball",
        sortY: ball.y,
        sortOrder: 2,
        kind: "ball",
        ball,
      });
    }

    const entityList = Array.isArray(frame?.entities) ? frame.entities : [];
    const actors = [
      ...entityList,
      ...(frame?.avatar ? [frame.avatar] : []),
    ];
    for (const ent of actors) {
      if (!ent || !Number.isFinite(ent.x) || !Number.isFinite(ent.y)) continue;
      if (ent.x + 2 < minX || ent.x - 2 > maxX || ent.y + 2 < minY || ent.y - 2 > maxY) continue;
      renderItems.push({
        id: ent.id ?? "avatar",
        sortY: ent.y,
        sortOrder: 3,
        kind: "avatar",
        entity: ent,
      });
    }

    renderItems.sort((a, b) => a.sortY - b.sortY || a.sortOrder - b.sortOrder || String(a.id).localeCompare(String(b.id)));

    for (const item of renderItems) {
      if (item.kind === "prop") {
        const px = fin(item.prop.x * TILE_PX);
        const py = fin(item.prop.y * TILE_PX);
        if (opts.drawProp) opts.drawProp(ctx, item.prop, px, py, opts);
        else defaultDrawProp(ctx, item.prop, px, py, palette);
        drawnItems += 1;
      } else if (item.kind === "ball") {
        const bx = fin(item.ball.x * TILE_PX);
        const by = fin(item.ball.y * TILE_PX);
        const bz = fin(item.ball.z, 0) * TILE_PX;
        ctx.fillStyle = palette.ballShadow;
        ctx.beginPath();
        ctx.ellipse(bx, by, 9, 5, 0, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = palette.ball;
        ctx.beginPath();
        ctx.arc(bx, fin(by - bz - 6), 8, 0, Math.PI * 2);
        ctx.fill();
        drawnItems += 1;
      } else if (item.kind === "avatar") {
        const ex = fin(item.entity.x * TILE_PX);
        const ey = fin(item.entity.y * TILE_PX);
        if (opts.drawAvatar) opts.drawAvatar(ctx, item.entity, ex, ey, opts);
        else defaultDrawAvatar(ctx, item.entity, ex, ey, palette);
        drawnItems += 1;
      }
    }

    // 6. Occlusion Shrouds (A4-M02): LockedRoom ALWAYS shrouded; Backroom & NW corridor shrouded until entered.
    const avatarRoom = frame?.avatar?.room ?? "Reception";
    const lockRect = HOTEL_ROOMS.LockedRoom;
    ctx.fillStyle = palette.shroud;
    ctx.fillRect(fin(lockRect.x * TILE_PX), fin(lockRect.y * TILE_PX), fin(lockRect.w * TILE_PX), fin(lockRect.h * TILE_PX));
    if (avatarRoom !== "Backroom" && avatarRoom !== "Warehouse") {
      const br = HOTEL_ROOMS.Backroom;
      ctx.fillRect(fin(br.x * TILE_PX), fin(br.y * TILE_PX), fin(br.w * TILE_PX), fin(br.h * TILE_PX));
      ctx.fillRect(fin(br.corridor.x * TILE_PX), fin(br.corridor.y * TILE_PX), fin(br.corridor.w * TILE_PX), fin(br.corridor.h * TILE_PX));
    }

    // 7. Atmosphere / weather hook for M3c
    opts.drawAtmosphere?.(ctx, frame, viewport, camState, opts);
  } finally {
    ctx.restore();
  }

  return {
    drawnItems,
    skipped: false,
    hotelBoundsPx: { w: HOTEL_WIDTH * TILE_PX, h: HOTEL_HEIGHT * TILE_PX },
  };
}

export function mountEngineLoop({
  canvas,
  win = null,
  doc = null,
  onStep,
  onDraw,
  getFrame,
  prefersReducedMotion = false,
} = {}) {
  const ctx = canvas?.getContext?.("2d", { alpha: false }) ?? null;
  if (!ctx || !canvas) {
    return {
      resize() {},
      requestDraw() {},
      destroy() {},
      scheduler: createFrameScheduler({ prefersReducedMotion }),
    };
  }

  const resolvedDoc = doc ?? canvas.ownerDocument;
  const resolvedWin = win ?? resolvedDoc?.defaultView;
  const reducedQuery = resolvedWin?.matchMedia?.("(prefers-reduced-motion: reduce)");
  let reduced = Boolean(prefersReducedMotion || reducedQuery?.matches);
  const scheduler = createFrameScheduler({ prefersReducedMotion: reduced });
  let viewport = computeViewportScale(canvas.clientWidth, canvas.clientHeight);
  let rafId = 0;
  let destroyed = false;
  let lastWorkMs = null;

  function resize() {
    if (destroyed || !canvas.clientWidth || !canvas.clientHeight) return;
    viewport = computeViewportScale(canvas.clientWidth, canvas.clientHeight);
    if (canvas.width !== viewport.width || canvas.height !== viewport.height) {
      canvas.width = viewport.width;
      canvas.height = viewport.height;
    }
    ctx.imageSmoothingEnabled = false;
    requestDraw();
  }

  function tick(nowMs) {
    rafId = 0;
    if (destroyed || resolvedDoc?.hidden) return;
    const t0 = resolvedWin?.performance?.now?.() ?? nowMs;
    const framePre = getFrame?.();
    const active = Boolean(framePre?.moving || framePre?.activeAnimation);
    const plan = scheduler.step(nowMs, lastWorkMs, active);

    for (let i = 0; i < plan.simSteps; i++) {
      onStep?.(plan.simDtSec, viewport);
    }

    if (plan.shouldDraw) {
      const frame = getFrame?.();
      if (frame) {
        renderWorld(ctx, frame, viewport, frame.camera, { prefersReducedMotion: reduced });
        onDraw?.(frame, viewport, plan);
      }
    }

    const t1 = resolvedWin?.performance?.now?.() ?? nowMs;
    lastWorkMs = Math.max(0, t1 - t0);

    if (!plan.requestIdleStop) {
      scheduleFrame();
    }
  }

  function scheduleFrame() {
    if (!rafId && !destroyed && !resolvedDoc?.hidden && resolvedWin?.requestAnimationFrame) {
      rafId = resolvedWin.requestAnimationFrame(tick);
    }
  }

  function requestDraw() {
    scheduler.markDirty();
    scheduleFrame();
  }

  const onReducedChange = () => {
    reduced = Boolean(prefersReducedMotion || reducedQuery?.matches);
    scheduler.setReducedMotion(reduced);
    requestDraw();
  };

  const onVisibilityChange = () => {
    if (!resolvedDoc?.hidden) requestDraw();
  };

  reducedQuery?.addEventListener?.("change", onReducedChange);
  resolvedDoc?.addEventListener?.("visibilitychange", onVisibilityChange);
  const ro = resolvedWin?.ResizeObserver ? new resolvedWin.ResizeObserver(resize) : null;
  ro?.observe?.(canvas);
  resize();

  return {
    resize,
    requestDraw,
    scheduler,
    getViewport: () => viewport,
    destroy() {
      destroyed = true;
      if (rafId && resolvedWin?.cancelAnimationFrame) {
        resolvedWin.cancelAnimationFrame(rafId);
      }
      rafId = 0;
      ro?.disconnect?.();
      reducedQuery?.removeEventListener?.("change", onReducedChange);
      resolvedDoc?.removeEventListener?.("visibilitychange", onVisibilityChange);
    },
  };
}
