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
  const viewW = Number.isFinite(initial.viewW) ? initial.viewW : 20;
  const viewH = Number.isFinite(initial.viewH) ? initial.viewH : 11.25;
  const x = Number.isFinite(initial.x) ? initial.x : clamp(10 - viewW / 2, 0, Math.max(0, HOTEL_WIDTH - viewW));
  const y = Number.isFinite(initial.y) ? initial.y : clamp(40.5 - viewH / 2, 0, Math.max(0, HOTEL_HEIGHT - viewH));
  return {
    x,
    y,
    viewW,
    viewH,
    room: initial.room ?? "Reception",
    panActive: false,
    panElapsedMs: 0,
    panDurationMs: DEFAULT_PAN_DURATION_MS,
    panFromX: x,
    panFromY: y,
    targetX: x,
    targetY: y,
  };
}

export function computeTargetCamera(focus, viewW, viewH, topology = null) {
  const fx = Number.isFinite(focus?.x) ? focus.x : 10;
  const fy = Number.isFinite(focus?.y) ? focus.y : 40.5;
  const room = focus?.room ?? (topology?.roomAt ? topology.roomAt(fx, fy) : roomAt(fx, fy)) ?? "Reception";
  const idealX = fx - viewW / 2;
  const idealY = fy - viewH / 2;

  if (room === "Arcade") {
    const targetX = viewW >= 18 ? 0 : clamp(idealX, 0, 18 - viewW);
    const targetY = viewH >= 22 ? 0 : clamp(idealY, 0, 22 - viewH);
    return { targetX, targetY, room };
  }

  if (room === "Backroom") {
    // Thin-wall Backroom threshold pan (A4-P05):
    // Wide viewport (>= 12 tiles): align Backroom East wall (x=30) flush with right edge,
    // keeping thin wall (x=18) & avatar on the left without overshooting into BigRoom (x>30).
    // Narrow phone (< 12 tiles): enter with thin wall x=18 on left edge and follow to x=30.
    const targetX =
      viewW >= 12
        ? Math.max(0, BACKROOM_EAST_WALL_X - viewW)
        : clamp(fx - 1.5, BACKROOM_WALL_X, BACKROOM_EAST_WALL_X - viewW);

    let targetY;
    if (fy >= 8.2) {
      targetY = viewH >= 14 ? Math.max(0, 22 - viewH) : clamp(idealY, 8, 22 - viewH);
    } else {
      // Walking north up NW corridor toward Warehouse (y < 0) releases top clamp smoothly.
      targetY = Math.min(idealY, Math.max(0, 22 - viewH));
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
      const targetX = viewW >= 34 ? 30 + (34 - viewW) / 2 : clamp(idealX, 30, HOTEL_WIDTH - viewW);
      const targetY = viewH >= 22 ? 0 : clamp(idealY, 0, 22 - viewH);
      return { targetX, targetY, room };
    }
  }

  // Reception, SouthBar, PlantHall, BigRoom, or open NERoom clamp cleanly to outer building edges.
  const targetX = viewW >= HOTEL_WIDTH ? (HOTEL_WIDTH - viewW) / 2 : clamp(idealX, 0, HOTEL_WIDTH - viewW);
  const targetY = viewH >= HOTEL_HEIGHT ? (HOTEL_HEIGHT - viewH) / 2 : clamp(idealY, 0, HOTEL_HEIGHT - viewH);
  return { targetX, targetY, room };
}

export function stepCamera(camState, focus, viewportPx = {}, topology = null, dtMs = 16.6667, opts = {}) {
  const viewW =
    Number.isFinite(viewportPx.viewW) && viewportPx.viewW > 0
      ? viewportPx.viewW
      : Number.isFinite(viewportPx.width) && viewportPx.width > 0
        ? viewportPx.width / TILE_PX
        : camState?.viewW ?? 20;
  const viewH =
    Number.isFinite(viewportPx.viewH) && viewportPx.viewH > 0
      ? viewportPx.viewH
      : Number.isFinite(viewportPx.height) && viewportPx.height > 0
        ? viewportPx.height / TILE_PX
        : camState?.viewH ?? 11.25;

  const { targetX, targetY, room } = computeTargetCamera(focus, viewW, viewH, topology);
  const prevRoom = camState?.room ?? room;
  const prefersReducedMotion = Boolean(opts.prefersReducedMotion);
  const snap = Boolean(opts.snap || prefersReducedMotion);

  const crossedArcadeBackroom =
    (prevRoom === "Arcade" && room === "Backroom") ||
    (prevRoom === "Backroom" && room === "Arcade");

  let next = {
    ...(camState ?? createCameraState({ viewW, viewH, room, x: targetX, y: targetY })),
    viewW,
    viewH,
    room,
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
    next.panDurationMs = opts.panDurationMs ?? DEFAULT_PAN_DURATION_MS;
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
  const cx = camState?.x ?? 0;
  const cy = camState?.y ?? 0;
  const screenX = (x - cx) * TILE_PX;
  const screenY = (y - cy - z) * TILE_PX;
  return { screenX, screenY, px: screenX, py: screenY };
}

export function screenToWorld(camState, clientX, clientY, metrics = {}) {
  const cx = camState?.x ?? 0;
  const cy = camState?.y ?? 0;
  let localPxX = clientX;
  let localPxY = clientY;

  if (metrics.rectWidth && metrics.rectHeight) {
    const rectLeft = metrics.rectLeft ?? 0;
    const rectTop = metrics.rectTop ?? 0;
    const offsetW = metrics.offsetWidth ?? metrics.rectWidth;
    const offsetH = metrics.offsetHeight ?? metrics.rectHeight;
    const clientW = metrics.clientWidth ?? offsetW;
    const clientH = metrics.clientHeight ?? offsetH;
    const canvasW = metrics.canvasWidth ?? clientW;
    const canvasH = metrics.canvasHeight ?? clientH;
    const borderLeft = metrics.clientLeft ?? 0;
    const borderTop = metrics.clientTop ?? 0;

    localPxX = (((clientX - rectLeft) * offsetW) / metrics.rectWidth - borderLeft) * (canvasW / clientW);
    localPxY = (((clientY - rectTop) * offsetH) / metrics.rectHeight - borderTop) * (canvasH / clientH);
  }

  const worldX = cx * TILE_PX + localPxX;
  const worldY = cy * TILE_PX + localPxY;
  const tileX = worldX / TILE_PX;
  const tileY = worldY / TILE_PX;
  return { worldX, worldY, tileX, tileY, x: tileX, y: tileY };
}
