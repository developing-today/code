// Host policy. No guest code, ambient fetch, storage or DOM at import time.
// A new score adapter must describe a *terminal* outcome, not a round win.
import { hasOverride } from "../../community/target.mjs";

function yachtComplete(record) {
  const fields=["ones","twos","threes","fours","fives","sixes","three_kind","four_kind",
    "full_house","small_straight","large_straight","yacht","chance"];
  const scores=fields.map(name=>record.scores?.[name]);
  if (!scores.every(n=>Number.isSafeInteger(n) && n>=0)) return false;
  const sum=(a,b)=>a+b;
  const bonus=scores.slice(0,6).reduce(sum,0)>=63 ? 35 : 0;
  return record.total===scores.reduce(sum,bonus);
}

const solo = new Map([
  ["bricks", { player:"player", outcome:"finished", max:400,
    terminal:r=>(r.lives===0 || r.bricks_left===0) && Number.isInteger(r.bricks_left) &&
      r.score===(40-r.bricks_left)*10 }],
  ["yacht", { player:"player", outcome:"finished", max:375, terminal:yachtComplete, field:"total" }],
  ["asteroids",      { player:"pilot",  phase:"lost", outcome:"game_over" }],
  ["space-invaders", { player:"player", phase:"lost", outcome:"game_over" }],
  ["trio-drop",      { player:"player", phase:"over", outcome:"finished", max:999999 }],
]);
export const hasSoloBoard = id => solo.has(id);
export const maxPoints = id => solo.get(id)?.max ?? 1e9;

export function validPoints(id, score) {
  return Number.isSafeInteger(score) && score >= 0 && score <= maxPoints(id) &&
    (id !== "bricks" || score % 10 === 0);
}

export function soloFinished(id, record) {
  const rule = solo.get(id), r = record?.app_result;
  return Boolean(rule && r?.app_id === id && r.outcome === rule.outcome &&
    (rule.terminal ? rule.terminal(record) : record.phase === rule.phase));
}

// Legacy Trio Drop emits only the top-level score. Never downgrade a
// versioned record to the legacy path if a field is missing or invalid.
export function soloPoints(id, record) {
  if (!soloFinished(id, record)) return null;
  const r = record.app_result, score = record[solo.get(id).field ?? "score"];
  if (r.result_kind !== "score" || !Array.isArray(r.players) || r.players.length !== 1 ||
      r.players[0] !== solo.get(id).player || !validPoints(id, score)) return null;
  if ("run_schema" in record) {
    if (record.run_schema !== "id.run/v1" || record.app_id !== id || record.ranked !== true ||
        record.next_tick_assisted !== false || record.offline !== false || record.adjusted !== false ||
        record.settings_rev !== 0 || record.paused !== false || record.last_step_mode !== "play" ||
        !record.settings || typeof record.settings !== "object" || Array.isArray(record.settings) ||
        Object.keys(record.settings).length || "excluded_reason" in r ||
        record.cohort !== "default" || r.cohort !== record.cohort || r.metric !== "points" ||
        r.provenance !== "self_reported" || r.leaderboard_eligible !== true ||
        r.score !== score) return null;
  } else if ("ranked" in record || "cohort" in record || "adjusted" in record || "offline" in record ||
             "next_tick_assisted" in record || "cohort" in r || "leaderboard_eligible" in r ||
             "provenance" in r || "metric" in r ||
             (id !== "trio-drop" || "score" in r) && r.score !== score) return null;
  return score;
}

export function eligibleRun(session, restored) {
  return Boolean(session && !restored && session.offline === false && session.nextTickAssisted === false &&
    session.settingsChanged === false && session.truncated === false);
}

// Project each action onto the public wire format. Never forward a record,
// session, save, page URL or arbitrary caller-provided fields to the network.
function wireAction(message) {
  const { action, name, avatar, id, follow, score } = message;
  switch (action) {
    case "profile": return { action, name, avatar };
    case "score": return { action, score };
    case "follow": return { action, id, follow };
    case "withdraw": return { action };
    default: throw Error("Unknown league action.");
  }
}

// Inject a transport only in the online host. Discussion links open a
// dedicated composer. Viewing a game never writes a score or chat message.
export function createAppServices({ id, hosted = false, params = new URLSearchParams(),
  request, active = () => true }) {
  const online = hosted === true && typeof request === "function" &&
    /^[a-z0-9][a-z0-9_-]{0,47}$/.test(id) && !hasOverride(params);
  const available = () => online && active();
  return {
    get online() { return available(); },
    discussions() {
      if (!available()) return [];
      return [["irc","Live chat"],["phpbb","Forum"]].map(([app,label]) => ({
        label, href:"/try/player/?" + new URLSearchParams({ app, room:id }),
      }));
    },
    async standings(level, friends = false, action) {
      if (!available()) throw Error("Public standings are unavailable in this session.");
      const query = new URLSearchParams({ game:id, difficulty:String(level), following:friends?"1":"0" });
      const response = await request("/try/league/api?" + query, {
        cache:"no-store", mode:"same-origin", credentials:"same-origin", redirect:"error", referrerPolicy:"no-referrer",
        ...(action ? { method:"POST", headers:{"Content-Type":"application/json"},
          body:JSON.stringify(wireAction(action)) } : {}),
      });
      const result = await response.json();
      if (!available()) throw Error("Reopen the game to view standings.");
      if (!response.ok) throw Error(result.error || "Unable to load rankings.");
      return result;
    },
  };
}

const byTime = (a,b) => b.at-a.at;
const byPoints = (a,b) => b.score-a.score || byTime(a,b);

// A bounded union preserves personal records as recent games roll off.
// Persist only display data. No account IDs, inputs, snapshots or run IDs.
export function scoreHistory(rows, id, player, top = false) {
  const mine = rows.filter(r => r.id===id && r.player===player && (!top || !r.practice));
  return mine.sort(top ? byPoints : byTime).slice(0,top ? 5 : 10);
}

export function mergeHistory(...sources) {
  const groups = new Map();
  for (const rows of sources) {
    if (!Array.isArray(rows)) continue;
    for (const row of rows) {
      if (!row || !solo.has(row.id) || !validPoints(row.id,row.score) ||
          !Number.isInteger(row.player) || row.player<0 || row.player>3 ||
          !Number.isSafeInteger(row.at) || row.at<=0 || row.at>8640000000000000 ||
          typeof row.practice!=="boolean") continue;
      const {id,player,score,at,practice}=row;
      const key=id+"/"+player;
      if (!groups.has(key)) groups.set(key,new Map());
      groups.get(key).set(at+"/"+score+"/"+practice,{id,player,score,at,practice});
    }
  }
  const kept=[];
  for (const group of groups.values()) {
    const rows=[...group.values()];
    const {id,player}=rows[0];
    kept.push(...new Set([...scoreHistory(rows,id,player),...scoreHistory(rows,id,player,true)]));
  }
  return kept;
}
