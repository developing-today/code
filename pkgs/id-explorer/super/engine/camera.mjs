// Fixed-North 2.5D Wall-Clamping Camera + Smooth Thin-Wall Backroom Threshold Pan (A4-P05).
import { HOTEL_WIDTH, HOTEL_HEIGHT, TILE_PX, clamp } from "./coords.mjs";
import { roomAt } from "./topology.mjs";

export const BACKROOM_WALL_X = 18;
export const BACKROOM_EAST_WALL_X = 30;
export const BACKROOM_DOOR_Y = Object.freeze({ min: 14, max: 16 });
export const DEFAULT_PAN_DURATION_MS = 420;

export function computeViewportScale(clientWidth, clientHeight) {
  if (!Number.isFinite(clientWidth) || !Number.isFinite(clientHeight) || clientWidth <= 0 || clientHeight <= 0) {
    return { scale: 1, width: 640, height: 360, viewW: 20, viewH: 11.25 };
  }
  const scale = Math.min(2, Math.max(1.16, clientHeight / 304));
  const width = Math.max(1, Math.round(clientWidth / scale));
  const height = Math.max(1, Math.round(clientHeight / scale));
  return {
    scale,
    width,
    height,
    viewW: width / TILE_PX,
    viewH: height / TILE_PX,
  };
}

export function createCameraState(initial = {}) {
  const safe = initial && typeof initial === "object" ? initial : {};
  const viewW = Number.isFinite(safe.viewW) && safe.viewW > 0 ? safe.viewW : 20;
  const viewH = Number.isFinite(safe.viewH) && safe.viewH > 0 ? safe.viewH : 11.25;
  const room = safe.room ?? "Reception";
  const minY = room === "Reception" || room === "SouthBar" ? 22 : 0;
  const maxY = Math.max(minY, HOTEL_HEIGHT - viewH);
  const x = Number.isFinite(safe.x)
    ? safe.x
    : viewW >= HOTEL_WIDTH
      ? (HOTEL_WIDTH - viewW) / 2
      : clamp(10 - viewW / 2, 0, Math.max(0, HOTEL_WIDTH - viewW));
  const y = Number.isFinite(safe.y)
    ? safe.y
    : viewH >= HOTEL_HEIGHT
      ? (HOTEL_HEIGHT - viewH) / 2
      : clamp(40.5 - viewH / 2, minY, maxY);
  const panDurationMs =
    Number.isFinite(safe.panDurationMs) && safe.panDurationMs >= 0
      ? safe.panDurationMs
      : DEFAULT_PAN_DURATION_MS;
  const panElapsedMs = clamp(Number.isFinite(safe.panElapsedMs) ? safe.panElapsedMs : 0, 0, panDurationMs);
  return {
    x,
    y,
    viewW,
    viewH,
    room,
    panActive: Boolean(safe.panActive),
    panElapsedMs,
    panDurationMs,
    panFromX: Number.isFinite(safe.panFromX) ? safe.panFromX : x,
    panFromY: Number.isFinite(safe.panFromY) ? safe.panFromY : y,
    targetX: Number.isFinite(safe.targetX) ? safe.targetX : x,
    targetY: Number.isFinite(safe.targetY) ? safe.targetY : y,
  };
}

export function computeTargetCamera(focus, viewW, viewH, topology = null) {
  const w = Number.isFinite(viewW) && viewW > 0 ? viewW : 20;
  const h = Number.isFinite(viewH) && viewH > 0 ? viewH : 11.25;
  const fx = Number.isFinite(focus?.x) ? focus.x : 10;
  const fy = Number.isFinite(focus?.y) ? focus.y : 40.5;
  const room = focus?.room ?? (topology?.roomAt ? topology.roomAt(fx, fy) : roomAt(fx, fy)) ?? "Reception";
  const idealX = fx - w / 2;
  const idealY = fy - h / 2;

  if (room === "Arcade") {
    const targetX = w >= 18 ? 0 : clamp(idealX, 0, 18 - w);
    const targetY = h >= 22 ? 0 : clamp(idealY, 0, 22 - h);
    return { targetX, targetY, room };
  }

  if (room === "Backroom") {
    // Thin-wall Backroom threshold pan (A4-P05):
    // Wide viewport (>= 12 tiles): align Backroom East wall (x=30) flush with right edge,
    // keeping thin wall (x=18) & avatar on the left without overshooting into BigRoom (x>30).
    // Narrow phone (< 12 tiles): enter with thin wall x=18 on left edge and follow to x=30.
    const targetX =
      w >= 12
        ? Math.max(0, BACKROOM_EAST_WALL_X - w)
        : clamp(fx - 1.5, BACKROOM_WALL_X, BACKROOM_EAST_WALL_X - w);

    let targetY;
    if (fy >= 8.2) {
      targetY = h >= 14 ? Math.max(0, 22 - h) : clamp(idealY, 8, 22 - h);
    } else {
      // Walking north up NW corridor toward Warehouse (y < 0) releases top clamp smoothly.
      targetY = Math.min(idealY, Math.max(0, 22 - h));
    }
    return { targetX, targetY, room };
  }

  if (room === "Warehouse") {
    const targetX = Math.max(0, idealX);
    const targetY = idealY;
    return { targetX, targetY, room };
  }

  if (room === "NERoom") {
    const neGateClosed = Boolean(topology?.getState?.()?.neGateClosed);
    if (neGateClosed) {
      const targetX = w >= 34 ? 30 + (34 - w) / 2 : clamp(idealX, 30, HOTEL_WIDTH - w);
      const targetY = h >= 22 ? 0 : clamp(idealY, 0, 22 - h);
      return { targetX, targetY, room };
    }
  }

  // Reception, SouthBar, PlantHall, BigRoom, or open NERoom clamp cleanly to outer building edges.
  // Keep Reception/SouthBar spawn viewports strictly south of Backroom/LockedRoom shroud band (y >= 22).
  const targetX = w >= HOTEL_WIDTH ? (HOTEL_WIDTH - w) / 2 : clamp(idealX, 0, HOTEL_WIDTH - w);
  const minY = room === "Reception" || room === "SouthBar" ? 22 : 0;
  const maxY = Math.max(minY, HOTEL_HEIGHT - h);
  const targetY = h >= HOTEL_HEIGHT ? (HOTEL_HEIGHT - h) / 2 : clamp(idealY, minY, maxY);
  return { targetX, targetY, room };
}

export function stepCamera(camState, focus, viewportPx = {}, topology = null, dtMs = 16.6667, opts = {}) {
  const vp = viewportPx && typeof viewportPx === "object" ? viewportPx : {};
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const viewW =
    Number.isFinite(vp.viewW) && vp.viewW > 0
      ? vp.viewW
      : Number.isFinite(vp.width) && vp.width > 0
        ? vp.width / TILE_PX
        : Number.isFinite(camState?.viewW) && camState.viewW > 0
          ? camState.viewW
          : 20;
  const viewH =
    Number.isFinite(vp.viewH) && vp.viewH > 0
      ? vp.viewH
      : Number.isFinite(vp.height) && vp.height > 0
        ? vp.height / TILE_PX
        : Number.isFinite(camState?.viewH) && camState.viewH > 0
          ? camState.viewH
          : 11.25;

  const { targetX, targetY, room } = computeTargetCamera(focus, viewW, viewH, topology);
  const prevRoom = camState?.room ?? room;
  const prefersReducedMotion = Boolean(safeOpts.prefersReducedMotion);
  const snap = Boolean(safeOpts.snap || prefersReducedMotion);

  const crossedArcadeBackroom =
    (prevRoom === "Arcade" && room === "Backroom") ||
    (prevRoom === "Backroom" && room === "Arcade");

  const prevX = Number.isFinite(camState?.x) ? camState.x : targetX;
  const prevY = Number.isFinite(camState?.y) ? camState.y : targetY;
  const basePanDur =
    Number.isFinite(camState?.panDurationMs) && camState.panDurationMs >= 0
      ? camState.panDurationMs
      : DEFAULT_PAN_DURATION_MS;
  const basePanElapsed = clamp(
    Number.isFinite(camState?.panElapsedMs) ? camState.panElapsedMs : 0,
    0,
    basePanDur
  );

  let next = {
    ...(camState && typeof camState === "object"
      ? camState
      : createCameraState({ viewW, viewH, room, x: targetX, y: targetY })),
    x: prevX,
    y: prevY,
    viewW,
    viewH,
    room,
    panActive: Boolean(camState?.panActive),
    panElapsedMs: basePanElapsed,
    panDurationMs: basePanDur,
    panFromX: Number.isFinite(camState?.panFromX) ? camState.panFromX : prevX,
    panFromY: Number.isFinite(camState?.panFromY) ? camState.panFromY : prevY,
    targetX,
    targetY,
  };

  if (snap) {
    next.x = targetX;
    next.y = targetY;
    next.panActive = false;
    next.panElapsedMs = next.panDurationMs;
    return {
      camState: next,
      ox: next.x * TILE_PX,
      oy: next.y * TILE_PX,
    };
  }

  const dt = clamp(Number.isFinite(dtMs) ? dtMs : 16.6667, 0, 2000);

  if (crossedArcadeBackroom) {
    next.panActive = true;
    next.panElapsedMs = 0;
    next.panDurationMs =
      Number.isFinite(safeOpts.panDurationMs) && safeOpts.panDurationMs >= 0
        ? safeOpts.panDurationMs
        : DEFAULT_PAN_DURATION_MS;
    next.panFromX = next.x;
    next.panFromY = next.y;
  }

  if (next.panActive) {
    next.panElapsedMs = Math.min(next.panDurationMs, next.panElapsedMs + dt);
    const u = next.panDurationMs > 0 ? next.panElapsedMs / next.panDurationMs : 1;
    const ease = u < 0.5 ? 4 * u * u * u : 1 - Math.pow(-2 * u + 2, 3) / 2;
    next.x = next.panFromX + (targetX - next.panFromX) * ease;
    next.y = next.panFromY + (targetY - next.panFromY) * ease;
    if (u >= 1) {
      next.panActive = false;
      next.x = targetX;
      next.y = targetY;
    }
  } else {
    const alpha = 1 - Math.exp(-(dt / 1000) * 12);
    next.x += (targetX - next.x) * alpha;
    next.y += (targetY - next.y) * alpha;
  }

  return {
    camState: next,
    ox: next.x * TILE_PX,
    oy: next.y * TILE_PX,
  };
}

export function worldToScreen(camState, x, y, z = 0) {
  const cx = Number.isFinite(camState?.x) ? camState.x : 0;
  const cy = Number.isFinite(camState?.y) ? camState.y : 0;
  const sx = Number.isFinite(x) ? x : 0;
  const sy = Number.isFinite(y) ? y : 0;
  const sz = Number.isFinite(z) ? z : 0;
  const screenX = (sx - cx) * TILE_PX;
  const screenY = (sy - cy - sz) * TILE_PX;
  return { screenX, screenY, px: screenX, py: screenY };
}

export function screenToWorld(camState, clientX, clientY, metrics = {}) {
  const cx = Number.isFinite(camState?.x) ? camState.x : 0;
  const cy = Number.isFinite(camState?.y) ? camState.y : 0;
  const safeClientX = Number.isFinite(clientX) ? clientX : 0;
  const safeClientY = Number.isFinite(clientY) ? clientY : 0;
  const m = metrics && typeof metrics === "object" ? metrics : {};
  let localPxX = safeClientX;
  let localPxY = safeClientY;

  if (Number.isFinite(m.rectWidth) && m.rectWidth > 0 && Number.isFinite(m.rectHeight) && m.rectHeight > 0) {
    const rectLeft = Number.isFinite(m.rectLeft) ? m.rectLeft : 0;
    const rectTop = Number.isFinite(m.rectTop) ? m.rectTop : 0;
    const offsetW = Number.isFinite(m.offsetWidth) && m.offsetWidth > 0 ? m.offsetWidth : m.rectWidth;
    const offsetH = Number.isFinite(m.offsetHeight) && m.offsetHeight > 0 ? m.offsetHeight : m.rectHeight;
    const clientW = m.clientWidth !== undefined ? m.clientWidth : offsetW;
    const clientH = m.clientHeight !== undefined ? m.clientHeight : offsetH;
    const canvasW = Number.isFinite(m.canvasWidth) && m.canvasWidth >= 0 ? m.canvasWidth : Number.isFinite(clientW) ? clientW : 0;
    const canvasH = Number.isFinite(m.canvasHeight) && m.canvasHeight >= 0 ? m.canvasHeight : Number.isFinite(clientH) ? clientH : 0;
    const borderLeft = Number.isFinite(m.clientLeft) ? m.clientLeft : 0;
    const borderTop = Number.isFinite(m.clientTop) ? m.clientTop : 0;

    if (Number.isFinite(clientW) && clientW > 0 && Number.isFinite(clientH) && clientH > 0) {
      localPxX = (((safeClientX - rectLeft) * offsetW) / m.rectWidth - borderLeft) * (canvasW / clientW);
      localPxY = (((safeClientY - rectTop) * offsetH) / m.rectHeight - borderTop) * (canvasH / clientH);
    } else {
      localPxX = 0;
      localPxY = 0;
    }
  }

  const worldX = cx * TILE_PX + localPxX;
  const worldY = cy * TILE_PX + localPxY;
  const tileX = worldX / TILE_PX;
  const tileY = worldY / TILE_PX;
  return { worldX, worldY, tileX, tileY, x: tileX, y: tileY };
}
