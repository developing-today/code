import {dockNumber} from "../haven/address.mjs";

// Board numbers are shareable. Keep the generator and its random stream stable.
export const lastBoard = 999999;
export const arms = [1, 2, 4, 8]; // North, east, south, west.
const opposite = [4, 8, 1, 2];
const starts = [[6, 10, 12, 1, 6, 13, 2, 9, 1], [6, 5, 12, 1, 6, 14, 2, 12, 1]];

export function address(search) {
  const params = new URLSearchParams(search);
  const take = (key, limit) => {
    const raw = params.get(key);
    return /^[1-9][0-9]{0,5}$/.test(raw) && +raw <= limit ? +raw : 1;
  };
  return { board: take("board", lastBoard), dock: dockNumber(params.get("dock")) || 1 };
}

export function rotate(mask) {
  return ((mask << 1) & 15) | (mask >> 3);
}

export function neighbor(i, dir, size) {
  const col = i % size;
  if (dir === 0) return i < size ? -1 : i - size;
  if (dir === 1) return col === size - 1 ? -1 : i + 1;
  if (dir === 2) return i >= size * (size - 1) ? -1 : i + size;
  return col === 0 ? -1 : i - 1;
}

function randomFrom(board) {
  let state = Math.imul(board, 0x9e3779b1);
  return limit => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return Math.floor((state >>> 0) * limit / 0x100000000);
  };
}

function shuffle(items, pick) {
  for (let i = items.length - 1; i > 0; i--) {
    const j = pick(i + 1);
    [items[i], items[j]] = [items[j], items[i]];
  }
  return items;
}

function network(size, pick) {
  // A tree supplies exactly two half-edges per connection. If all relays
  // are powered, no half-edge is dangling. Avoid immovable four-way tiles.
  const cells = Array.from({length:size * size}, (_, i) => i);
  const edges = [];
  for (const i of cells) for (const dir of [1, 2]) {
    const j = neighbor(i, dir, size);
    if (j !== -1) edges.push([i, dir, j]);
  }
  for (let trial = 0; trial < 8; trial++) {
    const tiles = cells.map(() => 0);
    const group = [...cells];
    let joined = 0;
    for (const [i, dir, j] of shuffle(edges, pick)) {
      const a = group[i], b = group[j];
      if (a === b || (tiles[i] | arms[dir]) === 15 || (tiles[j] | opposite[dir]) === 15) continue;
      tiles[i] |= arms[dir];
      tiles[j] |= opposite[dir];
      for (const k of cells) if (group[k] === b) group[k] = a;
      if (++joined === cells.length - 1) return tiles;
    }
  }
  // Guaranteed fallback. Every non-corner cell has one parent closer to 0.
  const tiles = cells.map(() => 0);
  for (const i of cells.slice(1)) {
    const up = i % size === 0 || (i >= size && pick(2));
    tiles[i] |= up ? 1 : 8;
    tiles[i - (up ? size : 1)] |= up ? 4 : 2;
  }
  return tiles;
}

export function puzzle(board) {
  if (!Number.isInteger(board) || board < 1 || board > lastBoard) throw new RangeError("Invalid board");
  const size = board <= 3 ? 3 : board <= 10 ? 4 : board <= 21 ? 5 : 6;
  const pick = randomFrom(board);
  const source = Math.floor(size / 2) * (size + 1);
  const goal = board === 1 ? [...starts[0]] : network(size, pick);
  const tiles = board === 1 ? [...starts[1]] : [...goal];
  if (board > 1) {
    const order = shuffle(tiles.map((_, i) => i), pick);
    const count = Math.floor(tiles.length * (0.39 + 0.12 * (size - 3))) + pick(size);
    for (const i of order.slice(0, count)) {
      const turns = [5, 10].includes(tiles[i]) ? 1 : 1 + pick(3);
      for (let t = 0; t < turns; t++) tiles[i] = rotate(tiles[i]);
    }
    // A different connected solution is valid too. Break one edge if needed.
    if (powered({size, tiles, source}).size === tiles.length) tiles[source] = rotate(tiles[source]);
  }
  return { board, size, source, tiles, goal, turns:0, history:[] };
}

export function powered({ tiles, source, size }) {
  const lit = new Set([source]);
  for (const i of lit) {
    for (const d of [0, 1, 2, 3]) {
      const j = neighbor(i, d, size);
      if (j !== -1 && (tiles[i] & arms[d]) && (tiles[j] & opposite[d])) lit.add(j);
    }
  }
  return lit;
}

export function hint(game) {
  const lit = powered(game);
  if (lit.size === game.tiles.length) return null;
  const candidates = new Set(lit);
  for (const i of lit) for (let d = 0; d < 4; d++) {
    if (game.goal[i] & arms[d]) candidates.add(neighbor(i, d, game.size));
  }
  for (const i of candidates) {
    let mask = game.tiles[i];
    if (mask === game.goal[i]) continue;
    for (let turns = 1; turns <= 3; turns++) {
      mask = rotate(mask);
      if (mask === game.goal[i]) return { i, turns };
    }
  }
  throw new Error("No repair path");
}

export function turn(game, i) {
  if (!Number.isInteger(i) || i < 0 || i >= game.tiles.length || powered(game).size === game.tiles.length)
    return false;
  game.history.push(i);
  if (game.history.length > 1024) game.history.shift();
  game.tiles[i] = rotate(game.tiles[i]);
  game.turns++;
  return true;
}

export function undo(game) {
  if (!game.history.length) return false;
  const i = game.history.pop();
  game.tiles[i] = rotate(rotate(rotate(game.tiles[i])));
  game.turns--;
  return true;
}
