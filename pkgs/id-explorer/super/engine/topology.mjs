// Authoritative 64x64 Hotel + Infinite Warehouse Topology matching PNGs 01-05 & SCOPE.md.
import {
  HOTEL_WIDTH,
  HOTEL_HEIGHT,
  aabbContains,
  aabbIntersects,
  circleIntersectsAabb,
  dist2D,
  raycastSegmentAabb,
  resolveCircleAabb,
} from "./coords.mjs";

export const SOCCER_WALL_HEIGHT = 1.1;
export const SEAT_HEIGHT = 0.45;

export const ROOM_IDS = Object.freeze([
  "Reception",
  "SouthBar",
  "PlantHall",
  "Arcade",
  "Backroom",
  "LockedRoom",
  "NERoom",
  "BigRoom",
  "Warehouse",
]);

export const HOTEL_ROOMS = Object.freeze({
  Reception: Object.freeze({ id: "Reception", x: 0, y: 33, w: 30, h: 17 }),
  SouthBar: Object.freeze({ id: "SouthBar", x: 0, y: 50, w: 30, h: 14 }),
  PlantHall: Object.freeze({ id: "PlantHall", x: 0, y: 22, w: 30, h: 11 }),
  Arcade: Object.freeze({ id: "Arcade", x: 0, y: 0, w: 18, h: 22, rearZone: Object.freeze({ x: 0, y: 0, w: 18, h: 7.5 }) }),
  Backroom: Object.freeze({
    id: "Backroom",
    x: 18,
    y: 8,
    w: 12,
    h: 14,
    corridor: Object.freeze({ x: 18, y: 0, w: 2, h: 8 }),
    unusedSWCorner: Object.freeze({ x: 18, y: 16, w: 7.8, h: 6 }),
  }),
  LockedRoom: Object.freeze({ id: "LockedRoom", x: 20, y: 0, w: 10, h: 8, locked: true }),
  NERoom: Object.freeze({ id: "NERoom", x: 30, y: 0, w: 34, h: 22 }),
  BigRoom: Object.freeze({ id: "BigRoom", x: 30, y: 22, w: 34, h: 42 }),
  Warehouse: Object.freeze({ id: "Warehouse", x: 0, y: -Infinity, w: Infinity, h: Infinity }),
});

export const RECEPTION_SPAWN = Object.freeze({
  room: "Reception",
  x: 10,
  y: 40.5,
  z: 0,
  facing: "N",
});

export function getSpawnMetadata() {
  return {
    ...RECEPTION_SPAWN,
    hints: [],
  };
}

export const DOORWAYS = Object.freeze([
  Object.freeze({
    id: "door_planthall_arcade",
    kind: "doorway",
    from: "PlantHall",
    to: "Arcade",
    x: 5,
    y: 21.875,
    w: 8,
    h: 0.25,
    x1: 5,
    x2: 13,
    y1: 22,
    y2: 22,
    locked: false,
    gateKey: "arcadeGateClosed",
    label: "Arcade Entrance",
  }),
  Object.freeze({
    id: "door_arcade_backroom",
    kind: "door",
    from: "Arcade",
    to: "Backroom",
    x: 17.875,
    y: 14,
    w: 0.25,
    h: 2,
    x1: 18,
    x2: 18,
    y1: 14,
    y2: 16,
    locked: false,
    hinge: "S",
    swing: "E",
    nondescript: true,
    label: "Plain Door",
  }),
  Object.freeze({
    id: "door_backroom_warehouse",
    kind: "corridor",
    from: "Backroom",
    to: "Warehouse",
    x: 18,
    y: -0.125,
    w: 2,
    h: 0.25,
    x1: 18,
    x2: 20,
    y1: 0,
    y2: 0,
    locked: false,
    label: "Warehouse Corridor",
  }),
  Object.freeze({
    id: "locked_room_door",
    kind: "door",
    from: "NERoom",
    to: "LockedRoom",
    x: 29.875,
    y: 1.5,
    w: 0.25,
    h: 2,
    x1: 30,
    x2: 30,
    y1: 1.5,
    y2: 3.5,
    locked: true,
    solid: true,
    fullHeight: true,
    blocksJump: true,
    allowStandOn: false,
    height: Infinity,
    label: "Locked Door",
  }),
  Object.freeze({
    id: "ne_pull_down_gate",
    kind: "gate",
    from: "BigRoom",
    to: "NERoom",
    x: 30,
    y: 21.875,
    w: 34,
    h: 0.25,
    x1: 30,
    x2: 64,
    y1: 22,
    y2: 22,
    locked: false,
    gateKey: "neGateClosed",
    label: "NE Pull-Down Gate",
  }),
]);

function wall(id, x, y, w, h, extra = {}) {
  return Object.freeze({
    id,
    kind: "wall",
    solid: true,
    fullHeight: true,
    blocksJump: true,
    allowStandOn: false,
    height: Infinity,
    x,
    y,
    w,
    h,
    ...extra,
  });
}

function prop(id, kind, room, x, y, w, h, extra = {}) {
  const seat = kind === "chair" || kind === "stool" || kind === "booth";
  const nonBlocking = extra.blocking === false || extra.solid === false;
  return Object.freeze({
    id,
    kind,
    room,
    x,
    y,
    w,
    h,
    solid: !nonBlocking,
    fullHeight: seat ? false : !nonBlocking && extra.height == null,
    blocksJump: seat ? false : extra.blocksJump ?? !nonBlocking,
    allowStandOn: extra.allowStandOn ?? seat,
    seatHeight: seat ? extra.seatHeight ?? SEAT_HEIGHT : undefined,
    height: extra.height ?? (seat ? SEAT_HEIGHT : Infinity),
    ...extra,
  });
}

// Exterior walls flush with [0..64] + Warehouse West/South boundaries + interior hotel walls.
// Note: Reception north baffle covers ONLY left half x:0..15; x:15..30 is open to PlantHall.
// Note: x=30, y:22..64 is completely open between Reception/SouthBar/PlantHall and BigRoom.
export const STATIC_WALLS = Object.freeze([
  // Hotel West exterior wall + continuous Warehouse West boundary (y <= 64, x = -0.5..0)
  wall("wall_west_exterior", -0.5, 0, 0.5, 64.5),
  wall("wall_warehouse_west", -0.5, -1e6, 0.5, 1e6, { room: "Warehouse" }),

  // Hotel South exterior wall
  wall("wall_south_exterior", 0, 64, 64.5, 0.5),

  // Hotel East exterior wall
  wall("wall_east_exterior", 64, 0, 0.5, 64.5),

  // Hotel North exterior wall y=0 (Arcade x:0..18, OPEN NW corridor x:18..20, LockedRoom x:20..30, NERoom x:30..64, Warehouse SE border x >= 64)
  wall("wall_arcade_north", 0, -0.125, 18, 0.25),
  wall("wall_locked_north", 20, -0.125, 10, 0.25),
  wall("wall_ne_north", 30, -0.125, 34, 0.25),
  wall("wall_warehouse_south_east", 64, -0.125, 1e6, 0.25, { room: "Warehouse" }),

  // Reception partial north baffle (x: 0..15 ONLY; never east half!)
  wall("wall_reception_baffle", 0, 32.875, 15, 0.25, { room: "Reception" }),

  // Reception / SouthBar divider (x: 0..30, open east at x=30)
  wall("wall_reception_south", 0, 49.875, 30, 0.25, { room: "Reception" }),

  // PlantHall / Arcade south wall with wide doorway x:5..13
  wall("wall_arcade_south_w", 0, 21.875, 5, 0.25, { room: "Arcade" }),
  wall("wall_arcade_south_e", 13, 21.875, 5, 0.25, { room: "Arcade" }),

  // PlantHall / Backroom south wall (x: 18..30)
  wall("wall_backroom_south", 18, 21.875, 12, 0.25, { room: "Backroom" }),

  // Arcade / Backroom thin East wall (x=18, doorway gap y:14..16)
  wall("wall_arcade_east_n", 17.875, 0, 0.25, 14, { room: "Arcade" }),
  wall("wall_arcade_east_s", 17.875, 16, 0.25, 6, { room: "Arcade" }),

  // Backroom / LockedRoom divider + NW corridor east wall (x:20, y:0..8)
  wall("wall_locked_west", 19.875, 0, 0.25, 8, { room: "LockedRoom" }),
  wall("wall_locked_south", 20, 7.875, 10, 0.25, { room: "LockedRoom" }),

  // Backroom East wall (x=30, y:8..22) + LockedRoom East wall (x=30, y:0..1.5 & 3.5..8, locked door 1.5..3.5)
  wall("wall_locked_east_n", 29.875, 0, 0.25, 1.5, { room: "LockedRoom" }),
  wall("locked_room_door", 29.875, 1.5, 0.25, 2.0, {
    kind: "door",
    room: "LockedRoom",
    locked: true,
    label: "Locked Door",
  }),
  wall("wall_locked_east_s", 29.875, 3.5, 0.25, 4.5, { room: "LockedRoom" }),
  wall("wall_backroom_east", 29.875, 8, 0.25, 14, { room: "Backroom" }),
]);

export const SOCCER_FIELDS = Object.freeze({
  FieldA: Object.freeze({ id: "FieldA", room: "BigRoom", x: 34, y: 24, w: 12, h: 12 }),
  FieldB: Object.freeze({ id: "FieldB", room: "BigRoom", x: 49, y: 24, w: 13, h: 12 }),
  FieldC: Object.freeze({ id: "FieldC", room: "Arcade", x: -780, y: 560, w: 660, h: 360 }),
});

export const SOCCER_NETS = Object.freeze([
  Object.freeze({
    id: "net_a_west",
    fieldId: "FieldA",
    room: "BigRoom",
    side: "W",
    x: 33.2,
    y: 28.5,
    w: 0.8,
    h: 3.0,
    height: 1.5,
    mouthX: 34.0,
    goalDir: -1,
    kind: "net",
    label: "Field A West Net",
  }),
  Object.freeze({
    id: "net_a_east",
    fieldId: "FieldA",
    room: "BigRoom",
    side: "E",
    x: 46.0,
    y: 28.5,
    w: 0.8,
    h: 3.0,
    height: 1.5,
    mouthX: 46.0,
    goalDir: 1,
    kind: "net",
    label: "Field A East Net",
  }),
  Object.freeze({
    id: "net_b_west",
    fieldId: "FieldB",
    room: "BigRoom",
    side: "W",
    x: 49.0,
    y: 28.5,
    w: 0.8,
    h: 3.0,
    height: 1.5,
    mouthX: 49.8,
    goalDir: -1,
    kind: "net",
    label: "Field B West Net",
  }),
  Object.freeze({
    id: "net_b_east",
    fieldId: "FieldB",
    room: "BigRoom",
    side: "E",
    x: 61.2,
    y: 28.5,
    w: 0.8,
    h: 3.0,
    height: 1.5,
    mouthX: 61.2,
    goalDir: 1,
    kind: "net",
    label: "Field B East Net",
  }),
  Object.freeze({
    id: "net_c_west",
    fieldId: "FieldC",
    room: "Arcade",
    side: "W",
    x: -780 - 330 - 43,
    y: 560 - 68,
    w: 43,
    h: 136,
    height: 1.5,
    mouthX: -780 - 330,
    goalDir: -1,
    kind: "net",
    label: "Field C West Net",
  }),
  Object.freeze({
    id: "net_c_east",
    fieldId: "FieldC",
    room: "Arcade",
    side: "E",
    x: -780 + 330,
    y: 560 - 68,
    w: 43,
    h: 136,
    height: 1.5,
    mouthX: -780 + 330,
    goalDir: 1,
    kind: "net",
    label: "Field C East Net",
  }),
]);

export const SOCCER_NET_COLLIDERS = Object.freeze(
  SOCCER_NETS.flatMap((net) => {
    const t = 0.1;
    const backX = net.goalDir < 0 ? net.x : net.x + net.w - t;
    return [
      Object.freeze({
        id: `${net.id}_back`,
        kind: "net_panel",
        room: net.room,
        fieldId: net.fieldId,
        x: backX,
        y: net.y,
        w: t,
        h: net.h,
        height: net.height,
        solid: true,
        label: `${net.label} Back`,
      }),
      Object.freeze({
        id: `${net.id}_top`,
        kind: "net_panel",
        room: net.room,
        fieldId: net.fieldId,
        x: net.x,
        y: net.y,
        w: net.w,
        h: t,
        height: net.height,
        solid: true,
        label: `${net.label} Top`,
      }),
      Object.freeze({
        id: `${net.id}_bottom`,
        kind: "net_panel",
        room: net.room,
        fieldId: net.fieldId,
        x: net.x,
        y: net.y + net.h - t,
        w: net.w,
        h: t,
        height: net.height,
        solid: true,
        label: `${net.label} Bottom`,
      }),
    ];
  })
);

// Exactly 3 walk-through gates across the 2 BigRoom-facing indoor walls of FieldB (W & S).
export const FIELD_B_GATES = Object.freeze([
  Object.freeze({
    id: "fieldb_gate_w_n",
    fieldId: "FieldB",
    wallSide: "W",
    room: "BigRoom",
    kind: "soccer_gate",
    x: 48.9,
    y: 25.2,
    w: 0.2,
    h: 1.8,
    solid: false,
    speedMultiplier: 0.72,
    label: "Field B West North Gate",
  }),
  Object.freeze({
    id: "fieldb_gate_w_s",
    fieldId: "FieldB",
    wallSide: "W",
    room: "BigRoom",
    kind: "soccer_gate",
    x: 48.9,
    y: 33.0,
    w: 0.2,
    h: 1.8,
    solid: false,
    speedMultiplier: 0.72,
    label: "Field B West South Gate",
  }),
  Object.freeze({
    id: "fieldb_gate_s",
    fieldId: "FieldB",
    wallSide: "S",
    room: "BigRoom",
    kind: "soccer_gate",
    x: 54.5,
    y: 35.9,
    w: 2.0,
    h: 0.2,
    solid: false,
    speedMultiplier: 0.72,
    label: "Field B South Gate",
  }),
]);

// Raised low walls for FieldB (height = 1.1; 0 invisible air ceilings above 1.1).
// Two BigRoom-facing indoor walls (W with 2 gates, S with 1 gate) + N/E perimeter curb rebounds.
export const FIELD_B_WALLS = Object.freeze([
  prop("fieldb_wall_w_1", "soccer_wall", "BigRoom", 48.9, 24.0, 0.2, 1.2, {
    fieldId: "FieldB",
    wallSide: "W",
    indoorWall: true,
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
  prop("fieldb_wall_w_2", "soccer_wall", "BigRoom", 48.9, 27.0, 0.2, 6.0, {
    fieldId: "FieldB",
    wallSide: "W",
    indoorWall: true,
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
  prop("fieldb_wall_w_3", "soccer_wall", "BigRoom", 48.9, 34.8, 0.2, 1.2, {
    fieldId: "FieldB",
    wallSide: "W",
    indoorWall: true,
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
  prop("fieldb_wall_s_1", "soccer_wall", "BigRoom", 49.0, 35.9, 5.5, 0.2, {
    fieldId: "FieldB",
    wallSide: "S",
    indoorWall: true,
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
  prop("fieldb_wall_s_2", "soccer_wall", "BigRoom", 56.5, 35.9, 5.5, 0.2, {
    fieldId: "FieldB",
    wallSide: "S",
    indoorWall: true,
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
  prop("fieldb_wall_n", "soccer_wall", "BigRoom", 49.0, 23.9, 13.0, 0.2, {
    fieldId: "FieldB",
    wallSide: "N",
    indoorWall: false,
    role: "perimeter_rail",
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
  prop("fieldb_wall_e_1", "soccer_wall", "BigRoom", 61.9, 24.0, 0.2, 4.5, {
    fieldId: "FieldB",
    wallSide: "E",
    indoorWall: false,
    role: "perimeter_rail",
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
  prop("fieldb_wall_e_net", "soccer_wall", "BigRoom", 61.9, 28.5, 0.2, 3.0, {
    fieldId: "FieldB",
    wallSide: "E",
    indoorWall: false,
    role: "perimeter_rail",
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
  prop("fieldb_wall_e_2", "soccer_wall", "BigRoom", 61.9, 31.5, 0.2, 4.5, {
    fieldId: "FieldB",
    wallSide: "E",
    indoorWall: false,
    role: "perimeter_rail",
    height: SOCCER_WALL_HEIGHT,
    fullHeight: false,
    blocksJump: false,
  }),
]);

export const SKYLIGHTS = Object.freeze([
  Object.freeze({ id: "skylight_1", room: "BigRoom", x: 39, y: 40, rx: 3.0, ry: 2.2, w: 6.0, h: 4.4 }),
  Object.freeze({ id: "skylight_2", room: "BigRoom", x: 54, y: 42, rx: 3.0, ry: 2.2, w: 6.0, h: 4.4 }),
  Object.freeze({ id: "skylight_3", room: "BigRoom", x: 46, y: 54, rx: 3.0, ry: 2.2, w: 6.0, h: 4.4 }),
]);

export const WINDOWS = Object.freeze([
  Object.freeze({ id: "win_bar_s1", room: "SouthBar", wall: "S", x: 4, y: 64, w: 5, h: 0.5 }),
  Object.freeze({ id: "win_bar_s2", room: "SouthBar", wall: "S", x: 13, y: 64, w: 5, h: 0.5 }),
  Object.freeze({ id: "win_bar_s3", room: "SouthBar", wall: "S", x: 22, y: 64, w: 5, h: 0.5 }),
  Object.freeze({ id: "win_big_s1", room: "BigRoom", wall: "S", x: 34, y: 64, w: 5, h: 0.5 }),
  Object.freeze({ id: "win_big_s2", room: "BigRoom", wall: "S", x: 44, y: 64, w: 5, h: 0.5 }),
  Object.freeze({ id: "win_big_s3", room: "BigRoom", wall: "S", x: 54, y: 64, w: 5, h: 0.5 }),
  Object.freeze({ id: "win_big_se1", room: "BigRoom", wall: "E", x: 64, y: 42, w: 0.5, h: 5 }),
  Object.freeze({ id: "win_big_se2", room: "BigRoom", wall: "E", x: 64, y: 50, w: 0.5, h: 5 }),
  Object.freeze({ id: "win_big_se3", room: "BigRoom", wall: "E", x: 64, y: 57, w: 0.5, h: 4 }),
]);

function makePlant(id, room, cx, cy, r, variant) {
  return prop(id, "plant", room, cx - r, cy - r, r * 2, r * 2, {
    cx,
    cy,
    r,
    variant,
    label: variant === "palm" ? "Palm Plant" : "Rosette Plant",
  });
}

function buildArcadeCabinets() {
  const cabs = [];
  // Front row: 2 groups of 6 (3 wide x 2 deep back-to-back) = 12 cabinets.
  // Side aisles = 2.75 tiles (>= 2.0); Center aisle = 5.0 tiles; Cross aisle y:13..17 = 4.0 tiles (>= 3.0).
  const frontGroups = [
    { group: "F1", xs: [2.75, 4.0, 5.25] },
    { group: "F2", xs: [11.5, 12.75, 14.0] },
  ];
  let idx = 1;
  for (const g of frontGroups) {
    for (const [bank, y, facing] of [["N", 17.0, "N"], ["S", 18.0, "S"]]) {
      for (const x of g.xs) {
        cabs.push(
          prop(`arcade_cab_${idx++}`, "cabinet", "Arcade", x, y, 1.25, 1.0, {
            row: 1,
            group: g.group,
            bank,
            facing,
            interactive: true,
            label: `Arcade Cabinet ${idx - 1}`,
          })
        );
      }
    }
  }
  // Second row: 3 groups of 4 (2 wide x 2 deep back-to-back) = 12 cabinets.
  // All 4 side aisles = 2.625 tiles (>= 2.0); Rear cross-aisle y:7.5..11.0 = 3.5 tiles (>= 3.0).
  const row2Groups = [
    { group: "R1", xs: [2.625, 3.875] },
    { group: "R2", xs: [7.75, 9.0] },
    { group: "R3", xs: [12.875, 14.125] },
  ];
  for (const g of row2Groups) {
    for (const [bank, y, facing] of [["N", 11.0, "N"], ["S", 12.0, "S"]]) {
      for (const x of g.xs) {
        cabs.push(
          prop(`arcade_cab_${idx++}`, "cabinet", "Arcade", x, y, 1.25, 1.0, {
            row: 2,
            group: g.group,
            bank,
            facing,
            interactive: true,
            label: `Arcade Cabinet ${idx - 1}`,
          })
        );
      }
    }
  }
  return cabs;
}

export const BASE_COLLIDERS = Object.freeze([
  // === Reception (8 plants matching 01/04 PNGs + white desk) ===
  prop("reception_desk", "desk", "Reception", 7, 36.5, 6, 2, {
    interactive: true,
    label: "Reception Desk",
  }),
  makePlant("plant_rec_1", "Reception", 1.5, 34.8, 0.55, "rosette"),
  makePlant("plant_rec_2", "Reception", 1.6, 37.6, 0.55, "rosette"),
  makePlant("plant_rec_3", "Reception", 4.1, 35.3, 0.70, "palm"),
  makePlant("plant_rec_4", "Reception", 6.4, 34.9, 0.70, "palm"),
  makePlant("plant_rec_5", "Reception", 14.8, 36.6, 0.70, "palm"),
  makePlant("plant_rec_6", "PlantHall", 15.7, 31.0, 0.55, "rosette"),
  makePlant("plant_rec_7", "Reception", 16.9, 34.6, 0.55, "rosette"),
  makePlant("plant_rec_8", "Reception", 19.6, 33.4, 0.70, "palm"),

  // Reception casual corner seating + small tabletop card table (keeps spawn/desk/passage wide clear)
  prop("reception_card_table", "table", "Reception", 22.0, 43.0, 1.6, 1.2, {
    subkind: "cards",
    interactive: true,
    label: "Card Table",
  }),
  prop("reception_chair_1", "chair", "Reception", 21.1, 43.25, 0.7, 0.7, {
    interactive: true,
    label: "Lobby Chair",
  }),
  prop("reception_chair_2", "chair", "Reception", 23.8, 43.25, 0.7, 0.7, {
    interactive: true,
    label: "Lobby Chair",
  }),

  // === SouthBar ===
  prop("southbar_shop", "shop", "SouthBar", 0.5, 53.5, 2.5, 6.0, {
    interactive: true,
    label: "Shop Counter",
  }),
  prop("southbar_counter", "counter", "SouthBar", 11.0, 53.0, 8.0, 2.0, {
    interactive: true,
    label: "Main Bar",
  }),
  prop("southbar_stool_1", "stool", "SouthBar", 11.8, 55.3, 0.7, 0.7, { interactive: true, label: "Bar Stool" }),
  prop("southbar_stool_2", "stool", "SouthBar", 13.8, 55.3, 0.7, 0.7, { interactive: true, label: "Bar Stool" }),
  prop("southbar_stool_3", "stool", "SouthBar", 15.8, 55.3, 0.7, 0.7, { interactive: true, label: "Bar Stool" }),
  prop("southbar_stool_4", "stool", "SouthBar", 17.8, 55.3, 0.7, 0.7, { interactive: true, label: "Bar Stool" }),
  prop("southbar_jukebox", "jukebox", "SouthBar", 24.5, 51.0, 2.0, 1.5, {
    interactive: true,
    label: "Jukebox",
  }),
  prop("southbar_table_1", "table", "SouthBar", 6.4, 58.6, 2.2, 1.2, { interactive: true, label: "Bar Table" }),
  prop("southbar_booth_1n", "booth", "SouthBar", 6.4, 57.6, 2.2, 0.75, { interactive: true, label: "Booth" }),
  prop("southbar_booth_1s", "booth", "SouthBar", 6.4, 60.05, 2.2, 0.75, { interactive: true, label: "Booth" }),
  prop("southbar_table_2", "table", "SouthBar", 14.4, 58.6, 2.2, 1.2, { interactive: true, label: "Bar Table" }),
  prop("southbar_booth_2n", "booth", "SouthBar", 14.4, 57.6, 2.2, 0.75, { interactive: true, label: "Booth" }),
  prop("southbar_booth_2s", "booth", "SouthBar", 14.4, 60.05, 2.2, 0.75, { interactive: true, label: "Booth" }),
  prop("southbar_table_3", "table", "SouthBar", 22.4, 58.6, 2.2, 1.2, { interactive: true, label: "Bar Table" }),
  prop("southbar_chair_3w", "chair", "SouthBar", 21.4, 58.85, 0.7, 0.7, { interactive: true, label: "Bar Chair" }),
  prop("southbar_chair_3e", "chair", "SouthBar", 24.9, 58.85, 0.7, 0.7, { interactive: true, label: "Bar Chair" }),

  // === PlantHall (DIY Music Wall + plants keeping y:26.5..31.5 spine clear) ===
  prop("planthall_music_wall", "music_wall", "PlantHall", 14.0, 22.3, 3.5, 1.0, {
    interactive: true,
    label: "Make Your Own Music Wall",
  }),
  makePlant("plant_hall_1", "PlantHall", 1.3, 24.0, 0.65, "palm"),
  makePlant("plant_hall_2", "PlantHall", 1.3, 29.2, 0.60, "rosette"),
  makePlant("plant_hall_3", "PlantHall", 20.6, 23.4, 0.65, "palm"),
  makePlant("plant_hall_4", "PlantHall", 24.5, 23.4, 0.60, "rosette"),
  prop("planthall_bench", "chair", "PlantHall", 2.8, 22.6, 1.6, 0.75, {
    interactive: true,
    label: "Garden Bench",
  }),

  // === Arcade (2x6 + 3x4 cabinets + structural columns + back seats + mini bumper soccer court) ===
  ...buildArcadeCabinets(),
  prop("arcade_col_1", "column", "Arcade", 6.7, 16.2, 0.6, 0.6, { label: "Arcade Column" }),
  prop("arcade_col_2", "column", "Arcade", 10.7, 16.2, 0.6, 0.6, { label: "Arcade Column" }),
  prop("arcade_back_seat_1", "chair", "Arcade", 1.5, 0.85, 1.6, 0.7, { interactive: true, label: "Arcade Seat" }),
  prop("arcade_back_seat_2", "chair", "Arcade", 3.8, 0.85, 1.6, 0.7, { interactive: true, label: "Arcade Seat" }),
  // Arcade bumper-rail mini soccer court perimeter (NE of Arcade, leaves open gates at W & S)
  prop("arcade_bumper_n", "bumper_rail", "Arcade", 9.0, 1.2, 7.5, 0.2, { height: SOCCER_WALL_HEIGHT, fullHeight: false, blocksJump: false }),
  prop("arcade_bumper_e", "bumper_rail", "Arcade", 16.3, 1.4, 0.2, 4.0, { height: SOCCER_WALL_HEIGHT, fullHeight: false, blocksJump: false }),
  prop("arcade_bumper_w", "bumper_rail", "Arcade", 9.0, 1.4, 0.2, 1.6, { height: SOCCER_WALL_HEIGHT, fullHeight: false, blocksJump: false }),
  prop("arcade_bumper_s", "bumper_rail", "Arcade", 9.0, 5.2, 3.0, 0.2, { height: SOCCER_WALL_HEIGHT, fullHeight: false, blocksJump: false }),

  // === Backroom (matching 02_furniture_room_zoom.png; SW corner x:18..25.8, y:16..22 strictly empty!) ===
  prop("backroom_pool_table", "pool", "Backroom", 26.3, 12.9, 1.9, 2.7, {
    interactive: true,
    label: "Pool Table",
  }),
  prop("backroom_chess_table", "table", "Backroom", 26.85, 17.6, 1.05, 1.0, {
    subkind: "chess",
    interactive: true,
    label: "Chess Table",
  }),
  prop("backroom_chess_chair_n", "chair", "Backroom", 27.35, 16.95, 0.65, 0.6, {
    interactive: true,
    label: "Chess Chair North",
  }),
  prop("backroom_chess_chair_s", "chair", "Backroom", 27.05, 18.75, 0.6, 0.55, {
    interactive: true,
    label: "Chess Chair South",
  }),
  prop("backroom_fridge", "fridge", "Backroom", 25.9, 21.0, 1.1, 0.85, {
    interactive: true,
    label: "Fridge",
  }),
  prop("backroom_counter_south", "counter", "Backroom", 27.0, 21.2, 2.9, 0.65, {
    subkind: "sink_counter",
    interactive: true,
    label: "Sink Counter",
  }),
  prop("backroom_counter_east", "counter", "Backroom", 29.2, 18.5, 0.65, 3.35, {
    interactive: true,
    label: "Back Counter",
  }),
  prop("backroom_crt_desk", "desk", "Backroom", 28.65, 8.15, 1.0, 0.95, {
    subkind: "crt_desk",
    interactive: true,
    label: "CRT Computer",
  }),
  prop("backroom_crt_chair", "chair", "Backroom", 28.75, 9.25, 0.6, 0.55, {
    interactive: true,
    label: "Folding Chair",
  }),

  // === BigRoom (Fireplaces strictly on solid walls + exterior seating + further-half islands + button) ===
  prop("soccer_wall_button", "button", "BigRoom", 47.2, 36.2, 0.9, 0.9, {
    gateKey: "soccerWallRaised",
    interactive: true,
    label: "Soccer Wall Switch",
  }),
  prop("bigroom_fireplace_s1", "fireplace", "BigRoom", 40.2, 62.9, 2.4, 1.0, {
    interactive: true,
    label: "South Fireplace West",
  }),
  prop("bigroom_fireplace_s2", "fireplace", "BigRoom", 50.2, 62.9, 2.4, 1.0, {
    interactive: true,
    label: "South Fireplace East",
  }),
  prop("bigroom_fireplace_e1", "fireplace", "BigRoom", 62.9, 38.0, 1.0, 2.4, {
    interactive: true,
    label: "East Fireplace",
  }),
  prop("bigroom_ext_seat_e1", "chair", "BigRoom", 62.5, 47.8, 0.9, 1.4, { interactive: true, label: "Wall Bench" }),
  prop("bigroom_ext_seat_e2", "chair", "BigRoom", 62.5, 55.6, 0.9, 1.2, { interactive: true, label: "Wall Bench" }),
  prop("bigroom_ext_seat_s1", "chair", "BigRoom", 31.6, 62.6, 1.6, 0.9, { interactive: true, label: "Wall Bench" }),
  prop("bigroom_ext_seat_s2", "chair", "BigRoom", 60.0, 62.6, 1.6, 0.9, { interactive: true, label: "Wall Bench" }),
  // Further-half furniture islands
  prop("bigroom_island_1_table", "table", "BigRoom", 37.0, 47.0, 2.4, 1.3, { interactive: true, label: "Lounge Table" }),
  prop("bigroom_island_1_chair_n", "chair", "BigRoom", 37.8, 45.9, 0.8, 0.7, { interactive: true, label: "Lounge Seat" }),
  prop("bigroom_island_1_chair_s", "chair", "BigRoom", 37.8, 48.6, 0.8, 0.7, { interactive: true, label: "Lounge Seat" }),
  prop("bigroom_island_2_table", "table", "BigRoom", 51.0, 47.0, 2.4, 1.3, { interactive: true, label: "Lounge Table" }),
  prop("bigroom_island_2_chair_n", "chair", "BigRoom", 51.8, 45.9, 0.8, 0.7, { interactive: true, label: "Lounge Seat" }),
  prop("bigroom_island_2_chair_s", "chair", "BigRoom", 51.8, 48.6, 0.8, 0.7, { interactive: true, label: "Lounge Seat" }),
  prop("bigroom_island_3_table", "table", "BigRoom", 44.0, 55.0, 2.4, 1.3, { interactive: true, label: "Board Table" }),
  prop("bigroom_island_3_chair_w", "chair", "BigRoom", 42.9, 55.3, 0.7, 0.7, { interactive: true, label: "Lounge Seat" }),
  prop("bigroom_island_3_chair_e", "chair", "BigRoom", 46.7, 55.3, 0.7, 0.7, { interactive: true, label: "Lounge Seat" }),

  // === NERoom (Cozy Day Den / Night Rave + gate button + seating/table) ===
  prop("ne_gate_button", "button", "NERoom", 31.4, 19.6, 0.9, 0.9, {
    gateKey: "neGateClosed",
    interactive: true,
    label: "Den Pull-Down Gate",
  }),
  prop("ne_den_table", "table", "NERoom", 44.0, 8.0, 2.4, 1.4, { interactive: true, label: "Den Table" }),
  prop("ne_den_couch_1", "booth", "NERoom", 43.8, 6.8, 2.8, 0.8, { interactive: true, label: "Den Couch" }),
  prop("ne_den_chair_1", "chair", "NERoom", 47.0, 8.3, 0.8, 0.8, { interactive: true, label: "Den Chair" }),

  // === Warehouse (3 pink 5-petal flowers + (0,0) oval walk-in + SE diagonal oscilloscope pillar) ===
  prop("wh_flower_1", "flower", "Warehouse", 17.15, -1.65, 0.7, 0.7, { cx: 17.5, cy: -1.3, r: 0.35, blocking: false, solid: false, label: "Pink Flower" }),
  prop("wh_flower_2", "flower", "Warehouse", 20.25, -1.65, 0.7, 0.7, { cx: 20.6, cy: -1.3, r: 0.35, blocking: false, solid: false, label: "Pink Flower" }),
  prop("wh_flower_3", "flower", "Warehouse", 18.75, -4.45, 0.7, 0.7, { cx: 19.1, cy: -4.1, r: 0.35, blocking: false, solid: false, label: "Pink Flower" }),
  prop("warehouse_tube_0_0", "tube_walkin", "Warehouse", 17.5, -10.42, 3.0, 1.84, {
    cx: 19.0,
    cy: -9.5,
    rx: 1.5,
    ry: 0.92,
    blocking: false,
    solid: false,
    interactive: true,
    label: "Tube 0,0",
  }),
  prop("warehouse_map_0_0", "map_pillar", "Warehouse", 20.5, -8.1, 1.0, 1.0, {
    cx: 21.0,
    cy: -7.6,
    r: 0.5,
    interactive: true,
    label: "Warehouse Map",
  }),
]);

export function roomAt(x, y) {
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  if (x < 0) return null;
  if (y < 0) return "Warehouse";
  if (x > HOTEL_WIDTH || y > HOTEL_HEIGHT) return null;

  if (x >= 20 && x < 30 && y < 8) return "LockedRoom";
  if (x >= 18 && x < 30 && y < 22) return "Backroom";
  if (x < 18 && y < 22) return "Arcade";
  if (x >= 30 && y < 22) return "NERoom";
  if (x < 30 && y >= 22 && y < 33) return "PlantHall";
  if (x < 30 && y >= 33 && y < 50) return "Reception";
  if (x < 30 && y >= 50) return "SouthBar";
  return "BigRoom";
}

export function canEnterRoom(roomId) {
  return roomId !== "LockedRoom" && ROOM_IDS.includes(roomId);
}

const EMPTY_ARRAY = Object.freeze([]);
const SOLID_BASE_COLLIDERS = Object.freeze(BASE_COLLIDERS.filter((c) => c.solid !== false));

export function createTopology(initial = {}) {
  const init = initial && typeof initial === "object" ? initial : {};
  const state = {
    neGateClosed: Boolean(init.neGateClosed ?? false),
    arcadeGateClosed: Boolean(init.arcadeGateClosed ?? false),
    soccerWallRaised: Boolean(init.soccerWallRaised ?? true),
    eventLayout: init.eventLayout ?? "standard",
  };

  // Extra per-room fixtures registered dynamically by M3c/M4 without mutating core static lists.
  const roomFixtures = new Map();
  let stateVersion = 0;
  let cacheVersion = -1;
  let cache = null;

  function ensureCache() {
    if (cache && cacheVersion === stateVersion) return cache;

    const dynamicGatesList = [];
    if (state.neGateClosed) {
      dynamicGatesList.push(
        Object.freeze({
          id: "ne_pull_down_gate",
          kind: "gate",
          room: "NERoom",
          gateKey: "neGateClosed",
          x: 30,
          y: 21.875,
          w: 34,
          h: 0.25,
          solid: true,
          fullHeight: true,
          blocksJump: true,
          allowStandOn: false,
          height: Infinity,
        })
      );
    }
    if (state.arcadeGateClosed) {
      dynamicGatesList.push(
        Object.freeze({
          id: "arcade_giant_gate",
          kind: "gate",
          room: "Arcade",
          gateKey: "arcadeGateClosed",
          x: 5,
          y: 21.875,
          w: 8,
          h: 0.25,
          solid: true,
          fullHeight: true,
          blocksJump: true,
          allowStandOn: false,
          height: Infinity,
        })
      );
    }

    const dynamicGates = dynamicGatesList.length ? Object.freeze(dynamicGatesList) : EMPTY_ARRAY;
    const wallAndGateObstacles = Object.freeze([...STATIC_WALLS, ...dynamicGates]);
    const walls = state.soccerWallRaised
      ? Object.freeze([...wallAndGateObstacles, ...FIELD_B_WALLS])
      : wallAndGateObstacles;

    const solidRoomFixtureColliders = [];
    const roomFixtureObjects = [];
    const roomFixtureNets = [];
    const decalsList = [];
    for (const extras of roomFixtures.values()) {
      for (const item of extras.colliders ?? EMPTY_ARRAY) {
        roomFixtureObjects.push(item);
        if (item.solid !== false) solidRoomFixtureColliders.push(item);
      }
      for (const item of extras.interactables ?? EMPTY_ARRAY) {
        roomFixtureObjects.push(item);
      }
      for (const net of extras.nets ?? EMPTY_ARRAY) {
        roomFixtureNets.push(net);
      }
      for (const decal of extras.decals ?? EMPTY_ARRAY) {
        decalsList.push(decal);
      }
    }

    const colliders = Object.freeze([...walls, ...SOLID_BASE_COLLIDERS, ...SOCCER_NET_COLLIDERS, ...solidRoomFixtureColliders]);
    const allObjects = Object.freeze([...walls, ...BASE_COLLIDERS, ...roomFixtureObjects]);
    const nets = roomFixtureNets.length ? Object.freeze([...SOCCER_NETS, ...roomFixtureNets]) : SOCCER_NETS;
    const decals = decalsList.length ? Object.freeze(decalsList) : EMPTY_ARRAY;
    const soccerGates = Object.freeze(
      FIELD_B_GATES.map((g) => Object.freeze({ ...g, active: state.soccerWallRaised }))
    );
    const soccerWallsAll = Object.freeze(
      FIELD_B_WALLS.map((w) => Object.freeze({ ...w, raised: state.soccerWallRaised }))
    );
    const soccerWallsIndoor = Object.freeze(soccerWallsAll.filter((w) => w.indoorWall));

    cache = {
      dynamicGates,
      wallAndGateObstacles,
      walls,
      colliders,
      collidersByRoom: new Map(),
      allObjects,
      nets,
      decals,
      soccerGates,
      soccerWallsAll,
      soccerWallsIndoor,
    };
    cacheVersion = stateVersion;
    return cache;
  }

  function getWalls() {
    return ensureCache().walls;
  }

  function getColliders(opts = {}) {
    const c = ensureCache();
    if (!opts?.room) return c.colliders;
    let roomList = c.collidersByRoom.get(opts.room);
    if (!roomList) {
      roomList = Object.freeze(c.colliders.filter((item) => !item.room || item.room === opts.room));
      c.collidersByRoom.set(opts.room, roomList);
    }
    return roomList;
  }

  function getAllObjects() {
    return ensureCache().allObjects;
  }

  function getSoccerWalls(opts = {}) {
    if (!state.soccerWallRaised && !opts?.includeLowered) return EMPTY_ARRAY;
    const c = ensureCache();
    return opts?.indoorOnly ? c.soccerWallsIndoor : c.soccerWallsAll;
  }

  function getSoccerGates() {
    return ensureCache().soccerGates;
  }

  function getNets() {
    return ensureCache().nets;
  }

  function getSkylights() {
    return SKYLIGHTS;
  }

  function getWindows() {
    return WINDOWS;
  }

  function getLandmarks(opts = {}) {
    const map = new Map();
    const add = (id, kind, room, bbox, label) => {
      if (!id || map.has(id)) return;
      map.set(id, {
        id,
        kind,
        room,
        label: label ?? id,
        bbox: { x: bbox.x, y: bbox.y, w: bbox.w, h: bbox.h },
      });
    };

    for (const d of DOORWAYS) {
      add(d.id, d.kind, d.to === "LockedRoom" ? "LockedRoom" : d.from, d, d.label);
    }
    for (const n of getNets()) {
      add(n.id, "net", n.room, n, n.label);
    }
    add("soccer_field_a", "soccer_field", "BigRoom", SOCCER_FIELDS.FieldA, "Soccer Field A");
    add("soccer_field_b", "soccer_field", "BigRoom", SOCCER_FIELDS.FieldB, "Soccer Field B");
    add("soccer_field_c", "soccer_field", "Arcade", SOCCER_FIELDS.FieldC, "Soccer Field C");
    for (const g of FIELD_B_GATES) {
      add(g.id, g.kind, g.room, g, g.label);
    }
    for (const o of BASE_COLLIDERS) {
      if (o.interactive || o.kind === "flower" || o.kind === "desk" || o.kind === "pool" || o.kind === "fridge" || o.kind === "fireplace") {
        add(o.id, o.kind, o.room, o, o.label);
      }
    }
    for (const [roomId, extras] of roomFixtures.entries()) {
      for (const item of [...(extras.colliders ?? []), ...(extras.interactables ?? [])]) {
        if (item.interactive !== false) {
          add(item.id, item.kind ?? "fixture", item.room ?? roomId, item, item.label);
        }
      }
    }

    let items = [...map.values()];
    if (opts?.room) {
      items = items.filter((l) => l.room === opts.room);
    }
    if (opts?.excludeUndiscovered) {
      const seen = opts.discoveredRooms instanceof Set ? opts.discoveredRooms : new Set(opts.discoveredRooms ?? []);
      items = items.filter((l) => {
        if (l.room === "LockedRoom") return false;
        if ((l.room === "Backroom" || l.room === "Warehouse") && !seen.has(l.room)) return false;
        return true;
      });
    }
    items.sort((a, b) => a.id.localeCompare(b.id));
    return items;
  }

  function getInteractables(x, y, maxDist = 3.0, opts = {}) {
    if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(maxDist) || maxDist < 0) {
      return [];
    }
    const includeOccluded = Boolean(opts?.includeOccluded);
    const seen = new Set();
    const out = [];
    for (const o of getAllObjects()) {
      if (!o.interactive || seen.has(o.id)) continue;
      seen.add(o.id);
      const cx = o.x + (o.w ?? 0) / 2;
      const cy = o.y + (o.h ?? 0) / 2;
      // Distance to nearest footprint edge
      const nx = Math.max(o.x, Math.min(x, o.x + (o.w ?? 0)));
      const ny = Math.max(o.y, Math.min(y, o.y + (o.h ?? 0)));
      const d = dist2D(x, y, nx, ny);
      if (d <= maxDist) {
        if (!includeOccluded && d > 1e-6) {
          const ray = raycastWalls(x, y, nx, ny);
          const blocked = ray.hits.some(
            (h) => h.id !== o.id && (h.kind !== "gate" && (h.kind !== "door" || h.locked)) && h.t < 1 - 1e-6
          );
          if (blocked) continue;
        }
        out.push({
          id: o.id,
          kind: o.kind,
          room: o.room,
          label: o.label ?? o.id,
          distance: d,
          cx,
          cy,
          bbox: { x: o.x, y: o.y, w: o.w, h: o.h },
        });
      }
    }
    out.sort((a, b) => a.distance - b.distance || a.id.localeCompare(b.id));
    return out;
  }

  function isWalkable(x, y, radius = 0.35, z = 0) {
    if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(radius) || radius <= 0) return false;
    if (x - radius < 0) return false;
    if (y >= 0 && (x + radius > HOTEL_WIDTH || y + radius > HOTEL_HEIGHT)) return false;
    const room = roomAt(x, y);
    if (!room || !canEnterRoom(room)) return false;
    // Also reject circle overlap with LockedRoom box [20..30] x [0..8]
    if (circleIntersectsAabb(x, y, radius, HOTEL_ROOMS.LockedRoom)) return false;

    for (const c of ensureCache().colliders) {
      if (c.solid === false) continue;
      const colHeight = c.height ?? (c.kind === "soccer_wall" || c.kind === "bumper_rail" ? SOCCER_WALL_HEIGHT : Infinity);
      if (z > colHeight && !c.blocksJump) continue;
      if (circleIntersectsAabb(x, y, radius, c)) return false;
    }
    return true;
  }

  function nudgeOutOfClosedGates(avatar, radius = null) {
    const safeAv = avatar && typeof avatar === "object" ? avatar : {};
    const r =
      Number.isFinite(radius) && radius > 0
        ? radius
        : safeAv.scaleClass === "large"
          ? 0.45
          : safeAv.scaleClass === "small"
            ? 0.29
            : 0.35;
    const origX = Number.isFinite(safeAv.x) ? safeAv.x : RECEPTION_SPAWN.x;
    const origY = Number.isFinite(safeAv.y) ? safeAv.y : RECEPTION_SPAWN.y;
    const gates = ensureCache().dynamicGates;

    let primaryGate = null;
    for (const gate of gates) {
      if (circleIntersectsAabb(origX, origY, r, gate)) {
        primaryGate = gate;
        break;
      }
    }

    if (!primaryGate) {
      return {
        ...safeAv,
        x: origX,
        y: origY,
        room: roomAt(origX, origY) ?? safeAv.room,
      };
    }

    let nextX = origX;
    let nextY = origY;
    const primaryMidY = primaryGate.y + primaryGate.h / 2;
    const preferNorth = origY < primaryMidY;

    for (const gate of gates) {
      if (circleIntersectsAabb(nextX, nextY, r, gate)) {
        const midY = gate.y + gate.h / 2;
        nextY = nextY < midY ? gate.y - r - 0.05 : gate.y + gate.h + r + 0.05;
      }
    }

    const colliders = ensureCache().colliders;
    for (let pass = 0; pass < 4; pass++) {
      if (nextX - r < 0) nextX = r;
      if (nextY >= 0) {
        if (nextX + r > HOTEL_WIDTH) nextX = HOTEL_WIDTH - r;
        if (nextY + r > HOTEL_HEIGHT) nextY = HOTEL_HEIGHT - r;
      }
      if (circleIntersectsAabb(nextX, nextY, r, HOTEL_ROOMS.LockedRoom)) {
        const res = resolveCircleAabb(nextX, nextY, r, HOTEL_ROOMS.LockedRoom);
        nextX = res.x;
        nextY = res.y;
      }
      for (const c of colliders) {
        if (c.solid === false) continue;
        if (circleIntersectsAabb(nextX, nextY, r, c)) {
          if (c.kind === "gate") {
            const gMidY = c.y + c.h / 2;
            const gNorth = origY < gMidY;
            nextY = gNorth ? Math.min(nextY, c.y - r - 0.01) : Math.max(nextY, c.y + c.h + r + 0.01);
          } else {
            const res = resolveCircleAabb(nextX, nextY, r, c);
            nextX = res.x;
            nextY = res.y;
          }
        }
      }
    }

    const wrongSide = (preferNorth && nextY >= primaryMidY) || (!preferNorth && nextY <= primaryMidY);
    if (!isWalkable(nextX, nextY, r, 0) || wrongSide) {
      const anchors = [
        [nextX, nextY],
        [origX, origY],
      ];
      for (const requireSameSide of [true, false]) {
        let best = null;
        let bestDistSq = Infinity;
        for (let ring = 1; ring <= 16; ring++) {
          const dist = ring * 0.25;
          for (let aIdx = 0; aIdx < 16; aIdx++) {
            const angle = (aIdx / 16) * Math.PI * 2;
            const cos = Math.cos(angle);
            const sin = Math.sin(angle);
            for (const [ax, ay] of anchors) {
              const cx = ax + cos * dist;
              const cy = ay + sin * dist;
              if (requireSameSide) {
                if (preferNorth && cy >= primaryMidY - 0.125) continue;
                if (!preferNorth && cy <= primaryMidY + 0.125) continue;
              }
              if (isWalkable(cx, cy, r, 0)) {
                const dx = cx - origX;
                const dy = cy - origY;
                const dSq = dx * dx + dy * dy;
                if (dSq < bestDistSq) {
                  bestDistSq = dSq;
                  best = [cx, cy];
                }
              }
            }
          }
        }
        if (best) {
          nextX = best[0];
          nextY = best[1];
          break;
        }
      }
    }

    return {
      ...safeAv,
      x: nextX,
      y: nextY,
      room: roomAt(nextX, nextY) ?? safeAv.room,
    };
  }

  function setGates(patch = {}, opts = {}) {
    const safePatch = patch && typeof patch === "object" ? patch : {};
    const safeOpts = opts && typeof opts === "object" ? opts : {};
    if (safePatch.arcadeGateClosed === true && safeOpts.force !== true) {
      if (safeOpts.occupants === undefined || safeOpts.occupants === null) {
        return { ok: false, reason: "occupancy_unverified", room: "Arcade", state: { ...state } };
      }
      const count =
        typeof safeOpts.occupants === "function"
          ? safeOpts.occupants("Arcade")
          : typeof safeOpts.occupants === "number"
            ? safeOpts.occupants
            : safeOpts.occupants?.Arcade;
      if (!Number.isFinite(count) || count < 0) {
        return { ok: false, reason: "occupancy_unverified", room: "Arcade", state: { ...state } };
      }
      if (count > 0) {
        return { ok: false, reason: "room_occupied", room: "Arcade", state: { ...state } };
      }
    }
    let changed = false;
    if (safePatch.neGateClosed !== undefined) {
      const nextVal = Boolean(safePatch.neGateClosed);
      if (nextVal !== state.neGateClosed) {
        state.neGateClosed = nextVal;
        changed = true;
      }
    }
    if (safePatch.arcadeGateClosed !== undefined) {
      const nextVal = Boolean(safePatch.arcadeGateClosed);
      if (nextVal !== state.arcadeGateClosed) {
        state.arcadeGateClosed = nextVal;
        changed = true;
      }
    }
    if (safePatch.soccerWallRaised !== undefined) {
      const nextVal = Boolean(safePatch.soccerWallRaised);
      if (nextVal !== state.soccerWallRaised) {
        state.soccerWallRaised = nextVal;
        changed = true;
      }
    }
    if (safePatch.eventLayout !== undefined) {
      const nextVal = String(safePatch.eventLayout);
      if (nextVal !== state.eventLayout) {
        state.eventLayout = nextVal;
        changed = true;
      }
    }
    if (changed) stateVersion += 1;
    return { ok: true, state: { ...state } };
  }

  function registerRoomFixtures(roomId, fixtures = {}) {
    if (!ROOM_IDS.includes(roomId)) return false;
    const f = fixtures && typeof fixtures === "object" ? fixtures : {};
    roomFixtures.set(roomId, {
      colliders: [...(f.colliders ?? [])].map((c) => Object.freeze({ ...c, room: c.room ?? roomId })),
      interactables: [...(f.interactables ?? [])].map((c) => Object.freeze({ ...c, room: c.room ?? roomId })),
      nets: [...(f.nets ?? [])].map((n) => Object.freeze({ ...n, room: n.room ?? roomId })),
      decals: [...(f.decals ?? [])].map((d) => Object.freeze({ ...d })),
    });
    stateVersion += 1;
    return true;
  }

  function clearRoomFixtures(roomId) {
    const deleted = roomFixtures.delete(roomId);
    if (deleted) stateVersion += 1;
    return deleted;
  }

  function getRoomDecals() {
    return ensureCache().decals;
  }

  function raycastWalls(x1, y1, x2, y2) {
    if (!Number.isFinite(x1) || !Number.isFinite(y1) || !Number.isFinite(x2) || !Number.isFinite(y2)) {
      return { hits: [], wallCount: 0, closedGateCount: 0, distance: 0 };
    }
    const hits = [];
    let wallCount = 0;
    let closedGateCount = 0;
    const obstacles = ensureCache().wallAndGateObstacles;
    for (const obs of obstacles) {
      if (obs.solid === false) continue;
      const hit = raycastSegmentAabb(x1, y1, x2, y2, obs);
      if (hit) {
        hits.push({
          id: obs.id,
          kind: obs.kind,
          locked: Boolean(obs.locked),
          t: hit.t,
          x: hit.x,
          y: hit.y,
          nx: hit.nx,
          ny: hit.ny,
        });
        if (obs.kind === "gate" || obs.kind === "door") closedGateCount += 1;
        else wallCount += 1;
      }
    }
    hits.sort((a, b) => a.t - b.t);
    return {
      hits,
      wallCount,
      closedGateCount,
      distance: dist2D(x1, y1, x2, y2),
    };
  }

  function isPointInLockedRoom(x, y) {
    return aabbContains(HOTEL_ROOMS.LockedRoom, x, y);
  }

  function getColliderFootprintChecks() {
    return aabbIntersects;
  }

  return {
    getState: () => ({ ...state }),
    getStateVersion: () => stateVersion,
    setGates,
    nudgeOutOfClosedGates,
    registerRoomFixtures,
    clearRoomFixtures,
    getRoomDecals,
    roomAt,
    canEnterRoom,
    isPointInLockedRoom,
    getWalls,
    getColliders,
    getAllObjects,
    getNets,
    getSoccerWalls,
    getSoccerGates,
    getSkylights,
    getWindows,
    getLandmarks,
    getInteractables,
    isWalkable,
    raycastWalls,
    resolveCircleAabb,
    getColliderFootprintChecks,
  };
}
