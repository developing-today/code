// Fixed-North 2.5D Coordinate & Geometry Primitives for Super Hotel + Infinite Warehouse.
// Units are world tiles (1 tile = 32 px base). Hotel occupies [0..64] x [0..64];
// Warehouse expands infinitely North (world y < 0) and East (world x >= 0).

export const TILE_PX = 32;
export const HOTEL_WIDTH = 64;
export const HOTEL_HEIGHT = 64;
export const WORLD_PX_W = HOTEL_WIDTH * TILE_PX;
export const WORLD_PX_H = HOTEL_HEIGHT * TILE_PX;

export const HOTEL_BOUNDS = Object.freeze({
  x: 0,
  y: 0,
  w: HOTEL_WIDTH,
  h: HOTEL_HEIGHT,
});

export const WAREHOUSE_BRIDGE = Object.freeze({
  offsetX: -19,
  originWorldX: 19,
  originWorldY: -9.5,
});

export const FACINGS = Object.freeze(["N", "NE", "E", "SE", "S", "SW", "W", "NW"]);

const D = Math.SQRT1_2;
export const FACING_VECTORS = Object.freeze({
  N: Object.freeze({ x: 0, y: -1 }),
  NE: Object.freeze({ x: D, y: -D }),
  E: Object.freeze({ x: 1, y: 0 }),
  SE: Object.freeze({ x: D, y: D }),
  S: Object.freeze({ x: 0, y: 1 }),
  SW: Object.freeze({ x: -D, y: D }),
  W: Object.freeze({ x: -1, y: 0 }),
  NW: Object.freeze({ x: -D, y: -D }),
});

const SECTOR_FACINGS = Object.freeze(["E", "SE", "S", "SW", "W", "NW", "N", "NE"]);
const EPS = 1e-9;

export function clamp(v, min, max) {
  if (!Number.isFinite(v)) return min;
  return v < min ? min : v > max ? max : v;
}

export function tileToPx(tiles) {
  return tiles * TILE_PX;
}

export function pxToTile(px) {
  return px / TILE_PX;
}

export function worldToWarehouse(x, y) {
  const sx = Number.isFinite(x) ? x : 0;
  const sy = Number.isFinite(y) ? y : 0;
  return {
    x: sx + WAREHOUSE_BRIDGE.offsetX,
    y: sy === 0 ? 0 : -sy,
  };
}

export function warehouseToWorld(wx, wy) {
  const sx = Number.isFinite(wx) ? wx : 0;
  const sy = Number.isFinite(wy) ? wy : 0;
  return {
    x: sx - WAREHOUSE_BRIDGE.offsetX,
    y: sy === 0 ? 0 : -sy,
  };
}

export function facingToVector(facing) {
  return FACING_VECTORS[facing] ?? FACING_VECTORS.S;
}

export function vectorToFacing(dx, dy, fallback = "S") {
  if (!Number.isFinite(dx) || !Number.isFinite(dy)) return fallback;
  if (Math.hypot(dx, dy) < 1e-9) return fallback;
  const octant = Math.round(Math.atan2(dy, dx) / (Math.PI / 4));
  return SECTOR_FACINGS[((octant % 8) + 8) % 8];
}

export function dist2D(ax, ay, bx, by) {
  return Math.hypot(bx - ax, by - ay);
}

export function aabbContains(rect, x, y) {
  return (
    x >= rect.x &&
    x <= rect.x + rect.w &&
    y >= rect.y &&
    y <= rect.y + rect.h
  );
}

export function aabbIntersects(a, b) {
  return (
    a.x < b.x + b.w &&
    a.x + a.w > b.x &&
    a.y < b.y + b.h &&
    a.y + a.h > b.y
  );
}

export function circleIntersectsAabb(cx, cy, r, rect) {
  if (
    !rect ||
    !Number.isFinite(cx) ||
    !Number.isFinite(cy) ||
    !Number.isFinite(r) ||
    r <= 0 ||
    !Number.isFinite(rect.x) ||
    !Number.isFinite(rect.y) ||
    !Number.isFinite(rect.w) ||
    !Number.isFinite(rect.h)
  ) {
    return false;
  }
  const qx = clamp(cx, rect.x, rect.x + rect.w);
  const qy = clamp(cy, rect.y, rect.y + rect.h);
  const dx = cx - qx;
  const dy = cy - qy;
  const threshold = Math.max(0, r - EPS);
  return dx * dx + dy * dy < threshold * threshold;
}

export function resolveCircleAabb(cx, cy, r, rect) {
  if (
    !rect ||
    !Number.isFinite(cx) ||
    !Number.isFinite(cy) ||
    !Number.isFinite(r) ||
    r <= 0 ||
    !Number.isFinite(rect.x) ||
    !Number.isFinite(rect.y) ||
    !Number.isFinite(rect.w) ||
    !Number.isFinite(rect.h)
  ) {
    return { x: Number.isFinite(cx) ? cx : 0, y: Number.isFinite(cy) ? cy : 0, hit: false, nx: 0, ny: 0 };
  }
  const minX = rect.x;
  const maxX = rect.x + rect.w;
  const minY = rect.y;
  const maxY = rect.y + rect.h;
  const qx = clamp(cx, minX, maxX);
  const qy = clamp(cy, minY, maxY);
  const dx = cx - qx;
  const dy = cy - qy;
  const distSq = dx * dx + dy * dy;

  if (distSq > 1e-12) {
    const threshold = Math.max(0, r - EPS);
    if (distSq >= threshold * threshold) {
      return { x: cx, y: cy, hit: false, nx: 0, ny: 0 };
    }
    const dist = Math.sqrt(distSq);
    const nx = dx / dist;
    const ny = dy / dist;
    return {
      x: qx + nx * r,
      y: qy + ny * r,
      hit: true,
      nx,
      ny,
    };
  }

  // Circle center is inside or right on the AABB boundary: push along shortest axis.
  const dLeft = cx - minX;
  const dRight = maxX - cx;
  const dTop = cy - minY;
  const dBottom = maxY - cy;
  const minPen = Math.min(dLeft, dRight, dTop, dBottom);

  if (minPen === dLeft) {
    return { x: minX - r, y: cy, hit: true, nx: -1, ny: 0 };
  }
  if (minPen === dRight) {
    return { x: maxX + r, y: cy, hit: true, nx: 1, ny: 0 };
  }
  if (minPen === dTop) {
    return { x: cx, y: minY - r, hit: true, nx: 0, ny: -1 };
  }
  return { x: cx, y: maxY + r, hit: true, nx: 0, ny: 1 };
}

export function raycastSegmentAabb(x1, y1, x2, y2, rect) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const minX = rect.x;
  const maxX = rect.x + rect.w;
  const minY = rect.y;
  const maxY = rect.y + rect.h;

  let tMin = 0;
  let tMax = 1;
  let nx = 0;
  let ny = 0;

  if (Math.abs(dx) < 1e-12) {
    if (x1 < minX || x1 > maxX) return null;
  } else {
    const inv = 1 / dx;
    let t1 = (minX - x1) * inv;
    let t2 = (maxX - x1) * inv;
    let n1 = -1;
    if (t1 > t2) {
      const tmp = t1;
      t1 = t2;
      t2 = tmp;
      n1 = 1;
    }
    if (t1 > tMin) {
      tMin = t1;
      nx = n1;
      ny = 0;
    }
    if (t2 < tMax) tMax = t2;
    if (tMin > tMax) return null;
  }

  if (Math.abs(dy) < 1e-12) {
    if (y1 < minY || y1 > maxY) return null;
  } else {
    const inv = 1 / dy;
    let t1 = (minY - y1) * inv;
    let t2 = (maxY - y1) * inv;
    let n1 = -1;
    if (t1 > t2) {
      const tmp = t1;
      t1 = t2;
      t2 = tmp;
      n1 = 1;
    }
    if (t1 > tMin) {
      tMin = t1;
      nx = 0;
      ny = n1;
    }
    if (t2 < tMax) tMax = t2;
    if (tMin > tMax) return null;
  }

  return {
    t: tMin,
    x: x1 + dx * tMin,
    y: y1 + dy * tMin,
    nx,
    ny,
  };
}

export function segmentIntersectsAabb(x1, y1, x2, y2, rect) {
  return raycastSegmentAabb(x1, y1, x2, y2, rect) !== null;
}

export function circleIntersectsSegment(cx, cy, r, x1, y1, x2, y2) {
  const vx = x2 - x1;
  const vy = y2 - y1;
  const lenSq = vx * vx + vy * vy;
  const t = lenSq > 1e-12 ? clamp(((cx - x1) * vx + (cy - y1) * vy) / lenSq, 0, 1) : 0;
  const qx = x1 + t * vx;
  const qy = y1 + t * vy;
  const dx = cx - qx;
  const dy = cy - qy;
  const threshold = Math.max(0, r - EPS);
  return dx * dx + dy * dy < threshold * threshold;
}
