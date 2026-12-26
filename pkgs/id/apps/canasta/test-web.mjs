// Usage: node pkgs/id/apps/canasta/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the deal, the draw, the pile
// rules, melding, going out and scoring must match the browser WASM table,
// melds, scores, messages and hash after every command. A simple test-only
// player drives whole games to 5000, with viewer switches and illegal input
// mixed in, and the public records must never show a card in anyone's hand.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const bytes = await readFile(new URL("./web/canasta-web.wasm", import.meta.url));

// --- reference rules ---
const M = (1n << 64n) - 1n;
const xs = s => { s = s === 0n ? 88172645463325252n : s; const a = (s ^ (s << 13n)) & M; const b = (a ^ (a >> 7n)) & M; return (b ^ (b << 17n)) & M; };
const SEATS = ["p1", "p2", "p3", "p4"], TEAMS = ["A", "B"];
const TARGET = 5000;
const HELP = "[Draw] [Hint] [Next] [New] [Reset] draw, pickup [cards], meld 7H 7S 7C / 2C KH KD, discard 9C, hint, next, as p1-p4|turn|spectator, new, reset";
const RANKS = ["", "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"], SUITS = "CDHS";
const isJoker = c => c >= 104;
const rank = c => (isJoker(c) ? 0 : (c % 52) % 13 + 1);
const suit = c => (isJoker(c) ? 4 : Math.floor((c % 52) / 13));
const isWild = c => isJoker(c) || rank(c) === 2;
const isRed3 = c => rank(c) === 3 && (suit(c) === 1 || suit(c) === 2);
const isBlack3 = c => rank(c) === 3 && (suit(c) === 0 || suit(c) === 3);
const isNatural = c => !isWild(c) && rank(c) !== 3;
const value = c => (isJoker(c) ? 50 : rank(c) === 2 || rank(c) === 1 ? 20 : rank(c) >= 8 ? 10 : rank(c) === 3 && isRed3(c) ? 100 : 5);
const cardName = c => (isJoker(c) ? "JK" : RANKS[rank(c)] + SUITS[suit(c)]);
const rankPos = c => (isJoker(c) ? 13 : rank(c) === 3 ? 0 : rank(c) === 1 ? 11 : rank(c) === 2 ? 12 : rank(c) - 3);
const key = c => (isJoker(c) ? 13 * 8 + (c - 104) : rankPos(c) * 8 + suit(c) * 2 + Math.floor(c / 52));
const insert = (hand, c) => { const i = hand.findIndex(h => key(h) > key(c)); return i < 0 ? [...hand, c] : [...hand.slice(0, i), c, ...hand.slice(i)]; };
const team = s => s % 2;
const plural = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;
const minimum = score => (score < 0 ? 15 : score < 1500 ? 50 : score < 3000 ? 90 : 120);

function shuffled(game, hand) {
  let r = game ^ 1442695040888963407n ^ BigInt(hand);
  const left = [...Array(108).keys()], out = [];
  for (let k = 0; k < 108; k++) { r = xs(r); const i = Number(r % BigInt(left.length)); out.push(left[i]); left.splice(i, 1); }
  return out;
}
function deal(m) {
  const deck = shuffled(m.game, m.hand);
  const dealer = (m.hand + 2) % 4, first = (dealer + 1) % 4;
  let next = 0;
  const hands = [[], [], [], []], red3 = [0, 0];
  for (let k = 0; k < 44; k++) { const s = (first + k) % 4; hands[s] = insert(hands[s], deck[next++]); }
  for (let k = 0; k < 4; k++) {
    const s = (first + k) % 4;
    for (;;) {
      const i = hands[s].findIndex(isRed3);
      if (i < 0) break;
      hands[s] = [...hands[s].slice(0, i), ...hands[s].slice(i + 1)]; red3[team(s)]++;
      hands[s] = insert(hands[s], deck[next++]);
    }
  }
  const pile = [deck[next++]];
  while (isWild(pile[pile.length - 1]) || isRed3(pile[pile.length - 1])) pile.push(deck[next++]);
  return { ...m, deck, next, dealer, hands, pile, melds: [[], []], red3, turn: first, phase: "draw", went: -1,
    message: `Hand ${m.hand} dealt by ${SEATS[dealer]}; ${SEATS[first]} to draw.` };
}
function newGame(seed, game) {
  return deal({ seed: BigInt(seed), game: BigInt(game), hand: 1, scores: [0, 0], viewer: "turn", winner: -1, last: "", history: [] });
}
const init = seed => newGame(seed, seed);

const meldWilds = cards => cards.filter(isWild).length;
const hasCanasta = (m, t) => m.melds[t].some(x => x.cards.length >= 7);
const sum = cs => cs.reduce((s, c) => s + value(c), 0);
function handScores(m) {
  return [0, 1].map(t => {
    const melded = m.melds[t].reduce((s, x) => s + sum(x.cards), 0);
    const bonus = m.melds[t].reduce((s, x) => s + (x.cards.length >= 7 ? (meldWilds(x.cards) === 0 ? 500 : 300) : 0), 0);
    const r = m.red3[t] === 4 ? 800 : m.red3[t] * 100;
    const reds = m.melds[t].length ? r : -r;
    const out = m.went >= 0 && team(m.went) === t ? 100 : 0;
    const left = [t, t + 2].reduce((s, seat) => s + sum(m.hands[seat]), 0);
    return melded + bonus + reds + out - left;
  });
}
function endHand(m, how) {
  const [a, b] = handScores(m);
  const scores = [m.scores[0] + a, m.scores[1] + b];
  const last = `Hand ${m.hand}: team A ${a}, team B ${b}.`;
  const done = (scores[0] >= TARGET || scores[1] >= TARGET) && scores[0] !== scores[1];
  const winner = done ? (scores[0] > scores[1] ? 0 : 1) : -1;
  const tail = done ? ` Team ${TEAMS[winner]} wins ${scores[winner]} to ${scores[1 - winner]}.` : " Type next to deal.";
  return { ...m, scores, last, winner, phase: done ? "done" : "over", message: `${how} ${last}${tail}` };
}
// Resolves card names to distinct ids from a hand, or null.
function pickCards(hand, names) {
  const left = hand.slice(), out = [];
  for (const n of names) { const i = left.findIndex(c => cardName(c) === n); if (i < 0) return null; out.push(left[i]); left.splice(i, 1); }
  return { cards: out, left };
}
function parseCard(w) {
  if (w === "jk" || w === "joker") return "JK";
  const m = /^(a|[2-9]|10|t|j|q|k)([cdhs])$/.exec(w);
  if (!m) return null;
  const r = m[1] === "t" ? "10" : m[1].toUpperCase();
  return r + m[2].toUpperCase();
}
function parseRank(w) { const m = /^(a|[3-9]|10|t|j|q|k)$/.exec(w); if (!m) return 0; return RANKS.indexOf(m[1] === "t" ? "10" : m[1].toUpperCase()); }
function parse(raw) {
  if (Buffer.byteLength(raw) > 200) return null;
  const text = raw.replace(/[A-Z]/g, ch => ch.toLowerCase()).replace(/\//g, " / ");
  const a = text.split(" ").filter(x => x !== "");
  if (!a.length) return null;
  const [w, ...rest] = a;
  if (rest.length === 0 && ["draw", "next", "new", "reset"].includes(w)) return { k: w };
  if (w === "as" && rest.length === 1 && ["p1", "p2", "p3", "p4", "turn", "spectator"].includes(rest[0])) return { k: "as", v: rest[0] };
  if (w === "discard" && rest.length === 1) { const c = parseCard(rest[0]); return c ? { k: "discard", card: c } : null; }
  if (w === "pickup") { const cs = rest.map(parseCard); return cs.every(Boolean) && cs.length <= 12 ? { k: "pickup", cards: cs } : null; }
  if (w === "meld" && rest.length) {
    const groups = [[]];
    for (const t of rest) {
      if (t === "/") { groups.push([]); continue; }
      const c = parseCard(t), r = parseRank(t);
      if (c) groups[groups.length - 1].push(c);
      else if (r) groups[groups.length - 1].push(`#${r}`);
      else return null;
    }
    return groups.every(g => g.length) ? { k: "meld", groups } : null;
  }
  return null;
}
// Applies one group to a team's melds, or null when illegal.
function addGroup(melds, cards, target) {
  const nat = cards.filter(isNatural), wild = cards.filter(isWild), black = cards.filter(isBlack3);
  if (black.length) {
    if (black.length !== cards.length || cards.length < 3 || target || melds.some(x => x.rank === 3)) return null;
    return [...melds, { rank: 3, cards }];
  }
  const ranks = [...new Set(nat.map(rank))];
  if (ranks.length > 1 || (target && ranks.length && ranks[0] !== target)) return null;
  const r = ranks.length ? ranks[0] : target;
  if (!r) return null;
  const i = melds.findIndex(x => x.rank === r);
  if (i >= 0) {
    const merged = [...melds[i].cards, ...cards];
    if (meldWilds(merged) > 3) return null;
    return melds.map((x, k) => (k === i ? { rank: r, cards: merged } : x));
  }
  if (cards.length < 3 || nat.length < 2 || wild.length > 3) return null;
  return [...melds, { rank: r, cards }];
}
function afterMeld(m, t, hand, melds, black, msg) {
  const seat = m.turn, canasta = melds.some(x => x.cards.length >= 7);
  if (hand.length < 2 && !canasta) return null;
  if (black && hand.length > 1) return null;
  const hands = m.hands.map((h, s) => (s === seat ? hand : h));
  const meldsAll = m.melds.map((x, k) => (k === t ? melds : x));
  const n = { ...m, hands, melds: meldsAll, message: msg };
  return hand.length === 0 ? endHand({ ...n, went: seat }, `${SEATS[seat]} went out.`) : n;
}
function applyCmd(m, cmd) {
  const seat = m.turn, t = team(seat), me = SEATS[seat];
  if (["draw", "pickup", "meld", "discard"].includes(cmd.k) && m.viewer !== "turn" && viewerSeat(m) !== seat) return null;
  switch (cmd.k) {
    case "reset": return init(m.seed);
    case "new": return newGame(m.seed, xs(m.game));
    case "as": return cmd.v === m.viewer ? null : { ...m, viewer: cmd.v, message: `Viewing as ${cmd.v}.` };
    case "next": return m.phase === "over" ? deal({ ...m, hand: m.hand + 1 }) : null;
    case "draw": {
      if (m.phase !== "draw") return null;
      if (m.next >= 108) return endHand(m, "The stock ran out.");
      let hand = m.hands[seat], next = m.next, reds = 0;
      for (;;) {
        if (next >= 108) break;
        const c = m.deck[next++];
        if (isRed3(c)) { reds++; continue; }
        hand = insert(hand, c); break;
      }
      const red3 = m.red3.map((x, k) => (k === t ? x + reds : x));
      const msg = reds ? `${me} drew from the stock and laid down ${plural(reds, "red three")}.` : `${me} drew from the stock.`;
      return { ...m, next, red3, hands: m.hands.map((h, s) => (s === seat ? hand : h)), phase: "play", message: msg };
    }
    case "pickup": {
      if (m.phase !== "draw") return null;
      const top = m.pile[m.pile.length - 1];
      if (!isNatural(top)) return null;
      const r = rank(top);
      const got = pickCards(m.hands[seat], cmd.cards);
      if (!got) return null;
      const cs = got.cards;
      if (cs.some(c => !(isWild(c) || (isNatural(c) && rank(c) === r)))) return null;
      const nat = cs.filter(isNatural).length;
      const frozen = m.pile.some(isWild) || m.melds[t].length === 0;
      const existing = m.melds[t].some(x => x.rank === r);
      if (cs.length === 0) { if (frozen || !existing) return null; }
      else if (frozen ? nat < 2 : nat < 1 || cs.length < 2) return null;
      if (m.melds[t].length === 0 && sum([top, ...cs]) < minimum(m.scores[t])) return null;
      const melds = addGroup(m.melds[t], [top, ...cs], 0);
      if (!melds) return null;
      let hand = got.left, reds = 0;
      for (const c of m.pile.slice(0, -1)) { if (isRed3(c)) reds++; else hand = insert(hand, c); }
      const n = { ...m, pile: [], red3: m.red3.map((x, k) => (k === t ? x + reds : x)), phase: "play" };
      return afterMeld(n, t, hand, melds, false, `${me} picked up the pile of ${plural(m.pile.length, "card")} with ${cardName(top)}.`);
    }
    case "meld": {
      if (m.phase !== "play") return null;
      let hand = m.hands[seat], melds = m.melds[t], total = 0, count = 0, black = false;
      for (const g of cmd.groups) {
        const target = g.filter(x => x.startsWith("#")).map(x => Number(x.slice(1)));
        if (target.length > 1) return null;
        const got = pickCards(hand, g.filter(x => !x.startsWith("#")));
        if (!got || !got.cards.length) return null;
        const next = addGroup(melds, got.cards, target[0] || 0);
        if (!next) return null;
        if (got.cards.some(isBlack3)) black = true;
        melds = next; hand = got.left; total += sum(got.cards); count += got.cards.length;
      }
      if (m.melds[t].length === 0 && total < minimum(m.scores[t])) return null;
      return afterMeld(m, t, hand, melds, black, `${me} melded ${plural(count, "card")}.`);
    }
    case "discard": {
      if (m.phase !== "play") return null;
      const got = pickCards(m.hands[seat], [cmd.card]);
      if (!got) return null;
      if (got.left.length === 0 && !hasCanasta(m, t)) return null;
      const n = { ...m, hands: m.hands.map((h, s) => (s === seat ? got.left : h)), pile: [...m.pile, got.cards[0]] };
      if (got.left.length === 0) return endHand({ ...n, went: seat }, `${me} discarded ${cardName(got.cards[0])} and went out.`);
      return { ...n, turn: (seat + 1) % 4, phase: "draw", message: `${me} discarded ${cardName(got.cards[0])}.` };
    }
  }
  return null;
}
function canonical(cmd) {
  switch (cmd.k) {
    case "as": return `as ${cmd.v}`;
    case "discard": return `discard ${cmd.card}`;
    case "pickup": return ["pickup", ...cmd.cards].join(" ");
    case "meld": return "meld " + cmd.groups.map(g => g.map(x => (x.startsWith("#") ? RANKS[Number(x.slice(1))] : x)).join(" ")).join(" / ");
    default: return cmd.k;
  }
}
const same = (a, b) => JSON.stringify(a, (k, v) => (typeof v === "bigint" ? v.toString() : v)) === JSON.stringify(b, (k, v) => (typeof v === "bigint" ? v.toString() : v));
function apply(m, raw) {
  const cmd = parse(raw); if (!cmd) return null;
  const next = applyCmd(m, cmd); if (!next || same(next, m)) return null;
  if (cmd.k === "reset") return next;
  return { ...next, history: [...m.history, canonical(cmd)] };
}
// --- views ---
const viewerSeat = m => (m.viewer === "turn" ? m.turn : m.viewer === "spectator" ? -1 : Number(m.viewer.slice(1)) - 1);
const meldText = x => {
  const tag = x.cards.length >= 7 ? (meldWilds(x.cards) === 0 ? " natural canasta" : " mixed canasta") : "";
  return `${RANKS[x.rank]}: ${x.cards.map(cardName).join(" ")}${tag}`;
};
function teamLine(m, t) {
  const melds = m.melds[t].length ? m.melds[t].map(meldText).join(" | ") : "no melds";
  return `Team ${TEAMS[t]} (${SEATS[t]}+${SEATS[t + 2]}) ${m.scores[t]} · red threes ${m.red3[t]} · need ${minimum(m.scores[t])} · ${melds}`;
}
function view(m) {
  const state = m.phase === "draw" ? `${SEATS[m.turn]} to draw` : m.phase === "play" ? `${SEATS[m.turn]} to meld or discard` : m.phase === "over" ? "hand over" : `team ${TEAMS[m.winner]} won`;
  const top = m.pile.length ? cardName(m.pile[m.pile.length - 1]) : "empty";
  const frozen = m.pile.some(isWild) ? " (frozen)" : "";
  const v = viewerSeat(m);
  const hand = v < 0 ? "Hand: hidden for spectators" : `Hand ${SEATS[v]}: ${m.hands[v].map(cardName).join(" ") || "empty"}`;
  return [
    `CANASTA  seed=${m.seed}  hand ${m.hand}  dealer ${SEATS[m.dealer]}  ${state}`,
    teamLine(m, 0), teamLine(m, 1),
    `Stock ${108 - m.next} · Pile ${m.pile.length} · top ${top}${frozen} · Cards p1 ${m.hands[0].length} p2 ${m.hands[1].length} p3 ${m.hands[2].length} p4 ${m.hands[3].length}`,
    hand, m.message, HELP,
  ].join("\n");
}
function hash(m) {
  const words = [m.hand, m.dealer, m.next, m.turn, ["draw", "play", "over", "done"].indexOf(m.phase), m.went + 1, m.winner + 1,
    ...m.hands.flatMap(h => [...h, 200]), ...m.pile, 300, ...m.melds.flatMap(ms => [...ms.flatMap(x => [x.rank + 400, ...x.cards]), 500]),
    ...m.red3, ...m.scores.map(s => BigInt.asUintN(64, BigInt(s)))];
  return words.reduce((h, w) => xs(h ^ BigInt(w)), xs(m.game ^ 6364136223846793005n));
}
function rec(m) {
  return {
    app_id: "canasta", seed: Number(m.seed), game: m.game.toString(), hand: m.hand, dealer: SEATS[m.dealer], turn: SEATS[m.turn], phase: m.phase,
    viewer: m.viewer, scores: m.scores, red_threes: m.red3,
    melds: m.melds.map(ms => ms.map(meldText)), hand_sizes: m.hands.map(h => h.length), stock: 108 - m.next,
    pile_size: m.pile.length, pile_top: m.pile.length ? cardName(m.pile[m.pile.length - 1]) : "", frozen: m.pile.some(isWild),
    last_hand: m.last, winner: m.winner < 0 ? null : TEAMS[m.winner], message: m.message, hash: hash(m).toString(), history_length: m.history.length + (m.taped || 0),
  };
}

// --- a test-only player ---
// A simple player for tests: commands for the seat to move.
function turnCommands(m) {
  const seat = m.turn, t = team(seat), hand = m.hands[seat];
  if (m.phase === "draw") {
    const top = m.pile[m.pile.length - 1];
    if (top !== undefined && isNatural(top)) {
      const pair = hand.filter(c => isNatural(c) && rank(c) === rank(top)).slice(0, 2);
      if (pair.length === 2) { const cmd = `pickup ${pair.map(cardName).join(" ")}`; if (apply(m, cmd)) return [cmd]; }
      if (apply(m, "pickup")) return ["pickup"];
    }
    return ["draw"];
  }
  const cmds = [];
  let cur = m;
  // New melds from natural triples, all at once (covers the initial meld).
  const byRank = new Map();
  for (const c of hand) if (isNatural(c)) byRank.set(rank(c), [...(byRank.get(rank(c)) || []), c]);
  const groups = [...byRank.values()].filter(g => g.length >= 3 || cur.melds[t].some(x => x.rank === rank(g[0])));
  if (groups.length) {
    const cmd = "meld " + groups.map(g => g.map(cardName).join(" ")).join(" / ");
    const n = apply(cur, cmd); if (n) { cmds.push(cmd); cur = n; if (cur.phase !== "play") return cmds; }
  }
  // Wild cards onto melds that are close to a canasta.
  for (const c of cur.hands[seat]) {
    if (!isWild(c)) continue;
    const x = cur.melds[t].find(x => x.rank !== 3 && x.cards.length >= 5 && x.cards.length < 7);
    if (!x) continue;
    const cmd = `meld ${x.rank === 1 ? "A" : x.rank === 10 ? "10" : x.rank > 10 ? "JQK"[x.rank - 11] : String(x.rank)} ${cardName(c)}`;
    const n = apply(cur, cmd); if (n) { cmds.push(cmd); cur = n; if (cur.phase !== "play") return cmds; }
  }
  const h = cur.hands[seat];
  const order = [...h].sort((a, b) => (isBlack3(b) - isBlack3(a)) || (isWild(a) - isWild(b)) || (value(a) - value(b)) || (a - b));
  for (const c of order) { const cmd = `discard ${cardName(c)}`; if (apply(cur, cmd)) { cmds.push(cmd); return cmds; } }
  return cmds;
}

let checked = 0;
function agree(app, ref, label) {
  const got = app.records(), want = rec(ref);
  for (const key of Object.keys(want)) assert.deepEqual(got[key], want[key], `${label}: ${key}`);
  assert.equal(got.app_result.outcome, ref.phase === "done" ? "finished" : "in_progress", `${label}: outcome`);
  // No hand is ever part of the public records.
  const text = JSON.stringify(got);
  for (const hand of ref.hands) if (hand.length >= 3) assert.ok(!text.includes(hand.map(cardName).join(" ")), `${label}: a hand leaked`);
  assert.equal(app.view(), view(ref), `${label}: view`);
  checked++;
}
// A refused command says so and tapes its canonical form (or "invalid"),
// so the same message replays; the play state and its hash stay the same.
function step(app, ref, cmd, label) {
  const before = JSON.parse(app.snapshot());
  app.update(1, cmd);
  const next = apply(ref, cmd);
  // Refusals stay on the tape until a reset clears it.
  if (next) return next.history.length === 0 ? next : { ...next, taped: ref.taped || 0 };
  const after = JSON.parse(app.snapshot());
  const added = after.history.length - before.history.length;
  assert.ok(added === 0 || added === 1, `${label}: refused ${cmd} taped ${added} entries`);
  assert.deepEqual(after.history.slice(0, before.history.length), before.history, `${label}: refused ${cmd} changed the tape`);
  assert.equal(after.hash, before.hash, `${label}: refused ${cmd} changed state`);
  if (added) assert.match(app.records().message, /not legal/i, `${label}: refused ${cmd} should say so`);
  return { ...ref, message: app.records().message, taped: (ref.taped || 0) + added };
}

const NOISE = ["", "fly", "pickup ZZ", "meld /", "discard", "as p5", "draw draw", "next", "meld 2C", "as spectator", "as turn", "as p1", "as p3"];
for (const seed of [0, 1, 7, 42, 2026]) {
  const app = await WebWasmApp.instantiate(bytes, BigInt(seed));
  let ref = init(seed);
  agree(app, ref, `seed ${seed} start`);
  let r = BigInt(seed) + 99n, moves = 0;
  while (ref.phase !== "done" && moves < 3000) {
    r = xs(r);
    // Now and then: noise, a viewer switch or a whole-turn snapshot round trip.
    if (Number(r % 9n) === 0) {
      const cmd = NOISE[Number((r >> 8n) % BigInt(NOISE.length))];
      ref = step(app, ref, cmd, `seed ${seed}`);
      agree(app, ref, `seed ${seed} after ${cmd}`);
      if (ref.viewer !== "turn") { ref = step(app, ref, "as turn", `seed ${seed}`); agree(app, ref, `seed ${seed} back to turn`); }
      continue;
    }
    const cmds = ref.phase === "over" ? ["next"] : turnCommands(ref);
    for (const cmd of cmds) {
      ref = step(app, ref, cmd, `seed ${seed}`);
      agree(app, ref, `seed ${seed} hand ${ref.hand} after ${cmd}`);
      moves++;
    }
  }
  assert.equal(ref.phase, "done", `seed ${seed}: the game should finish`);
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved, `seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(), app.view(), `seed ${seed}: restored view`);
  // A finished game refuses play; each refusal only tapes itself.
  const before = JSON.parse(app.snapshot());
  for (const cmd of ["draw", "next", "pickup", "discard 4C"]) ref = step(app, ref, cmd, `seed ${seed} finished`);
  assert.equal(JSON.parse(app.snapshot()).hash, before.hash, `seed ${seed}: a finished game must not change`);
  ref = step(app, ref, "new", `seed ${seed}`);
  agree(app, ref, `seed ${seed} new game`);
}

// Seats and spectators, reset and illegal input.
const app = await WebWasmApp.instantiate(bytes, 0n);
let ref = init(0);
for (const cmd of ["as p2", "draw", "as p1", "draw", "as spectator", "discard 4C", "as turn", "discard 4C", "reset", "draw"]) {
  ref = step(app, ref, cmd, "seats");
  agree(app, ref, `seats after ${cmd}`);
}
const click = JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x: 3, y: 3 });
for (const bad of ["", "pickup 4C 4C", "meld 4C 4C 4D", "next", "draw now", "as p5", "fly", "meld 4C /", "x".repeat(201), click]) {
  ref = step(app, ref, bad, "illegal");
  agree(app, ref, `illegal ${bad.slice(0, 20)}`);
}
assert.ok(app.view().startsWith("CANASTA"));
console.log(`Canasta web WASM matched the reference after ${checked} checks across 5 seeds`);
