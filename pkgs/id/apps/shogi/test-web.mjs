// Usage: node pkgs/id/apps/shogi/test-web.mjs after building the web target.
// Oracle: an independent shogi move generator in this file reads each
// position from the records' SFEN, applies the moves itself and counts the
// legal moves. It must agree with the browser WASM after every move of a
// long seeded game and of a checkmate game played with clicks, and the
// snapshot must round-trip.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// A refused command may explain itself in the saved notice, and changes
// nothing else.
const withoutNotice = (text) => {
  const doc = JSON.parse(text);
  delete doc.notice;
  return JSON.stringify(doc);
};

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/shogi-web.wasm", import.meta.url));

// Pieces: { s: 1 sente | 2 gote, k: "P" | "+P" | ... }.
const GOLD = [
  [-1, -1],
  [0, -1],
  [1, -1],
  [-1, 0],
  [1, 0],
  [0, 1],
];
const KING = [
  [-1, -1],
  [0, -1],
  [1, -1],
  [-1, 0],
  [1, 0],
  [-1, 1],
  [0, 1],
  [1, 1],
];
const DIAG = [
  [-1, -1],
  [1, -1],
  [-1, 1],
  [1, 1],
];
const ORTH = [
  [0, -1],
  [0, 1],
  [-1, 0],
  [1, 0],
];
const STEPS = {
  P: [[0, -1]],
  N: [
    [-1, -2],
    [1, -2],
  ],
  S: [
    [-1, -1],
    [0, -1],
    [1, -1],
    [-1, 1],
    [1, 1],
  ],
  G: GOLD,
  K: KING,
  "+P": GOLD,
  "+L": GOLD,
  "+N": GOLD,
  "+S": GOLD,
  "+B": ORTH,
  "+R": DIAG,
};
const SLIDES = { L: [[0, -1]], B: DIAG, R: ORTH, "+B": DIAG, "+R": ORTH };
const HAND = ["R", "B", "G", "S", "N", "L", "P"];
const FILES = "987654321";
const RANKS = "abcdefghi";
const name = (i) => FILES[i % 9] + RANKS[Math.floor(i / 9)];

function parseSfen(text) {
  const [board, turn, hands] = text.split(" ");
  const cells = [];
  for (const row of board.split("/")) {
    let plus = false;
    for (const ch of row) {
      if (ch === "+") plus = true;
      else if (/[0-9]/.test(ch))
        for (let i = 0; i < Number(ch); i++) cells.push(null);
      else {
        const up = ch.toUpperCase();
        cells.push({ s: ch === up ? 1 : 2, k: (plus ? "+" : "") + up });
        plus = false;
      }
    }
  }
  assert.equal(cells.length, 81);
  const hand = { 1: {}, 2: {} };
  for (const s of [1, 2]) for (const k of HAND) hand[s][k] = 0;
  if (hands !== "-") {
    let count = "";
    for (const ch of hands) {
      if (/[0-9]/.test(ch)) count += ch;
      else {
        const up = ch.toUpperCase();
        hand[ch === up ? 1 : 2][up] += count === "" ? 1 : Number(count);
        count = "";
      }
    }
  }
  return { cells, hand, turn: turn === "b" ? 1 : 2 };
}

function toSfen(pos, ply) {
  const rows = [];
  for (let r = 0; r < 9; r++) {
    let t = "",
      gap = 0;
    for (let c = 0; c < 9; c++) {
      const p = pos.cells[r * 9 + c];
      if (!p) gap++;
      else {
        t += (gap ? gap : "") + (p.s === 1 ? p.k : p.k.toLowerCase());
        gap = 0;
      }
    }
    rows.push(t + (gap ? gap : ""));
  }
  let h = "";
  for (const s of [1, 2])
    for (const k of HAND) {
      const n = pos.hand[s][k],
        l = s === 1 ? k : k.toLowerCase();
      if (n === 1) h += l;
      else if (n > 1) h += n + l;
    }
  return `${rows.join("/")} ${pos.turn === 1 ? "b" : "w"} ${h || "-"} ${ply + 1}`;
}

const flip = (s, [dx, dy]) => (s === 1 ? [dx, dy] : [dx, -dy]);
const far = (s, row) => (s === 1 ? row : 8 - row);
const deadEnd = (s, k, row) =>
  k === "P" || k === "L"
    ? far(s, row) === 0
    : k === "N"
      ? far(s, row) <= 1
      : false;
const canPromote = (k) => ["P", "L", "N", "S", "B", "R"].includes(k);
const zone = (s, row) => far(s, row) <= 2;

function attacked(cells, sq, by) {
  const r = Math.floor(sq / 9),
    c = sq % 9;
  for (let i = 0; i < 81; i++) {
    const p = cells[i];
    if (!p || p.s !== by) continue;
    const pr = Math.floor(i / 9),
      pc = i % 9;
    for (const d of STEPS[p.k] || []) {
      const [dx, dy] = flip(by, d);
      if (pc + dx === c && pr + dy === r) return true;
    }
    for (const d of SLIDES[p.k] || []) {
      const [dx, dy] = flip(by, d);
      let x = pc + dx,
        y = pr + dy;
      while (x >= 0 && x < 9 && y >= 0 && y < 9) {
        if (y * 9 + x === sq) return true;
        if (cells[y * 9 + x]) break;
        x += dx;
        y += dy;
      }
    }
  }
  return false;
}
const inCheck = (pos, s) => {
  const k = pos.cells.findIndex((p) => p && p.s === s && p.k === "K");
  return k >= 0 && attacked(pos.cells, k, 3 - s);
};

function pseudo(pos) {
  const s = pos.turn,
    out = [];
  pos.cells.forEach((p, i) => {
    if (!p || p.s !== s) return;
    const r = Math.floor(i / 9),
      c = i % 9,
      targets = [];
    for (const d of STEPS[p.k] || []) {
      const [dx, dy] = flip(s, d),
        x = c + dx,
        y = r + dy;
      if (x >= 0 && x < 9 && y >= 0 && y < 9 && pos.cells[y * 9 + x]?.s !== s)
        targets.push(y * 9 + x);
    }
    for (const d of SLIDES[p.k] || []) {
      const [dx, dy] = flip(s, d);
      let x = c + dx,
        y = r + dy;
      while (x >= 0 && x < 9 && y >= 0 && y < 9) {
        const t = pos.cells[y * 9 + x];
        if (t?.s === s) break;
        targets.push(y * 9 + x);
        if (t) break;
        x += dx;
        y += dy;
      }
    }
    for (const t of targets) {
      const row = Math.floor(t / 9);
      const optional = canPromote(p.k) && (zone(s, r) || zone(s, row));
      if (!deadEnd(s, p.k, row)) out.push({ from: i, to: t, promote: false });
      if (optional) out.push({ from: i, to: t, promote: true });
    }
  });
  for (const k of HAND) {
    if (!pos.hand[s][k]) continue;
    for (let t = 0; t < 81; t++) {
      if (pos.cells[t] || deadEnd(s, k, Math.floor(t / 9))) continue;
      if (
        k === "P" &&
        [...Array(9).keys()].some((r) => {
          const q = pos.cells[r * 9 + (t % 9)];
          return q && q.s === s && q.k === "P";
        })
      )
        continue;
      out.push({ drop: k, to: t });
    }
  }
  return out;
}

function apply(pos, m) {
  const s = pos.turn;
  const cells = pos.cells.slice();
  const hand = { 1: { ...pos.hand[1] }, 2: { ...pos.hand[2] } };
  if (m.drop) {
    hand[s][m.drop]--;
    cells[m.to] = { s, k: m.drop };
  } else {
    const cap = cells[m.to];
    if (cap) hand[s][cap.k.replace("+", "")]++;
    const p = cells[m.from];
    cells[m.from] = null;
    cells[m.to] = { s, k: m.promote ? "+" + p.k : p.k };
  }
  return { cells, hand, turn: 3 - s };
}

function legal(pos, deep = true) {
  const s = pos.turn;
  return pseudo(pos).filter((m) => {
    const next = apply(pos, m);
    if (inCheck(next, s)) return false;
    if (deep && m.drop === "P" && inCheck(next, 3 - s))
      return legal(next, false).length > 0;
    return true;
  });
}
const usi = (m) =>
  m.drop
    ? `${m.drop}*${name(m.to)}`
    : `${name(m.from)}${name(m.to)}${m.promote ? "+" : ""}`;

function check(game, mine, ply) {
  const rec = game.records();
  assert.equal(rec.sfen, toSfen(mine, ply), `ply ${ply}: positions differ`);
  assert.deepEqual(parseSfen(rec.sfen).cells, mine.cells);
  assert.deepEqual(
    rec.legal_moves.toSorted(),
    legal(mine).map(usi).toSorted(),
    `ply ${ply}: legal moves differ`,
  );
  assert.equal(rec.check, inCheck(mine, mine.turn));
  return rec;
}

// A long seeded game: the JS side picks each move from its own legal list.
let compared = 0;
{
  const game = await WebWasmApp.instantiate(bytes, 5n);
  let mine = parseSfen(game.records().sfen);
  let rng = 12345;
  let ply = 0;
  check(game, mine, 0);
  for (; ply < 80; ply++) {
    const moves = legal(mine);
    if (moves.length === 0) break;
    rng = (rng * 48271 + 31) % 2147483647;
    // Prefer captures and drops half the time so hands fill up and drops matter.
    const lively = moves.filter((m) => m.drop || mine.cells[m.to]);
    const pool = lively.length && rng % 2 === 0 ? lively : moves;
    const m = pool[rng % pool.length];
    for (const bad of ["5i5a", "P*5", "nonsense"]) {
      const before = withoutNotice(game.snapshot());
      game.update(1, bad);
      assert.equal(
        withoutNotice(game.snapshot()),
        before,
        `illegal move changed state: ${bad}`,
      );
    }
    game.update(1, usi(m));
    mine = apply(mine, m);
    const rec = check(game, mine, ply + 1);
    compared++;
    if (rec.status !== "play") break;
    if (ply % 10 === 0) {
      const saved = game.snapshot();
      const resumed = await WebWasmApp.instantiate(bytes, 0n);
      resumed.restore(saved);
      assert.equal(resumed.snapshot(), saved);
      assert.deepEqual(resumed.records(), game.records());
      assert.equal(resumed.view(), game.view());
    }
  }
}

// A checkmate in nine plies, played with clicks.
const click = (x, y, button = "primary") =>
  JSON.stringify({
    type: "pointer",
    event: "release",
    button,
    is_click: true,
    x,
    y,
  });
const at = (sq) => [FILES.indexOf(sq[0]), RANKS.indexOf(sq[1])];
{
  const game = await WebWasmApp.instantiate(bytes, 0n);
  let mine = parseSfen(game.records().sfen);
  const line = [
    "7g7f",
    "6c6d",
    "8h3c+",
    "5a5b",
    "3c4c",
    "5b5a",
    "4c6a",
    "5a4b",
    "G*4c",
  ];
  line.forEach((text, ply) => {
    const m = legal(mine).find((x) => usi(x) === text);
    assert.ok(m, `${text} is legal`);
    if (m.drop)
      game.update(
        1,
        click(
          ["P", "L", "N", "S", "G", "B", "R"].indexOf(m.drop),
          8 + mine.turn,
        ),
      );
    else game.update(1, click(...at(name(m.from))));
    game.update(
      1,
      click(...at(name(m.to)), m.promote ? "primary" : "secondary"),
    );
    mine = apply(mine, m);
    check(game, mine, ply + 1);
    compared++;
  });
  const done = game.records();
  assert.equal(done.status, "checkmate");
  assert.equal(done.check, true);
  assert.deepEqual(done.legal_moves, []);
  assert.equal(done.app_result.outcome, "sente_wins");
  const after = withoutNotice(game.snapshot());
  game.update(1, "4b3a");
  assert.equal(withoutNotice(game.snapshot()), after, "moves after checkmate are rejected");
}

console.log(
  `Shogi web WASM: ${compared} positions matched an independent move generator, and a nine-ply checkmate won by clicks`,
);
