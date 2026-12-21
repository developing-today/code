// Pure-JS multi-tier alpha-beta minimax + heuristic engines for board games
// (`connect-four`, `reversi`, `mancala`, `chess`, `checkers`, `shogi`).
// Uses the isolated scratch `WebWasmApp` ABI (`restore`, `update`, `snapshot`,
// `records`) so the authoritative Roc game remains the final legality oracle.

const COL_ORDER = [3, 2, 4, 1, 5, 0, 6];

function parseJsonSafe(raw) {
  if (raw && typeof raw === "object") return raw;
  if (typeof raw !== "string" || !raw.trim().startsWith("{")) return null;
  try {
    return JSON.parse(raw);
  } catch {
    return null;
  }
}

function isGameFinished(id, rec) {
  if (!rec || typeof rec !== "object") return false;
  if (rec.winner) return true;
  if (id === "connect-four" && rec.plays === 42) return true;
  if ((id === "chess" || id === "checkers") && rec.phase && rec.phase !== "playing") return true;
  if (id === "shogi" && rec.status && rec.status !== "play") return true;
  return false;
}

function derivePid(id, snapshot, records) {
  if (id !== "chess" && id !== "checkers") return 1;
  const s = parseJsonSafe(snapshot);
  const turn = records?.turn || s?.turn;
  const pid = turn ? (s?.[turn + "_pid"] || records?.[turn + "_pid"]) : 0;
  if (Number.isInteger(pid) && pid > 0) return pid;
  return turn === "black" ? 2 : 1;
}

async function probeGuest(scratch, position, cmd, pid, cancelled, clock) {
  if (performance.now() >= clock.deadline) {
    await new Promise(resolve => setTimeout(resolve, 0));
    clock.deadline = performance.now() + 7;
  }
  if (cancelled() || typeof cmd !== "string" || !cmd) return null;
  scratch.restore(position);
  if (scratch.snapshot() !== position) return null;
  scratch.update(pid, cmd);
  const afterState = scratch.snapshot();
  const afterRec = scratch.records();
  if (!afterRec || afterState === position) return null;
  return { state: afterState, records: afterRec };
}

async function confirmCandidate(scratch, snapshot, candidates, pid, cancelled, clock) {
  for (const cmd of candidates) {
    if (cancelled()) return null;
    const res = await probeGuest(scratch, snapshot, cmd, pid, cancelled, clock);
    if (res) return cmd;
  }
  return null;
}

// ============================================================================
// Connect Four (6 rows x 7 cols, row 0 top .. row 5 bottom, '-' / '.' / 'X' / 'O')
// ============================================================================

function decodeConnectFour(snapshot, records) {
  const b = typeof snapshot === "string" && snapshot.length === 42 && /^[-.XO]+$/.test(snapshot)
    ? snapshot
    : (typeof records?.board === "string" && records.board.length === 42 && /^[-.XO]+$/.test(records.board)
      ? records.board : null);
  if (!b) return null;
  let xs = 0;
  let os = 0;
  const cells = new Int8Array(42);
  for (let i = 0; i < 42; i++) {
    if (b[i] === "X") { cells[i] = 1; xs++; }
    else if (b[i] === "O") { cells[i] = -1; os++; }
  }
  const turn = xs <= os ? 1 : -1;
  return { cells, turn, plies: xs + os };
}

function c4DropRow(cells, col) {
  for (let r = 5; r >= 0; r--) {
    if (cells[r * 7 + col] === 0) return r;
  }
  return -1;
}

function c4Wins(cells, player) {
  for (let r = 0; r < 6; r++) {
    for (let c = 0; c < 7; c++) {
      if (cells[r * 7 + c] !== player) continue;
      if (c + 3 < 7 && cells[r * 7 + c + 1] === player && cells[r * 7 + c + 2] === player && cells[r * 7 + c + 3] === player) return true;
      if (r + 3 < 6 && cells[(r + 1) * 7 + c] === player && cells[(r + 2) * 7 + c] === player && cells[(r + 3) * 7 + c] === player) return true;
      if (r + 3 < 6 && c + 3 < 7 && cells[(r + 1) * 7 + c + 1] === player && cells[(r + 2) * 7 + c + 2] === player && cells[(r + 3) * 7 + c + 3] === player) return true;
      if (r + 3 < 6 && c - 3 >= 0 && cells[(r + 1) * 7 + c - 1] === player && cells[(r + 2) * 7 + c - 2] === player && cells[(r + 3) * 7 + c - 3] === player) return true;
    }
  }
  return false;
}

function c4Eval(cells, perspective) {
  let score = 0;
  for (let r = 0; r < 6; r++) {
    const v = cells[r * 7 + 3];
    if (v === perspective) score += 6;
    else if (v === -perspective) score -= 6;
  }
  const scoreWindow = (a, b, c, d) => {
    let me = 0;
    let opp = 0;
    for (const v of [a, b, c, d]) {
      if (v === perspective) me++;
      else if (v === -perspective) opp++;
    }
    if (me && opp) return;
    if (me === 4) score += 10000;
    else if (me === 3) score += 120;
    else if (me === 2) score += 14;
    else if (opp === 4) score -= 10000;
    else if (opp === 3) score -= 140;
    else if (opp === 2) score -= 14;
  };
  for (let r = 0; r < 6; r++) {
    for (let c = 0; c < 4; c++) scoreWindow(cells[r * 7 + c], cells[r * 7 + c + 1], cells[r * 7 + c + 2], cells[r * 7 + c + 3]);
  }
  for (let c = 0; c < 7; c++) {
    for (let r = 0; r < 3; r++) scoreWindow(cells[r * 7 + c], cells[(r + 1) * 7 + c], cells[(r + 2) * 7 + c], cells[(r + 3) * 7 + c]);
  }
  for (let r = 0; r < 3; r++) {
    for (let c = 0; c < 4; c++) {
      scoreWindow(cells[r * 7 + c], cells[(r + 1) * 7 + c + 1], cells[(r + 2) * 7 + c + 2], cells[(r + 3) * 7 + c + 3]);
      scoreWindow(cells[(r + 3) * 7 + c], cells[(r + 2) * 7 + c + 1], cells[(r + 1) * 7 + c + 2], cells[r * 7 + c + 3]);
    }
  }
  return score;
}

function c4Negamax(cells, player, depth, alpha, beta, deadline) {
  if (c4Wins(cells, player)) return 100000 + depth * 100;
  if (c4Wins(cells, -player)) return -100000 - depth * 100;
  if (depth === 0 || performance.now() > deadline) return c4Eval(cells, player);

  let any = false;
  let best = -Infinity;
  for (const col of COL_ORDER) {
    const row = c4DropRow(cells, col);
    if (row < 0) continue;
    any = true;
    cells[row * 7 + col] = player;
    const val = -c4Negamax(cells, -player, depth - 1, -beta, -alpha, deadline);
    cells[row * 7 + col] = 0;
    if (val > best) best = val;
    if (best > alpha) alpha = best;
    if (alpha >= beta) break;
  }
  return any ? best : 0;
}

async function chooseConnectFourStrategic(scratch, snapshot, difficulty, cancelled, root, clock) {
  const legal = [];
  for (const col of COL_ORDER) {
    if (cancelled()) return null;
    const cmd = String(col);
    const res = await probeGuest(scratch, snapshot, cmd, 1, cancelled, clock);
    if (!res) continue;
    if (res.records?.winner && res.records.winner !== "draw") return cmd;
    legal.push({ cmd, col, res });
  }
  if (!legal.length) return null;

  const decoded = decodeConnectFour(snapshot, root);
  if (decoded) {
    const { cells, turn } = decoded;
    for (const item of legal) {
      const row = c4DropRow(cells, item.col);
      if (row < 0) continue;
      cells[row * 7 + item.col] = -turn;
      const oppWin = c4Wins(cells, -turn);
      cells[row * 7 + item.col] = 0;
      if (oppWin) return item.cmd;
    }

    const depth = difficulty === "master" ? 6 : 4;
    const searchDeadline = performance.now() + (difficulty === "master" ? 160 : 75);
    const scored = [];
    for (const item of legal) {
      if (cancelled()) return null;
      const row = c4DropRow(cells, item.col);
      if (row < 0) {
        scored.push({ cmd: item.cmd, score: -Infinity });
        continue;
      }
      cells[row * 7 + item.col] = turn;
      const score = c4Wins(cells, turn)
        ? 1000000
        : -c4Negamax(cells, -turn, depth - 1, -Infinity, Infinity, searchDeadline);
      cells[row * 7 + item.col] = 0;
      scored.push({ cmd: item.cmd, score });
    }
    scored.sort((a, b) => b.score - a.score);
    return scored[0].cmd;
  }

  let fallback = legal[0].cmd;
  let bestScore = -Infinity;
  for (const item of legal) {
    if (cancelled()) return null;
    let oppCanWin = false;
    for (const col2 of COL_ORDER) {
      const r2 = await probeGuest(scratch, item.res.state, String(col2), 1, cancelled, clock);
      if (r2?.records?.winner && r2.records.winner !== "draw") {
        oppCanWin = true;
        break;
      }
    }
    const sc = (oppCanWin ? -1000 : 0) + (3 - Math.abs(item.col - 3));
    if (sc > bestScore) {
      bestScore = sc;
      fallback = item.cmd;
    }
  }
  return fallback;
}

// ============================================================================
// Reversi (8x8 '-' / '.' / 'X' / 'O')
// ============================================================================

const REVERSI_WEIGHTS = [
  120, -24, 20,  5,  5, 20, -24, 120,
  -24, -40, -5, -5, -5, -5, -40, -24,
   20,  -5, 15,  3,  3, 15,  -5,  20,
    5,  -5,  3,  3,  3,  3,  -5,   5,
    5,  -5,  3,  3,  3,  3,  -5,   5,
   20,  -5, 15,  3,  3, 15,  -5,  20,
  -24, -40, -5, -5, -5, -5, -40, -24,
  120, -24, 20,  5,  5, 20, -24, 120,
];
const REV_DIRS = [-9, -8, -7, -1, 1, 7, 8, 9];

function decodeReversiBoard(records, snapshot) {
  const b = typeof records?.board === "string" && records.board.length === 64
    ? records.board
    : (typeof snapshot === "string" && snapshot.length >= 64
      ? (snapshot.match(/[-.XO]{64}/)?.[0] ?? null)
      : null);
  if (!b) return null;
  const cells = new Int8Array(64);
  for (let i = 0; i < 64; i++) {
    if (b[i] === "X") cells[i] = 1;
    else if (b[i] === "O") cells[i] = -1;
  }
  const turn = records?.turn === "X" ? 1 : records?.turn === "O" ? -1 : -1;
  return { cells, turn };
}

function reversiFlips(cells, idx, player) {
  if (cells[idx] !== 0) return null;
  const r0 = Math.floor(idx / 8);
  const c0 = idx % 8;
  const flipped = [];
  for (const dir of REV_DIRS) {
    const dr = dir === -9 || dir === -8 || dir === -7 ? -1 : dir === 7 || dir === 8 || dir === 9 ? 1 : 0;
    const dc = dir === -9 || dir === -1 || dir === 7 ? -1 : dir === -7 || dir === 1 || dir === 9 ? 1 : 0;
    let r = r0 + dr;
    let c = c0 + dc;
    const line = [];
    while (r >= 0 && r < 8 && c >= 0 && c < 8) {
      const p = r * 8 + c;
      if (cells[p] === -player) {
        line.push(p);
        r += dr;
        c += dc;
      } else if (cells[p] === player) {
        if (line.length) flipped.push(...line);
        break;
      } else {
        break;
      }
    }
  }
  return flipped.length ? flipped : null;
}

function reversiLegal(cells, player) {
  const moves = [];
  for (let i = 0; i < 64; i++) {
    const flips = reversiFlips(cells, i, player);
    if (flips) moves.push({ idx: i, flips });
  }
  return moves;
}

function reversiEval(cells, player) {
  let empty = 0;
  let myCount = 0;
  let oppCount = 0;
  let pos = 0;
  for (let i = 0; i < 64; i++) {
    const v = cells[i];
    if (v === 0) { empty++; continue; }
    if (v === player) myCount++;
    else oppCount++;
    let w = REVERSI_WEIGHTS[i];
    if (i === 9 && cells[0] !== 0) w = cells[0] === player ? 12 : -10;
    if (i === 14 && cells[7] !== 0) w = cells[7] === player ? 12 : -10;
    if (i === 49 && cells[56] !== 0) w = cells[56] === player ? 12 : -10;
    if (i === 54 && cells[63] !== 0) w = cells[63] === player ? 12 : -10;
    pos += v === player ? w : -w;
  }
  if (empty === 0) return (myCount - oppCount) * 10000;
  const mobility = reversiLegal(cells, player).length - reversiLegal(cells, -player).length;
  return empty <= 12 ? pos + (myCount - oppCount) * 28 + mobility * 10 : pos + mobility * 14;
}

function reversiNegamax(cells, player, depth, alpha, beta, passed, deadline) {
  if (depth === 0 || performance.now() > deadline) return reversiEval(cells, player);
  const moves = reversiLegal(cells, player);
  if (!moves.length) {
    if (passed) {
      let diff = 0;
      for (let i = 0; i < 64; i++) diff += cells[i] * player;
      return diff * 10000;
    }
    return -reversiNegamax(cells, -player, depth - 1, -beta, -alpha, true, deadline);
  }
  moves.sort((a, b) => REVERSI_WEIGHTS[b.idx] - REVERSI_WEIGHTS[a.idx]);
  let best = -Infinity;
  for (const m of moves) {
    cells[m.idx] = player;
    for (const p of m.flips) cells[p] = player;
    const val = -reversiNegamax(cells, -player, depth - 1, -beta, -alpha, false, deadline);
    for (const p of m.flips) cells[p] = -player;
    cells[m.idx] = 0;
    if (val > best) best = val;
    if (best > alpha) alpha = best;
    if (alpha >= beta) break;
  }
  return best;
}

async function chooseReversiStrategic(scratch, snapshot, difficulty, cancelled, root, clock) {
  const decoded = decodeReversiBoard(root, snapshot);
  if (decoded) {
    const { cells, turn } = decoded;
    const moves = reversiLegal(cells, turn);
    if (moves.length) {
      let empty = 0;
      for (let i = 0; i < 64; i++) if (cells[i] === 0) empty++;
      const depth = difficulty === "master" ? (empty <= 10 ? 10 : 5) : 3;
      const searchDeadline = performance.now() + (difficulty === "master" ? 180 : 75);
      const scored = [];
      for (const m of moves) {
        if (cancelled()) return null;
        cells[m.idx] = turn;
        for (const p of m.flips) cells[p] = turn;
        const score = -reversiNegamax(cells, -turn, depth - 1, -Infinity, Infinity, false, searchDeadline);
        for (const p of m.flips) cells[p] = -turn;
        cells[m.idx] = 0;
        const r = Math.floor(m.idx / 8);
        const c = m.idx % 8;
        scored.push({ cmd: `${r}${c}`, score });
      }
      scored.sort((a, b) => b.score - a.score);
      const verified = await confirmCandidate(scratch, snapshot, scored.map(s => s.cmd), 1, cancelled, clock);
      if (verified) return verified;
    }
  }

  let fallback = null;
  let best = -Infinity;
  const corners = new Set([0, 7, 56, 63]);
  const indices = Array.isArray(root?.choices) && root.choices.length
    ? root.choices
    : Array.from({ length: 64 }, (_, i) => i);
  for (const i of indices) {
    if (cancelled()) return null;
    const r = Math.floor(i / 8);
    const c = i % 8;
    const cmd = `${r}${c}`;
    const res = await probeGuest(scratch, snapshot, cmd, 1, cancelled, clock);
    if (!res) continue;
    let score = REVERSI_WEIGHTS[i];
    if (corners.has(i)) score += 200;
    if (res.records?.winner === root?.turn) score += 10000;
    if (score > best) {
      best = score;
      fallback = cmd;
    }
  }
  return fallback;
}

// ============================================================================
// Mancala ("1".."6", snapshot "<turn><28 digits><plays>", records { pits, turn })
// ============================================================================

function decodeMancala(snapshot, records) {
  if (records && Array.isArray(records.pits) && records.pits.length === 14 && (records.turn === "X" || records.turn === "O")) {
    return { pits: records.pits.slice(), turn: records.turn };
  }
  if (typeof snapshot === "string" && snapshot.length >= 29 && (snapshot[0] === "X" || snapshot[0] === "O")) {
    const pits = [];
    for (let i = 0; i < 14; i++) {
      const n = Number(snapshot.slice(1 + i * 2, 3 + i * 2));
      if (!Number.isInteger(n)) return null;
      pits.push(n);
    }
    return { pits, turn: snapshot[0] };
  }
  return null;
}

function mancalaApply(pits, turn, digit) {
  const base = turn === "X" ? 0 : 7;
  const ownStore = turn === "X" ? 6 : 13;
  const oppStore = turn === "X" ? 13 : 6;
  const start = base + digit - 1;
  let seeds = pits[start];
  if (seeds <= 0) return null;

  const next = pits.slice();
  next[start] = 0;
  let pos = start;
  while (seeds > 0) {
    pos = (pos + 1) % 14;
    if (pos === oppStore) continue;
    next[pos] += 1;
    seeds -= 1;
  }

  if (pos >= base && pos < base + 6 && next[pos] === 1 && next[12 - pos] > 0) {
    next[ownStore] += 1 + next[12 - pos];
    next[pos] = 0;
    next[12 - pos] = 0;
  }

  let sumX = 0;
  let sumO = 0;
  for (let i = 0; i < 6; i++) sumX += next[i];
  for (let i = 7; i < 13; i++) sumO += next[i];
  if (sumX === 0 || sumO === 0) {
    next[6] += sumX;
    next[13] += sumO;
    for (let i = 0; i < 6; i++) next[i] = 0;
    for (let i = 7; i < 13; i++) next[i] = 0;
    return { pits: next, turn: "-", over: true, extraTurn: false };
  }

  const extraTurn = pos === ownStore;
  return { pits: next, turn: extraTurn ? turn : (turn === "X" ? "O" : "X"), over: false, extraTurn };
}

function mancalaEval(pits, rootSide) {
  const myStore = rootSide === "X" ? pits[6] : pits[13];
  const oppStore = rootSide === "X" ? pits[13] : pits[6];
  const myBase = rootSide === "X" ? 0 : 7;
  const oppBase = rootSide === "X" ? 7 : 0;
  let myRow = 0;
  let oppRow = 0;
  let tempo = 0;
  for (let i = 0; i < 6; i++) {
    myRow += pits[myBase + i];
    oppRow += pits[oppBase + i];
    if (pits[myBase + i] === 6 - i) tempo += 6;
    if (pits[oppBase + i] === 6 - i) tempo -= 6;
  }
  return (myStore - oppStore) * 18 + (myRow - oppRow) * 2 + tempo;
}

function mancalaSearch(pits, turn, rootSide, depth, alpha, beta, deadline) {
  if (turn === "-" || depth === 0 || performance.now() > deadline) {
    return mancalaEval(pits, rootSide);
  }
  const maximizing = turn === rootSide;
  let best = maximizing ? -Infinity : Infinity;
  for (let d = 6; d >= 1; d--) {
    const step = mancalaApply(pits, turn, d);
    if (!step) continue;
    const child = step.over
      ? ((rootSide === "X" ? step.pits[6] - step.pits[13] : step.pits[13] - step.pits[6]) * 1000 + depth)
      : mancalaSearch(step.pits, step.turn, rootSide, depth - 1, alpha, beta, deadline);
    if (maximizing) {
      if (child > best) best = child;
      if (best > alpha) alpha = best;
    } else {
      if (child < best) best = child;
      if (best < beta) beta = best;
    }
    if (alpha >= beta) break;
  }
  return best === Infinity || best === -Infinity ? mancalaEval(pits, rootSide) : best;
}

async function chooseMancala(scratch, snapshot, difficulty, cancelled, root, clock) {
  const decoded = decodeMancala(snapshot, root);
  if (!decoded || decoded.turn === "-") {
    return confirmCandidate(scratch, snapshot, ["6", "5", "4", "3", "2", "1"], 1, cancelled, clock);
  }

  const { pits, turn } = decoded;
  const legal = [];
  for (let d = 6; d >= 1; d--) {
    const step = mancalaApply(pits, turn, d);
    if (step) legal.push({ cmd: String(d), d, step });
  }
  if (!legal.length) return null;

  if (difficulty === "easy") {
    const shuffled = legal.slice().sort(() => Math.random() - 0.5);
    return confirmCandidate(scratch, snapshot, shuffled.map(x => x.cmd), 1, cancelled, clock);
  }

  const maxDepth = difficulty === "master" ? 8 : difficulty === "club" ? 6 : 2;
  const searchDeadline = performance.now() + (difficulty === "master" ? 160 : 75);
  let ordered = legal.slice();

  for (let curDepth = 1; curDepth <= maxDepth; curDepth++) {
    if (curDepth > 1 && performance.now() > searchDeadline) break;
    let alpha = -Infinity;
    const roundScores = [];
    let completed = true;
    for (const item of ordered) {
      if (cancelled() || (curDepth > 1 && performance.now() > searchDeadline)) {
        completed = false;
        break;
      }
      const { step } = item;
      let score;
      if (step.over) {
        score = (turn === "X" ? step.pits[6] - step.pits[13] : step.pits[13] - step.pits[6]) * 1000 + curDepth;
      } else {
        score = mancalaSearch(
          step.pits, step.turn, turn, curDepth - 1, curDepth > 1 ? alpha : -Infinity, Infinity, searchDeadline,
        );
      }
      if (score > alpha) alpha = score;
      roundScores.push({ item, score });
    }
    if (cancelled()) return null;
    if (completed || curDepth === 1) {
      roundScores.sort((a, b) => b.score - a.score);
      ordered = roundScores.map(r => r.item);
    }
    if (!completed) break;
  }
  return confirmCandidate(scratch, snapshot, ordered.map(x => x.cmd), 1, cancelled, clock);
}

// ============================================================================
// Checkers ("a3b4", snapshot JSON { phase, board, turn, sel, chain })
// ============================================================================

function sqToCoord(sq) {
  const r = Math.floor(sq / 8);
  const c = sq % 8;
  return String.fromCharCode(97 + c) + String(8 - r);
}

function decodeCheckers(snapshot, records) {
  const data = parseJsonSafe(snapshot) || (records && typeof records === "object" ? records : null);
  if (!data || typeof data.board !== "string" || data.board.length !== 64) return null;
  if (data.phase && data.phase !== "playing") return null;
  return {
    board: data.board.split(""),
    turn: data.turn === "black" ? "black" : "red",
    sel: Number.isInteger(data.sel) ? data.sel : 0,
    chain: data.chain === 1 || data.chain === true,
  };
}

function isCheckersMine(ch, side) {
  return side === "red" ? (ch === "o" || ch === "O") : (ch === "x" || ch === "X");
}

function isCheckersKing(ch) {
  return ch === "O" || ch === "X";
}

function checkersDirs(ch, side) {
  if (isCheckersKing(ch)) return [[-1, -1], [-1, 1], [1, -1], [1, 1]];
  return side === "red" ? [[-1, -1], [-1, 1]] : [[1, -1], [1, 1]];
}

function collectJumpChains(board, sq, piece, side, curLandings, curCaptured, out) {
  const r = Math.floor(sq / 8);
  const c = sq % 8;
  let extended = false;
  for (const [dr, dc] of checkersDirs(piece, side)) {
    const mr = r + dr;
    const mc = c + dc;
    const lr = r + 2 * dr;
    const lc = c + 2 * dc;
    if (lr < 0 || lr >= 8 || lc < 0 || lc >= 8) continue;
    const mid = mr * 8 + mc;
    const land = lr * 8 + lc;
    const midCh = board[mid];
    if (midCh === "." || isCheckersMine(midCh, side) || curCaptured.includes(mid)) continue;
    if (board[land] !== "." && !(land === sq && curLandings.length === 0)) continue;

    extended = true;
    const promoted = (side === "red" && lr === 0 && piece === "o") || (side === "black" && lr === 7 && piece === "x");
    if (promoted) {
      out.push({
        from: curLandings.length ? curLandings[0] : sq,
        landings: [...curLandings, land],
        captured: [...curCaptured, mid],
      });
    } else {
      const prevLand = board[land];
      const prevSq = board[sq];
      const prevMid = board[mid];
      board[sq] = ".";
      board[mid] = ".";
      board[land] = piece;
      collectJumpChains(board, land, piece, side, [...curLandings, land], [...curCaptured, mid], out);
      board[sq] = prevSq;
      board[mid] = prevMid;
      board[land] = prevLand;
    }
  }
  if (!extended && curLandings.length > 0) {
    out.push({ from: sq, landings: curLandings, captured: curCaptured });
  }
}

function checkersLegalMoves(board, side, forcedStart = null) {
  const jumps = [];
  const steps = [];
  for (let sq = 0; sq < 64; sq++) {
    if (forcedStart !== null && sq !== forcedStart) continue;
    const ch = board[sq];
    if (!isCheckersMine(ch, side)) continue;

    const chains = [];
    collectJumpChains(board, sq, ch, side, [], [], chains);
    for (const chn of chains) {
      jumps.push({ from: sq, to: chn.landings[chn.landings.length - 1], captured: chn.captured });
    }
    if (forcedStart === null && jumps.length === 0) {
      const r = Math.floor(sq / 8);
      const c = sq % 8;
      for (const [dr, dc] of checkersDirs(ch, side)) {
        const nr = r + dr;
        const nc = c + dc;
        if (nr < 0 || nr >= 8 || nc < 0 || nc >= 8) continue;
        const to = nr * 8 + nc;
        if (board[to] === ".") steps.push({ from: sq, to, captured: [] });
      }
    }
  }
  return jumps.length ? jumps : steps;
}

function checkersApply(board, side, move) {
  const next = board.slice();
  let piece = next[move.from];
  next[move.from] = ".";
  for (const cap of move.captured) next[cap] = ".";
  const r = Math.floor(move.to / 8);
  if (side === "red" && r === 0 && piece === "o") piece = "O";
  if (side === "black" && r === 7 && piece === "x") piece = "X";
  next[move.to] = piece;
  return next;
}

function checkersEval(board, side) {
  let score = 0;
  for (let sq = 0; sq < 64; sq++) {
    const ch = board[sq];
    if (ch === ".") continue;
    const r = Math.floor(sq / 8);
    const c = sq % 8;
    const center = (c >= 2 && c <= 5 && r >= 2 && r <= 5) ? 14 : 0;
    const backBonus = (ch === "o" && r === 7) || (ch === "x" && r === 0) ? 18 : 0;
    const advance = ch === "o" ? (7 - r) * 5 : ch === "x" ? r * 5 : 0;
    const val = (isCheckersKing(ch) ? 310 : 100) + center + backBonus + advance;
    if (isCheckersMine(ch, side)) score += val;
    else score -= val;
  }
  return score;
}

function checkersNegamax(board, side, depth, alpha, beta, deadline) {
  const moves = checkersLegalMoves(board, side, null);
  if (!moves.length) return -90000 - depth * 100;
  if (depth === 0 || performance.now() > deadline) return checkersEval(board, side);
  moves.sort((a, b) => b.captured.length - a.captured.length);
  const enemy = side === "red" ? "black" : "red";
  let best = -Infinity;
  for (const m of moves) {
    const nb = checkersApply(board, side, m);
    const val = -checkersNegamax(nb, enemy, depth - 1, -beta, -alpha, deadline);
    if (val > best) best = val;
    if (best > alpha) alpha = best;
    if (alpha >= beta) break;
  }
  return best;
}

async function chooseCheckers(scratch, snapshot, difficulty, cancelled, root, clock) {
  const state = decodeCheckers(snapshot, root);
  if (!state) return null;
  const moves = checkersLegalMoves(state.board, state.turn, state.chain ? state.sel : null);
  if (!moves.length) return null;
  const pid = derivePid("checkers", snapshot, root);

  if (difficulty === "easy") {
    const shuffled = moves.slice().sort(() => Math.random() - 0.5);
    return confirmCandidate(scratch, snapshot, shuffled.map(m => sqToCoord(m.from) + sqToCoord(m.to)), pid, cancelled, clock);
  }

  const depth = difficulty === "master" ? 6 : difficulty === "club" ? 4 : 2;
  const searchDeadline = performance.now() + (difficulty === "master" ? 180 : 80);
  const enemy = state.turn === "red" ? "black" : "red";
  const scored = moves.map(m => {
    const nb = checkersApply(state.board, state.turn, m);
    const score = -checkersNegamax(nb, enemy, depth - 1, -Infinity, Infinity, searchDeadline);
    return { cmd: sqToCoord(m.from) + sqToCoord(m.to), score };
  });
  scored.sort((a, b) => b.score - a.score);
  return confirmCandidate(scratch, snapshot, scored.map(x => x.cmd), pid, cancelled, clock);
}

// ============================================================================
// Chess (UCI "e2e4", "e7e8q", snapshot JSON { phase, board, castling, ep, turn })
// ============================================================================

const PIECE_VALUES = { p: 100, n: 320, b: 335, r: 500, q: 900, k: 20000 };
const KNIGHT_STEPS = [[-2, -1], [-2, 1], [-1, -2], [-1, 2], [1, -2], [1, 2], [2, -1], [2, 1]];
const BISHOP_DIRS = [[-1, -1], [-1, 1], [1, -1], [1, 1]];
const ROOK_DIRS = [[-1, 0], [1, 0], [0, -1], [0, 1]];
const KING_STEPS = [...BISHOP_DIRS, ...ROOK_DIRS];

function decodeChess(snapshot, records) {
  const s = parseJsonSafe(snapshot);
  const r = records && typeof records === "object" ? records : null;
  const src = (s && typeof s.board === "string" && s.board.length === 64) ? s
    : (r && typeof r.board === "string" && r.board.length === 64) ? r : null;
  if (!src) return null;
  if (src.phase && src.phase !== "playing") return null;
  return {
    board: src.board.split(""),
    turn: src.turn === "black" ? "black" : "white",
    castling: Number.isInteger(src.castling) ? src.castling : 0,
    ep: Number.isInteger(src.ep) ? src.ep : 64,
  };
}

function isChessWhite(ch) { return ch >= "A" && ch <= "Z"; }
function isChessSide(ch, side) { return ch !== "." && (side === "white" ? isChessWhite(ch) : !isChessWhite(ch)); }

function chessSquareAttacked(board, sq, bySide) {
  const r = Math.floor(sq / 8);
  const c = sq % 8;
  const pawnCh = bySide === "white" ? "P" : "p";
  const pawnDir = bySide === "white" ? 1 : -1;
  for (const dc of [-1, 1]) {
    const pr = r + pawnDir;
    const pc = c + dc;
    if (pr >= 0 && pr < 8 && pc >= 0 && pc < 8 && board[pr * 8 + pc] === pawnCh) return true;
  }
  const knightCh = bySide === "white" ? "N" : "n";
  for (const [dr, dc] of KNIGHT_STEPS) {
    const nr = r + dr;
    const nc = c + dc;
    if (nr >= 0 && nr < 8 && nc >= 0 && nc < 8 && board[nr * 8 + nc] === knightCh) return true;
  }
  const kingCh = bySide === "white" ? "K" : "k";
  for (const [dr, dc] of KING_STEPS) {
    const nr = r + dr;
    const nc = c + dc;
    if (nr >= 0 && nr < 8 && nc >= 0 && nc < 8 && board[nr * 8 + nc] === kingCh) return true;
  }
  const diagQ = bySide === "white" ? "Q" : "q";
  const diagB = bySide === "white" ? "B" : "b";
  for (const [dr, dc] of BISHOP_DIRS) {
    let nr = r + dr;
    let nc = c + dc;
    while (nr >= 0 && nr < 8 && nc >= 0 && nc < 8) {
      const ch = board[nr * 8 + nc];
      if (ch !== ".") {
        if (ch === diagB || ch === diagQ) return true;
        break;
      }
      nr += dr;
      nc += dc;
    }
  }
  const orthR = bySide === "white" ? "R" : "r";
  for (const [dr, dc] of ROOK_DIRS) {
    let nr = r + dr;
    let nc = c + dc;
    while (nr >= 0 && nr < 8 && nc >= 0 && nc < 8) {
      const ch = board[nr * 8 + nc];
      if (ch !== ".") {
        if (ch === orthR || ch === diagQ) return true;
        break;
      }
      nr += dr;
      nc += dc;
    }
  }
  return false;
}

function chessInCheck(board, side) {
  const k = side === "white" ? "K" : "k";
  const kSq = board.indexOf(k);
  if (kSq < 0) return false;
  return chessSquareAttacked(board, kSq, side === "white" ? "black" : "white");
}

function chessPseudoMoves(pos) {
  const { board, turn, castling, ep } = pos;
  const moves = [];
  const enemy = turn === "white" ? "black" : "white";
  for (let sq = 0; sq < 64; sq++) {
    const ch = board[sq];
    if (!isChessSide(ch, turn)) continue;
    const r = Math.floor(sq / 8);
    const c = sq % 8;
    const lower = ch.toLowerCase();

    if (lower === "p") {
      const dir = turn === "white" ? -1 : 1;
      const startRank = turn === "white" ? 6 : 1;
      const promoRank = turn === "white" ? 0 : 7;
      const nr = r + dir;
      if (nr >= 0 && nr < 8) {
        const fwd = nr * 8 + c;
        if (board[fwd] === ".") {
          if (nr === promoRank) {
            moves.push({ from: sq, to: fwd, promo: "q", score: 850 });
          } else {
            moves.push({ from: sq, to: fwd, promo: "", score: 0 });
            if (r === startRank) {
              const fwd2 = (nr + dir) * 8 + c;
              if (board[fwd2] === ".") moves.push({ from: sq, to: fwd2, promo: "", epTarget: fwd, score: 5 });
            }
          }
        }
        for (const dc of [-1, 1]) {
          const nc = c + dc;
          if (nc < 0 || nc >= 8) continue;
          const capSq = nr * 8 + nc;
          const target = board[capSq];
          if (isChessSide(target, enemy)) {
            const val = (PIECE_VALUES[target.toLowerCase()] || 100) + (nr === promoRank ? 800 : 0);
            moves.push({ from: sq, to: capSq, promo: nr === promoRank ? "q" : "", score: val });
          } else if (capSq === ep) {
            moves.push({ from: sq, to: capSq, promo: "", isEp: true, score: 110 });
          }
        }
      }
    } else if (lower === "n") {
      for (const [dr, dc] of KNIGHT_STEPS) {
        const nr = r + dr;
        const nc = c + dc;
        if (nr < 0 || nr >= 8 || nc < 0 || nc >= 8) continue;
        const to = nr * 8 + nc;
        const target = board[to];
        if (isChessSide(target, turn)) continue;
        moves.push({ from: sq, to, promo: "", score: target === "." ? 5 : PIECE_VALUES[target.toLowerCase()] * 10 });
      }
    } else if (lower === "k") {
      for (const [dr, dc] of KING_STEPS) {
        const nr = r + dr;
        const nc = c + dc;
        if (nr < 0 || nr >= 8 || nc < 0 || nc >= 8) continue;
        const to = nr * 8 + nc;
        const target = board[to];
        if (isChessSide(target, turn)) continue;
        moves.push({ from: sq, to, promo: "", score: target === "." ? 0 : PIECE_VALUES[target.toLowerCase()] * 10 });
      }
      if (turn === "white" && sq === 60 && !chessSquareAttacked(board, 60, "black")) {
        if ((castling & 1) && board[61] === "." && board[62] === "." && board[63] === "R" &&
            !chessSquareAttacked(board, 61, "black") && !chessSquareAttacked(board, 62, "black")) {
          moves.push({ from: 60, to: 62, promo: "", castle: "wk", score: 65 });
        }
        if ((castling & 2) && board[59] === "." && board[58] === "." && board[57] === "." && board[56] === "R" &&
            !chessSquareAttacked(board, 59, "black") && !chessSquareAttacked(board, 58, "black")) {
          moves.push({ from: 60, to: 58, promo: "", castle: "wq", score: 60 });
        }
      } else if (turn === "black" && sq === 4 && !chessSquareAttacked(board, 4, "white")) {
        if ((castling & 4) && board[5] === "." && board[6] === "." && board[7] === "r" &&
            !chessSquareAttacked(board, 5, "white") && !chessSquareAttacked(board, 6, "white")) {
          moves.push({ from: 4, to: 6, promo: "", castle: "bk", score: 65 });
        }
        if ((castling & 8) && board[3] === "." && board[2] === "." && board[1] === "." && board[0] === "r" &&
            !chessSquareAttacked(board, 3, "white") && !chessSquareAttacked(board, 2, "white")) {
          moves.push({ from: 4, to: 2, promo: "", castle: "bq", score: 60 });
        }
      }
    } else {
      const dirs = lower === "b" ? BISHOP_DIRS : lower === "r" ? ROOK_DIRS : KING_STEPS;
      for (const [dr, dc] of dirs) {
        let nr = r + dr;
        let nc = c + dc;
        while (nr >= 0 && nr < 8 && nc >= 0 && nc < 8) {
          const to = nr * 8 + nc;
          const target = board[to];
          if (isChessSide(target, turn)) break;
          if (target === ".") {
            moves.push({ from: sq, to, promo: "", score: 2 });
          } else {
            moves.push({ from: sq, to, promo: "", score: PIECE_VALUES[target.toLowerCase()] * 10 - PIECE_VALUES[lower] });
            break;
          }
          nr += dr;
          nc += dc;
        }
      }
    }
  }
  return moves;
}

function chessApply(pos, m) {
  const nb = pos.board.slice();
  const piece = nb[m.from];
  nb[m.from] = ".";
  if (m.isEp) {
    const capSq = pos.turn === "white" ? m.to + 8 : m.to - 8;
    nb[capSq] = ".";
  }
  if (m.castle === "wk") { nb[63] = "."; nb[61] = "R"; }
  else if (m.castle === "wq") { nb[56] = "."; nb[59] = "R"; }
  else if (m.castle === "bk") { nb[7] = "."; nb[5] = "r"; }
  else if (m.castle === "bq") { nb[0] = "."; nb[3] = "r"; }

  nb[m.to] = m.promo ? (pos.turn === "white" ? m.promo.toUpperCase() : m.promo) : piece;

  let castling = pos.castling;
  if (m.from === 60 || m.to === 60) castling &= ~3;
  if (m.from === 4 || m.to === 4) castling &= ~12;
  if (m.from === 63 || m.to === 63) castling &= ~1;
  if (m.from === 56 || m.to === 56) castling &= ~2;
  if (m.from === 7 || m.to === 7) castling &= ~4;
  if (m.from === 0 || m.to === 0) castling &= ~8;

  return {
    board: nb,
    turn: pos.turn === "white" ? "black" : "white",
    castling,
    ep: Number.isInteger(m.epTarget) ? m.epTarget : 64,
  };
}

function chessLegalMoves(pos) {
  const pseudo = chessPseudoMoves(pos);
  const legal = [];
  for (const m of pseudo) {
    const next = chessApply(pos, m);
    if (!chessInCheck(next.board, pos.turn)) legal.push({ move: m, next });
  }
  legal.sort((a, b) => b.move.score - a.move.score);
  return legal;
}

function chessEval(board, side) {
  let score = 0;
  let wBishops = 0;
  let bBishops = 0;
  for (let sq = 0; sq < 64; sq++) {
    const ch = board[sq];
    if (ch === ".") continue;
    const r = Math.floor(sq / 8);
    const c = sq % 8;
    const white = isChessWhite(ch);
    const lower = ch.toLowerCase();
    let v = PIECE_VALUES[lower] || 0;
    const centerDist = Math.abs(r - 3.5) + Math.abs(c - 3.5);
    if (lower === "p") {
      const rankAdv = white ? (6 - r) : (r - 1);
      v += rankAdv * 8 + (c === 3 || c === 4 ? 10 : 0);
    } else if (lower === "n" || lower === "b") {
      v += Math.round((5 - centerDist) * 8);
      if (lower === "b") {
        if (white) wBishops++;
        else bBishops++;
      }
    } else if (lower === "q") {
      v += Math.round((5 - centerDist) * 2);
    }
    if ((side === "white") === white) score += v;
    else score -= v;
  }
  if (wBishops >= 2) score += side === "white" ? 30 : -30;
  if (bBishops >= 2) score += side === "black" ? 30 : -30;
  return score;
}

function chessQuiesce(pos, alpha, beta, qdepth, deadline) {
  const stand = chessEval(pos.board, pos.turn);
  if (qdepth <= 0 || performance.now() > deadline) return stand;
  if (stand >= beta) return beta;
  if (stand > alpha) alpha = stand;

  const captures = chessLegalMoves(pos).filter(({ move }) => pos.board[move.to] !== "." || move.promo);
  for (const { next } of captures) {
    const val = -chessQuiesce(next, -beta, -alpha, qdepth - 1, deadline);
    if (val >= beta) return beta;
    if (val > alpha) alpha = val;
  }
  return alpha;
}

function chessNegamax(pos, depth, alpha, beta, deadline) {
  const legal = chessLegalMoves(pos);
  if (!legal.length) return chessInCheck(pos.board, pos.turn) ? -50000 - depth * 100 : 0;
  if (depth === 0 || performance.now() > deadline) return chessQuiesce(pos, alpha, beta, 2, deadline);

  let best = -Infinity;
  for (const { next } of legal) {
    const val = -chessNegamax(next, depth - 1, -beta, -alpha, deadline);
    if (val > best) best = val;
    if (best > alpha) alpha = best;
    if (alpha >= beta) break;
  }
  return best;
}

async function chooseChess(scratch, snapshot, difficulty, cancelled, root, clock) {
  const pos = decodeChess(snapshot, root);
  if (!pos) return null;
  const legal = chessLegalMoves(pos);
  if (!legal.length) return null;
  const pid = derivePid("chess", snapshot, root);

  const toUci = m => sqToCoord(m.from) + sqToCoord(m.to) + (m.promo || "");

  if (difficulty === "easy") {
    const shuffled = legal.slice().sort(() => Math.random() - 0.5);
    return confirmCandidate(scratch, snapshot, shuffled.map(x => toUci(x.move)), pid, cancelled, clock);
  }

  const depth = difficulty === "master" ? 3 : difficulty === "club" ? 2 : 1;
  const searchDeadline = performance.now() + (difficulty === "master" ? 210 : 85);
  const scored = legal.map(({ move, next }) => {
    const score = -chessNegamax(next, depth - 1, -Infinity, Infinity, searchDeadline);
    return { cmd: toUci(move), score };
  });
  scored.sort((a, b) => b.score - a.score);
  return confirmCandidate(scratch, snapshot, scored.map(x => x.cmd), pid, cancelled, clock);
}

// ============================================================================
// Shogi (SFEN + legal_moves from records / SFEN generator, USI "7g7f", "8h2b+", "P*5e")
// ============================================================================

const SHOGI_VALUES = { P: 100, L: 320, N: 350, S: 520, G: 600, B: 880, R: 980, K: 20000 };
const SHOGI_PROMOTED = { "+P": 560, "+L": 560, "+N": 570, "+S": 580, "+B": 1150, "+R": 1280 };
const SHOGI_HAND_ORDER = ["R", "B", "G", "S", "N", "L", "P"];

function parseSfen(sfenStr) {
  if (typeof sfenStr !== "string") return null;
  const parts = sfenStr.trim().split(/\s+/);
  if (parts.length < 3) return null;
  const rows = parts[0].split("/");
  if (rows.length !== 9) return null;

  const board = Array(81).fill(null);
  for (let r = 0; r < 9; r++) {
    let c = 0;
    const row = rows[r];
    for (let i = 0; i < row.length; i++) {
      const ch = row[i];
      if (ch >= "1" && ch <= "9") {
        c += Number(ch);
      } else if (ch === "+" && i + 1 < row.length) {
        const piece = row[i + 1];
        i += 1;
        board[r * 9 + c] = { side: piece === piece.toUpperCase() ? "sente" : "gote", kind: piece.toUpperCase(), promoted: true };
        c += 1;
      } else {
        board[r * 9 + c] = { side: ch === ch.toUpperCase() ? "sente" : "gote", kind: ch.toUpperCase(), promoted: false };
        c += 1;
      }
    }
    if (c !== 9) return null;
  }

  const hand = { sente: { P: 0, L: 0, N: 0, S: 0, G: 0, B: 0, R: 0 }, gote: { P: 0, L: 0, N: 0, S: 0, G: 0, B: 0, R: 0 } };
  if (parts[2] !== "-") {
    let count = 0;
    for (const ch of parts[2]) {
      if (ch >= "0" && ch <= "9") count = count * 10 + Number(ch);
      else {
        const n = count || 1;
        count = 0;
        const side = ch === ch.toUpperCase() ? "sente" : "gote";
        const kind = ch.toUpperCase();
        if (hand[side][kind] !== undefined) hand[side][kind] += n;
      }
    }
  }

  return { board, turn: parts[1] === "w" ? "gote" : "sente", hand };
}

function shogiSqFromUsi(sq) {
  const file = Number(sq[0]);
  const rankCode = sq.charCodeAt(1) - 97;
  if (!(file >= 1 && file <= 9 && rankCode >= 0 && rankCode < 9)) return -1;
  return rankCode * 9 + (9 - file);
}

function shogiSqToUsi(idx) {
  const r = Math.floor(idx / 9);
  const c = idx % 9;
  return String(9 - c) + String.fromCharCode(97 + r);
}

function shogiApplyUsi(pos, usi) {
  const nextBoard = pos.board.map(cell => cell ? { ...cell } : null);
  const nextHand = { sente: { ...pos.hand.sente }, gote: { ...pos.hand.gote } };
  const turn = pos.turn;

  if (usi[1] === "*") {
    const kind = usi[0].toUpperCase();
    const to = shogiSqFromUsi(usi.slice(2, 4));
    if (to < 0 || !nextHand[turn][kind]) return null;
    nextHand[turn][kind] -= 1;
    nextBoard[to] = { side: turn, kind, promoted: false };
    return { board: nextBoard, turn: turn === "sente" ? "gote" : "sente", hand: nextHand, captured: null };
  }

  const from = shogiSqFromUsi(usi.slice(0, 2));
  const to = shogiSqFromUsi(usi.slice(2, 4));
  const promote = usi.endsWith("+");
  if (from < 0 || to < 0 || !nextBoard[from]) return null;
  const moved = { ...nextBoard[from] };
  const target = nextBoard[to];
  if (target && target.kind !== "K") {
    nextHand[turn][target.kind] = (nextHand[turn][target.kind] || 0) + 1;
  }
  if (promote) moved.promoted = true;
  nextBoard[from] = null;
  nextBoard[to] = moved;
  return {
    board: nextBoard,
    turn: turn === "sente" ? "gote" : "sente",
    hand: nextHand,
    captured: target,
    promoted: promote,
  };
}

function shogiPseudoMoves(pos) {
  const moves = [];
  const { board, turn, hand } = pos;
  const forward = turn === "sente" ? -1 : 1;
  const promoZone = r => (turn === "sente" ? r <= 2 : r >= 6);
  const canPromote = k => k !== "K" && k !== "G";

  for (let sq = 0; sq < 81; sq++) {
    const cell = board[sq];
    if (!cell || cell.side !== turn) continue;
    const r = Math.floor(sq / 9);
    const c = sq % 9;
    const kind = cell.promoted ? "+" + cell.kind : cell.kind;
    const pushMove = (nr, nc, slideTarget) => {
      const to = nr * 9 + nc;
      const target = board[to];
      if (target && target.side === turn) return false;
      const capVal = target ? (SHOGI_PROMOTED["+" + target.kind] || SHOGI_VALUES[target.kind] || 100) : 0;
      const zone = promoZone(r) || promoZone(nr);
      const baseUsi = shogiSqToUsi(sq) + shogiSqToUsi(to);
      if (!cell.promoted && canPromote(cell.kind) && zone) {
        moves.push({ usi: baseUsi + "+", score: capVal * 10 + 180 });
      }
      const mustPromote = !cell.promoted && (
        ((cell.kind === "P" || cell.kind === "L") && ((turn === "sente" && nr === 0) || (turn === "gote" && nr === 8))) ||
        (cell.kind === "N" && ((turn === "sente" && nr <= 1) || (turn === "gote" && nr >= 7)))
      );
      if (!mustPromote) moves.push({ usi: baseUsi, score: capVal * 10 });
      return !target && slideTarget;
    };

    const goldSteps = [[forward, -1], [forward, 0], [forward, 1], [0, -1], [0, 1], [-forward, 0]];
    const step = (steps) => {
      for (const [dr, dc] of steps) {
        const nr = r + dr;
        const nc = c + dc;
        if (nr >= 0 && nr < 9 && nc >= 0 && nc < 9) pushMove(nr, nc, false);
      }
    };
    const slide = (dirs) => {
      for (const [dr, dc] of dirs) {
        let nr = r + dr;
        let nc = c + dc;
        while (nr >= 0 && nr < 9 && nc >= 0 && nc < 9) {
          if (!pushMove(nr, nc, true)) break;
          nr += dr;
          nc += dc;
        }
      }
    };

    if (kind === "P") step([[forward, 0]]);
    else if (kind === "N") step([[forward * 2, -1], [forward * 2, 1]]);
    else if (kind === "S") step([[forward, -1], [forward, 0], [forward, 1], [-forward, -1], [-forward, 1]]);
    else if (kind === "G" || kind === "+P" || kind === "+L" || kind === "+N" || kind === "+S") step(goldSteps);
    else if (kind === "K") step(KING_STEPS);
    else if (kind === "L") slide([[forward, 0]]);
    else if (kind === "B") slide(BISHOP_DIRS);
    else if (kind === "R") slide(ROOK_DIRS);
    else if (kind === "+B") { slide(BISHOP_DIRS); step(ROOK_DIRS); }
    else if (kind === "+R") { slide(ROOK_DIRS); step(BISHOP_DIRS); }
  }

  const pawnCols = new Set();
  for (let sq = 0; sq < 81; sq++) {
    const cell = board[sq];
    if (cell && cell.side === turn && cell.kind === "P" && !cell.promoted) pawnCols.add(sq % 9);
  }
  for (const kind of SHOGI_HAND_ORDER) {
    if (!hand[turn][kind]) continue;
    for (let sq = 0; sq < 81; sq++) {
      if (board[sq]) continue;
      const r = Math.floor(sq / 9);
      const c = sq % 9;
      if (kind === "P" && pawnCols.has(c)) continue;
      if ((kind === "P" || kind === "L") && ((turn === "sente" && r === 0) || (turn === "gote" && r === 8))) continue;
      if (kind === "N" && ((turn === "sente" && r <= 1) || (turn === "gote" && r >= 7))) continue;
      moves.push({ usi: `${kind}*${shogiSqToUsi(sq)}`, score: 35 });
    }
  }
  moves.sort((a, b) => b.score - a.score);
  return moves;
}

function shogiEval(pos, side) {
  let score = 0;
  let myKing = -1;
  let oppKing = -1;
  for (let sq = 0; sq < 81; sq++) {
    const cell = pos.board[sq];
    if (!cell) continue;
    if (cell.kind === "K") {
      if (cell.side === side) myKing = sq;
      else oppKing = sq;
    }
    const key = cell.promoted ? "+" + cell.kind : cell.kind;
    let val = SHOGI_PROMOTED[key] || SHOGI_VALUES[cell.kind] || 100;
    const r = Math.floor(sq / 9);
    if (!cell.promoted && cell.kind === "P") val += cell.side === "sente" ? (8 - r) * 3 : r * 3;
    if (cell.side === side) score += val;
    else score -= val;
  }
  for (const kind of SHOGI_HAND_ORDER) {
    const v = Math.round((SHOGI_VALUES[kind] || 100) * 1.06);
    score += (pos.hand[side][kind] || 0) * v;
    const opp = side === "sente" ? "gote" : "sente";
    score -= (pos.hand[opp][kind] || 0) * v;
  }
  if (oppKing < 0) score += 40000;
  if (myKing < 0) score -= 40000;
  return score;
}

function shogiNegamax(pos, depth, alpha, beta, deadline) {
  if (depth === 0 || performance.now() > deadline) return shogiEval(pos, pos.turn);
  const moves = shogiPseudoMoves(pos).slice(0, 44);
  if (!moves.length) return -35000 - depth * 100;
  let best = -Infinity;
  for (const m of moves) {
    const next = shogiApplyUsi(pos, m.usi);
    if (!next) continue;
    if (next.captured?.kind === "K") return 38000 + depth * 100;
    const val = -shogiNegamax(next, depth - 1, -beta, -alpha, deadline);
    if (val > best) best = val;
    if (best > alpha) alpha = best;
    if (alpha >= beta) break;
  }
  return best === -Infinity ? shogiEval(pos, pos.turn) : best;
}

function shogiMovePreScore(pos, usi) {
  if (usi[1] === "*") return 40;
  const to = shogiSqFromUsi(usi.slice(2, 4));
  const target = to >= 0 ? pos.board[to] : null;
  const cap = target ? (SHOGI_PROMOTED["+" + target.kind] || SHOGI_VALUES[target.kind] || 100) : 0;
  return cap * 10 + (usi.endsWith("+") ? 180 : 0);
}

async function chooseShogi(scratch, snapshot, difficulty, cancelled, root, clock) {
  const s = parseJsonSafe(snapshot);
  const sfen = root?.sfen || s?.sfen || (typeof snapshot === "string" && snapshot.includes("/") ? snapshot : null);
  const pos = parseSfen(sfen);
  const rootUsis = Array.isArray(root?.legal_moves) && root.legal_moves.length
    ? root.legal_moves.slice()
    : (pos ? shogiPseudoMoves(pos).map(m => m.usi) : []);
  if (!rootUsis.length) return null;

  if (difficulty === "easy") {
    const shuffled = rootUsis.slice().sort(() => Math.random() - 0.5);
    return confirmCandidate(scratch, snapshot, shuffled, 1, cancelled, clock);
  }

  if (!pos) return confirmCandidate(scratch, snapshot, rootUsis, 1, cancelled, clock);

  const depth = difficulty === "master" ? 3 : difficulty === "club" ? 2 : 1;
  const searchDeadline = performance.now() + (difficulty === "master" ? 200 : 85);
  const ordered = rootUsis
    .map(usi => ({ usi, pre: shogiMovePreScore(pos, usi) }))
    .sort((a, b) => b.pre - a.pre);
  const cap = Math.min(ordered.length, difficulty === "master" ? 40 : 32);
  const scored = [];
  for (let i = 0; i < cap; i++) {
    if (cancelled()) return null;
    const { usi } = ordered[i];
    const next = shogiApplyUsi(pos, usi);
    if (!next) continue;
    const score = -shogiNegamax(next, depth - 1, -Infinity, Infinity, searchDeadline);
    scored.push({ cmd: usi, score });
  }
  scored.sort((a, b) => b.score - a.score);
  const candidates = [...scored.map(x => x.cmd), ...ordered.slice(cap).map(x => x.usi)];
  return confirmCandidate(scratch, snapshot, candidates, 1, cancelled, clock);
}

// ============================================================================
// Public Dispatcher
// ============================================================================

export async function chooseStrategicMove(id, scratch, snapshot, difficulty, cancelled = () => false, records = null) {
  if (cancelled()) return null;
  scratch.restore(snapshot);
  if (scratch.snapshot() !== snapshot) return null;
  const root = records ?? scratch.records();
  if (isGameFinished(id, root)) return null;

  const clock = { deadline: performance.now() + 7 };
  if (id === "connect-four") return chooseConnectFourStrategic(scratch, snapshot, difficulty, cancelled, root, clock);
  if (id === "reversi") return chooseReversiStrategic(scratch, snapshot, difficulty, cancelled, root, clock);
  if (id === "mancala") return chooseMancala(scratch, snapshot, difficulty, cancelled, root, clock);
  if (id === "checkers") return chooseCheckers(scratch, snapshot, difficulty, cancelled, root, clock);
  if (id === "chess") return chooseChess(scratch, snapshot, difficulty, cancelled, root, clock);
  if (id === "shogi") return chooseShogi(scratch, snapshot, difficulty, cancelled, root, clock);
  return null;
}
