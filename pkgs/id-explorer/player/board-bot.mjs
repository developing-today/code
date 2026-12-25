// A second WebWasmApp is the rules oracle. Never try a candidate on the
// player's instance. The host discards advice if the position has changed.
import { chooseStrategicMove } from "./club/board-engine.mjs";

const columns = ["3","2","4","1","5","0","6"];
const corners = [0,7,56,63];
const strategicGames = new Set(["mancala","chess","checkers","shogi"]);

function reversiScore(after, side, index) {
  if (after.winner) return after.winner === side ? 10000 : after.winner === "draw" ? 0 : -10000;
  const row = index >> 3, col = index % 8;
  const edge = row === 0 || row === 7 || col === 0 || col === 7;
  const vulnerable = corners.some(i => after.board[i] === "-" &&
    Math.abs(row - (i >> 3)) <= 1 && Math.abs(col - i % 8) <= 1);
  const location = corners.includes(index) ? 500 : vulnerable ? -130 : edge ? 45 : 0;
  // An empty point touching one of our disks is a potential reply. Avoid
  // exposing too much early, then favor the disk count in the endgame.
  let potential = 0, count = 0;
  for (let i=0;i<64;i++) {
    if (after.board[i] === side) count++;
    if (after.board[i] !== "-") continue;
    const start = i % 8 === 0 ? 0 : -1, end = i % 8 === 7 ? 0 : 1;
    if ([-8,0,8].some(d => {
      for (let x=start;x<=end;x++) if (after.board[i+d+x] === side) return true;
      return false;
    })) potential++;
  }
  return location + (after.turn === side ? 220 : 0) +
    (after.plays >= 50 ? 4*count : count - 4*potential);
}

// The easy level tries a uniform random ordering and stops at the first
// accepted move. The tactical level costs at most 56 Connect Four probes
// (seven plays and seven replies per play) or 60 Reversi probes.
export async function chooseMove(id, scratch, snapshot, difficulty, cancelled = ()=>false, records = null) {
  if (cancelled()) return null;
  if (strategicGames.has(id) || ((id === "connect-four" || id === "reversi") && (difficulty === "club" || difficulty === "master"))) {
    return chooseStrategicMove(id, scratch, snapshot, difficulty, cancelled, records);
  }
  const four = id === "connect-four";
  if ((!four && id !== "reversi") || cancelled()) return null;
  scratch.restore(snapshot);
  if (scratch.snapshot() !== snapshot) return null;
  const root = scratch.records();
  if (!root || root.winner || (four && root.plays === 42)) return null;
  const side = four ? (root.plays % 2 ? "O" : "X") : root.turn;
  const candidates = four ? [...columns] : [];
  if (!four) {
    for (let i=0;i<64;i++) {
      if (root.board[i] === "-" && (!Array.isArray(root.choices) || root.choices.includes(i))) candidates.push(String(i >> 3) + String(i % 8));
    }
  }
  if (difficulty === "easy") {
    for (let i=candidates.length-1;i>0;i--) {
      const j = Math.floor(Math.random()*(i+1));
      [candidates[i],candidates[j]] = [candidates[j],candidates[i]];
    }
  }

  let deadline = performance.now()+7;
  async function probe(position, command) {
    if (performance.now() >= deadline) {
      await new Promise(resolve=>setTimeout(resolve,0));
      deadline = performance.now()+7;
    }
    if (cancelled()) return null;
    scratch.restore(position);
    scratch.update(1,command);
    return scratch.records();
  }

  let best = null, high = -Infinity;
  for (const command of candidates) {
    const after = await probe(snapshot,command);
    if (!after || cancelled()) return null;
    if (after.plays !== root.plays+1) continue;
    if (difficulty === "easy" || after.winner === side) return command;
    let score;
    if (four) {
      score = 3 - Math.abs(Number(command)-3);
      const next = scratch.snapshot();
      for (const reply of columns) {
        const response = await probe(next,reply);
        if (!response || cancelled()) return null;
        if (response.winner) score -= 100;
      }
    } else {
      score = reversiScore(after,side,Number(command[0])*8+Number(command[1]));
    }
    if (score>high) { high=score; best=command; }
  }
  return cancelled() ? null : best;
}
