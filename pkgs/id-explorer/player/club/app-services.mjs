// Host policy. No guest code, ambient fetch, storage or DOM at import time.
// A new score adapter must describe a *terminal* outcome, not a round win.
import { matchesRunIssuer, readRunKeys, publicLiveHeader, publicLiveFrame, previewScoreRun, scoreEvidenceDigest,
  verifyScoreReceipt, verifyCompetitionPage, verifyCompetitionReceipt } from "./score-proof.mjs";
import { hasOverride } from "../../community/target.mjs";

export function pacifismLevel(records) {
  const {walls,curve}=records?.initial ?? {}, mode=records?.mode;
  if (!["pacifism","shepard"].includes(mode) || !["classic","safe"].includes(walls) ||
      (curve!==undefined && curve!=="ramp-v1")) return null;
  return 21+(walls==="safe"?1:0)+(curve===undefined?2:0)+(mode==="shepard"?4:0);
}
export function isPacifismRuleset(value) {
  return Number.isInteger(value) && value>=21 && value<=28;
}
const PACIFISM_ASPECT_MAP = new Map([
  ["3:2", "3x2"], ["3x2", "3x2"],
  ["16:9", "16x9"], ["16x9", "16x9"],
  ["9:16", "9x16"], ["9x16", "9x16"],
  ["1:1", "1x1"], ["1x1", "1x1"],
]);
const VALID_PACIFISM_SCALES = new Set(["compact","standard","large"]);
export function pacifismCohort(records) {
  const rawAspect = String(records?.aspect ?? records?.initial?.aspect ?? "3:2");
  const rawScale = String(records?.scale ?? records?.initial?.scale ?? "standard");
  const aspect = PACIFISM_ASPECT_MAP.get(rawAspect) ?? "3x2";
  const scale = VALID_PACIFISM_SCALES.has(rawScale) ? rawScale : "standard";
  return `aspect:${aspect}:scale:${scale}`;
}

function yachtComplete(record) {
  const fields=["ones","twos","threes","fours","fives","sixes","three_kind","four_kind",
    "full_house","small_straight","large_straight","yacht","chance"];
  const scores=fields.map(name=>record.scores?.[name]);
  if (!scores.every(n=>Number.isSafeInteger(n) && n>=0)) return false;
  const sum=(a,b)=>a+b;
  const bonus=scores.slice(0,6).reduce(sum,0)>=63 ? 35 : 0;
  return record.total===scores.reduce(sum,bonus);
}

// Both Bricks releases report appVersion 0.1.0. Select the record contract
// from the pinned guest's simulation, never from an upload or a version label.
// Even a partial campaign record must not fall back to the classic formula.
const classic = "bricks-classic-v1";
export const bricksCombo = "bricks-combo-v2";
const campaignFields = ["level","best_combo","paused","won","grade","hint_debt","mode","forfeited"];
export function bricksPolicy(record) {
  return campaignFields.some(field => Object.hasOwn(record, field)) ? bricksCombo : classic;
}

// Each successive hit in a rally adds five points up to the ninth hit.
// A wall clear resets the rally. The first championship ends ranked play.
function comboBonus(hits) {
  const ramp = Math.min(hits, 9);
  return 5 * (ramp * (ramp - 1) / 2 + 8 * (hits - ramp));
}
const comboMax = 5 * (40 * 10 + comboBonus(40)) + 50 * 15 + 4 * 100;

function bricksTerminal(record) {
  const { score, lives, bricks_left:left, level, best_combo:best, ticks, won } = record;
  if (!Number.isInteger(lives) || lives < 0 || !Number.isInteger(left) || left < 0 || left > 40 ||
      (lives === 0) === (left === 0)) return false;
  if (bricksPolicy(record) === classic) return lives <= 3 && score === (40 - left) * 10;

  if (record.paused !== false || record.forfeited !== false || record.hint_debt !== 0 ||
      record.mode !== "normal" || !Number.isInteger(level) || level < 1 || level > 5 ||
      won !== (left === 0) || won && (level !== 5 || lives > 4) ||
      record.grade !== (won ? "S" : score >= 100 ? "D" : "F") ||
      !Number.isSafeInteger(ticks) || ticks <= 0 || ticks > 9999999999) return false;

  // Exact rally order comes from replay. Independently bound its bonus by
  // one longest rally below and as many such rallies as fit per wall above.
  const broken = level * 40 - left;
  if (!Number.isInteger(best) || best < 1 || best > Math.min(40, broken) || broken > ticks * 2) return false;
  const base = 10 * broken + 25 * level * (level - 1) + (won ? 50 * level + 100 * lives : 0);
  const maxBonus = hits => Math.floor(hits / best) * comboBonus(best) + comboBonus(hits % best);
  return score >= base + comboBonus(best) &&
    score <= base + (level - 1) * maxBonus(40) + maxBonus(40 - left);
}

const solo = new Map([
  ["bricks", { player:"player", outcome:"finished", max:400,
    terminal:bricksTerminal }],
  ["yacht", { player:"player", outcome:"finished", max:375, terminal:yachtComplete, field:"total" }],
  ["asteroids",      { player:"pilot",  phase:"lost", outcome:"game_over" }],
  ["space-invaders", { player:"player", phase:"lost", outcome:"game_over" }],
  ["trio-drop",      { player:"player", phase:"over", outcome:"finished", max:999999 }],
]);
// Super native JS-reducer games (`super/lanterns.mjs`, `super/rally.mjs`).
// Kept distinct from `solo` so `scoreGame()` in `src/score-verifier.mjs`
// continues routing them through `super/sdk.mjs` / `JS_REDUCERS` instead of
// the WASM `roc-web-wasm` verifier. Pool is explicitly excluded.
const superBoards = new Map([
  ["lanterns", { max: 5575, step: 5, metric: "points", order: "desc" }],
  ["rally",    { max: 9999, step: 1, metric: "points", order: "desc" }],
]);
export const hasSoloBoard = id => solo.has(id);
export const hasSuperBoard = id => superBoards.has(id);
export const superBoardRule = id => superBoards.get(id) ?? null;
export const maxPoints = id => solo.get(id)?.max ?? superBoards.get(id)?.max ?? 1e9;

export function validPoints(id, score, policy) {
  if (id === "bricks" && policy !== undefined && policy !== classic)
    return policy === bricksCombo && Number.isSafeInteger(score) && score >= 0 && score <= comboMax && score % 5 === 0;
  if (typeof score !== "number" || !Number.isSafeInteger(score) || score < 0 || score > maxPoints(id)) {
    return false;
  }
  if (id === "bricks") return score % 10 === 0;
  const superRule = superBoards.get(id);
  if (superRule) return score % superRule.step === 0;
  return true;
}

export function soloFinished(id, record) {
  const rule = solo.get(id), r = record?.app_result;
  return Boolean(rule && r?.app_id === id && r.outcome === rule.outcome &&
    (rule.terminal ? rule.terminal(record) : record.phase === rule.phase));
}

// Asteroids carries its own assistance counters in id.run/v1. It does
// not emit the RunEnvelope fields used by Trio Drop. Keep its legacy
// records separate and reject hybrid records with conflicting flags.
function asteroidContract(id, record) {
  return id === "asteroids" && ["goal_wave","tier","debt","hints"].some(field => field in record);
}

function asteroidLoss(record) {
  const result = record.app_result;
  const envelope = ["app_id","ranked","cohort","adjusted","offline","settings","settings_rev","last_step_mode"];
  return record.run_schema === "id.run/v1" && !envelope.some(field => field in record) &&
    !["excluded_reason","provenance","metric","cohort"].some(field => field in result) &&
    result.leaderboard_eligible === true && result.score === record.score && record.score % 10 === 0 &&
    record.lives === 0 && record.paused === false && record.next_tick_assisted === false &&
    record.tier === 0 && record.debt === 0 && record.hints === 0 && record.steps === 0 &&
    record.goal_wave === 5 && Number.isInteger(record.wave) && record.wave >= 1 && record.wave <= 5 &&
    Number.isSafeInteger(record.ticks) && record.ticks > 0;
}

// Legacy Trio Drop emits only the top-level score. Never downgrade a
// versioned record to the legacy path if a field is missing or invalid.
export function soloPoints(id, record) {
  if (!soloFinished(id, record)) return null;
  const r = record.app_result, score = record[solo.get(id).field ?? "score"];
  if (r.result_kind !== "score" || !Array.isArray(r.players) || r.players.length !== 1 ||
      r.players[0] !== solo.get(id).player || !validPoints(id, score, id === "bricks" ? bricksPolicy(record) : undefined)) return null;
  if ("run_schema" in record) {
    if (asteroidContract(id, record)) return asteroidLoss(record) ? score : null;
    if (record.run_schema !== "id.run/v1" || record.app_id !== id || record.ranked !== true ||
        record.next_tick_assisted !== false || record.offline !== false || record.adjusted !== false ||
        record.settings_rev !== 0 || record.paused !== false || record.last_step_mode !== "play" ||
        !record.settings || typeof record.settings !== "object" || Array.isArray(record.settings) ||
        Object.keys(record.settings).length || "excluded_reason" in r ||
        record.cohort !== "default" || r.cohort !== record.cohort || r.metric !== "points" ||
        r.provenance !== "self_reported" || r.leaderboard_eligible !== true ||
        r.score !== score) return null;
  } else if (asteroidContract(id, record) || "ranked" in record || "cohort" in record ||
             "adjusted" in record || "offline" in record ||
             "next_tick_assisted" in record || "cohort" in r || "leaderboard_eligible" in r ||
             "provenance" in r || "metric" in r ||
             (id !== "trio-drop" || "score" in r) && r.score !== score) return null;
  return score;
}

// Only the trusted application supplies a score function. Pass the result
// of local simulation, never a verification object decoded from an upload.
export function createScoreAdapter(points, { max = Number.MAX_SAFE_INTEGER } = {}) {
  if (typeof points !== "function" || !Number.isSafeInteger(max) || max < 0)
    throw TypeError("A terminal score function and nonnegative maximum are required.");
  return function score(header, replay) {
    if (!header || !replay?.ok || !replay.verified || !replay.ended || replay.status !== "verified" ||
        !Number.isSafeInteger(replay.updates) || replay.updates < 1 || replay.nextTickAssisted ||
        replay.settingsChanged || replay.restarted || replay.rounds !== 1 ||
        typeof replay.finalStateHash !== "string" || !/^[a-f0-9]{64}$/.test(replay.finalStateHash)) return null;
    const value = points(header.appId, replay.records, header.settings);
    return Number.isSafeInteger(value) && value >= 0 && value <= max ? value : null;
  };
}

export function terminalPoints(id, record, settings = {}) {
  if (id !== "pacifism") return soloPoints(id, record);
  const result = record?.app_result;
  return result?.app_id === id && result.outcome === "game_over" && record.phase === "lost" &&
    result.result_kind === "score" && result.players?.length === 1 && result.players[0] === "pilot" &&
    record.score === result.score &&
    ["pacifism", "shepard"].includes(record.mode) && ["classic", "safe"].includes(record.initial?.walls) &&
    record.initial.walls === settings.walls && record.initial.curve === settings.curve &&
    (settings.curve === undefined || settings.curve === "ramp-v1") && validPoints(id, result.score)
    ? result.score : null;
}

export const scoreSimulation = createScoreAdapter(terminalPoints);

export function eligibleRun(session, restored) {
  if (!session || restored || session.offline !== false || session.nextTickAssisted !== false ||
      session.settingsChanged !== false || session.truncated !== false) return false;
  // Hint debt can already be repaid at the finish. A personal best must
  // still stay in practice if the input log contains a hint or restart.
  if (session.header?.appId !== "bricks") return true;
  const frames = session.frames;
  return Array.isArray(frames) && frames.every(frame => frame.kind !== "restart" &&
    (frame.kind !== "input" || ["a","d"].includes(frame.payload?.text)));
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

function verificationError(status) {
  switch (status) {
    case "divergent": return "Replay diverged. No verified result.";
    case "ineligible_practice": return "Practice run. No verified result.";
    case "build_mismatch": return "Original build unavailable.";
    case "missing_evidence": return "Missing replay evidence.";
    case "partial_budget": return "The replay exceeded the verification limit.";
    case "issuer_unavailable": return "Receipt signing unavailable.";
    case "unsupported": return "The host cannot verify this game.";
  }
}

// Inject a transport only in the online host. Discussion links open a
// dedicated composer. Viewing a game never writes a score or chat message.
const VALID_RECEIPT_METRICS = new Set([
  "points", "score", "timeMs", "ms", "frames", "level", "pct",
  "elo", "kda", "wins", "moves", "count", "speed", "ratio",
  "presses", "pings", "loops", "gems", "writes", "tests",
  "laps", "coins", "deaths", "kills", "assists", "health",
  "bestLapMs", "completionPct", "levelReached", "levelsCompleted",
]);
const VALID_VM_ABIS = new Set(["id.vm-replay/v1", "id.vm-watch/v1", "id.vm-telemetry/v1"]);
const VALID_VERIFIED_TIERS = new Set(["verified_roc", "verified_replay", "verified_ram_watch", "verified_host_abi"]);
const NORMALIZED_VERIFIED_PROVENANCE = new Set([
  "verified", "audited", "verified_tier",
  "verified_roc", "verified_replay", "verified_ram_watch", "verified_host_abi",
]);
const BOARD_SLUG_RE = /^[a-z0-9][a-z0-9_-]{0,31}(?::[a-z0-9][a-z0-9_.-]{0,31}){0,3}$/;
const DANGEROUS_BOARD_KEYS = new Set([
  "__proto__", "prototype", "constructor", "tostring", "valueof",
  "hasownproperty", "isprototypeof", "propertyisenumerable", "tolocalestring",
]);
const HEX64_RE = /^[a-f0-9]{64}$/;

const POOL_LOCAL_IDS = new Set([
  "pool", "super-backroom-pool", "backroom-pool", "super-pool",
  "pool-table", "backroom-pool-table", "super-pool-table", "super-backroom-pool-table",
]);
const POOL_LOCAL_FLAT = new Set([...POOL_LOCAL_IDS].map(s => s.replace(/-/g, "")));
const POOL_LOCAL_FAST_STRIP_RE = /[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g;
const POOL_LOCAL_STRIP_RE = /[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu;
const POOL_LOCAL_SEP_RE = /[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu;

function stripPoolLocal(text) {
  return text.replace(POOL_LOCAL_FAST_STRIP_RE, "").replace(POOL_LOCAL_STRIP_RE, "");
}

function normPoolLocalToken(text) {
  return stripPoolLocal(stripPoolLocal(text.normalize("NFD")).normalize("NFKC"))
    .trim().toLowerCase().replace(POOL_LOCAL_SEP_RE, "-").replace(/^-+|-+$/g, "");
}

function isPoolExcludedScopeLocal(value) {
  if (typeof value !== "string") return false;
  if (typeof value.isWellFormed === "function" && !value.isWellFormed()) return true;
  let text = stripPoolLocal(value);
  for (let i = 0; i < 16 && text.includes("%"); i++) {
    try {
      const decoded = decodeURIComponent(text);
      if (decoded === text) break;
      text = stripPoolLocal(decoded);
    } catch {
      break;
    }
  }
  if (text.includes("%")) return true;
  const full = normPoolLocalToken(text.replace(POOL_LOCAL_SEP_RE, "-").replace(/^-+|-+$/g, ""));
  if (POOL_LOCAL_IDS.has(full) || POOL_LOCAL_FLAT.has(full.replace(/-/g, ""))) return true;
  const canonical = stripPoolLocal(stripPoolLocal(text.normalize("NFD")).normalize("NFKC"));
  if (/[/:\\]/.test(canonical)) {
    const parts = canonical.split(/[/:\\]+/).filter(Boolean);
    for (const seg of parts) {
      const n = normPoolLocalToken(seg);
      if (POOL_LOCAL_IDS.has(n) || POOL_LOCAL_FLAT.has(n.replace(/-/g, ""))) return true;
    }
    if (parts.length >= 2) {
      const joined = normPoolLocalToken(parts.slice(1).join("-"));
      if (POOL_LOCAL_IDS.has(joined) || POOL_LOCAL_FLAT.has(joined.replace(/-/g, ""))) return true;
    }
  }
  return false;
}

function isValidBoardSlug(value) {
  if (typeof value !== "string" || !value || value.length > 64 || value.includes("..")) return false;
  if (!BOARD_SLUG_RE.test(value)) return false;
  for (const seg of value.split(":")) {
    if (DANGEROUS_BOARD_KEYS.has(seg.toLowerCase())) return false;
  }
  return true;
}

function normProvenanceToken(value) {
  if (typeof value !== "string") return null;
  const norm = value.trim().toLowerCase().replace(/[\s-]+/g, "_");
  return norm || null;
}

function hasStrictVerifiedProvenance(obj) {
  if (!obj || typeof obj !== "object") return false;
  let sawProvenance = false;
  for (const raw of [obj.trust, obj.verificationTier, obj.tier]) {
    if (raw !== undefined && raw !== null) {
      sawProvenance = true;
      const tok = normProvenanceToken(raw);
      if (!tok || !NORMALIZED_VERIFIED_PROVENANCE.has(tok)) return false;
    }
  }
  if (obj.row !== undefined && obj.row !== null) {
    if (typeof obj.row !== "object" || !hasStrictVerifiedProvenance(obj.row)) return false;
    sawProvenance = true;
  }
  return sawProvenance;
}

function sanitizeAppScopeForRunHeader(scope) {
  if (typeof scope !== "string") return "";
  return scope
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 80);
}

export function createAppServices({ id, hosted = false, params = new URLSearchParams(),
  request, canonicalRunJson, active = () => true }) {
  const online = hosted === true && typeof request === "function" &&
    typeof id === "string" && id.length <= 80 &&
    /^[a-z0-9][a-z0-9_-]{0,47}(?:\/[a-z0-9][a-z0-9_-]{0,63})?$/.test(id) &&
    !isPoolExcludedScopeLocal(id) && !hasOverride(params);
  const available = () => online && active();
  async function send(url,body,viewer,challenge) {
    if (!available()) throw Error("Online scorebook unavailable.");
    const response=await request(url,{
      cache:"no-store", mode:"same-origin", credentials:"same-origin", redirect:"error", referrerPolicy:"no-referrer",
      ...(challenge ? {headers:{"x-id-standings":challenge}} : {}),
      ...(body ? {method:"POST",headers:{"Content-Type":"application/json","x-id-viewer":viewer},
        body:JSON.stringify(body)} : {}),
    });
    if (!available()) throw Error("Reopen the game to view standings.");
    if (!response.ok) {
      const data=await response.json().catch(()=>({}));
      throw Error(verificationError(data.status) || "Scorebook request failed ("+response.status+").");
    }
    return response.json();
  }
  async function matches(receipt,runId,viewer,keys,verify=verifyScoreReceipt) {
    if (!receipt || receipt.playerId!==viewer || typeof viewer!=="string") return false;
    if (typeof receipt.sourceAppId==="string" && isPoolExcludedScopeLocal(receipt.sourceAppId)) return false;
    const isVmAbi = VALID_VM_ABIS.has(receipt.abi);
    const appIdMatches =
      receipt.appId === id ||
      (isVmAbi &&
        id.includes("/") &&
        receipt.appId === sanitizeAppScopeForRunHeader(id) &&
        receipt.systemId === id.slice(0, id.indexOf("/")) &&
        receipt.sourceAppId === id);
    if (!appIdMatches) return false;
    if (typeof runId!=="string" || !/^[a-zA-Z0-9_-]{8,128}$/.test(runId) || runId!==receipt.runId) return false;
    if (typeof receipt.metric!=="string" || !VALID_RECEIPT_METRICS.has(receipt.metric)) return false;
    if (!["replay","live"].includes(receipt.mode)) return false;
    if (receipt.abi!==undefined && receipt.abi!=="id.roc-web-wasm/v1" && !isVmAbi) return false;
    if (receipt.verificationTier!==undefined && !VALID_VERIFIED_TIERS.has(receipt.verificationTier)) return false;
    if (receipt.boardId!==undefined && !isValidBoardSlug(receipt.boardId)) return false;
    const isStandardPoints = receipt.metric==="points" && !isVmAbi && (!receipt.boardId || receipt.boardId==="main");
    const scoreOk = isStandardPoints
      ? validPoints(id,receipt.score,receipt.scoringPolicy)
      : (typeof receipt.score==="number" && Number.isFinite(receipt.score) && receipt.score>=0 && receipt.score<=1e9);
    if (!scoreOk) return false;
    const isHex64 = x => typeof x==="string" && HEX64_RE.test(x);
    const digestsOk = isVmAbi
      ? isHex64(receipt.buildSha256) &&
        isHex64(receipt.cartridgeSha256) &&
        (receipt.validatorSha256===undefined || isHex64(receipt.validatorSha256)) &&
        (receipt.coreWasmSha256===undefined || isHex64(receipt.coreWasmSha256))
      : isHex64(receipt.buildSha256) && isHex64(receipt.validatorSha256);
    return digestsOk &&
      Number.isSafeInteger(receipt.receivedAt) && receipt.receivedAt>0 && receipt.receivedAt<=8640000000000000 &&
      Number.isSafeInteger(receipt.elapsedMs) && receipt.elapsedMs>=0 &&
      await verify(receipt,keys,canonicalRunJson);
  }
  async function authenticate(result,{header,frames},viewer,canBeLive=false) {
    const receipt=result.receipt ?? result.run?.receipt;
    if (!receipt) {
      const status=result.status ?? result.verification?.status ?? result.run?.status;
      throw Error(verificationError(status) ||
        "No verified result. The run is unsupported, incomplete or ineligible.");
    }
    const keys=await readRunKeys(send);
    const verify=receipt.format==="id.score.board/v1" ? verifyCompetitionReceipt : verifyScoreReceipt;
    if (!await matches(receipt,header.runId,viewer,keys,verify) || receipt.buildSha256!==header.buildSha256 ||
        (!canBeLive && receipt.mode!=="replay") || receipt.evidenceSha256!==await scoreEvidenceDigest({header,frames},canonicalRunJson))
      throw Error("Could not authenticate the replay receipt.");
    return receipt;
  }
  return {
    get online() { return available(); },
    discussions() {
      if (!available()) return [];
      return [["irc","Live chat"],["forums","Forum"]].map(([app,label]) => ({
        label, href:"/try/player/?" + new URLSearchParams({ app, room:id }),
      }));
    },
    async verifiedStandings(friends=false,filters={}) {
      const {
        build,revision,since,until,
        trust:requested="verified_tier",
        boardId,
        includeSelfReported=false,
        aroundViewer=false,limit,offset=0,
      }=filters;
      // Only signed receipts bind builds, revisions and server timestamps.
      const filtered=Boolean(build || revision || since!==undefined || until!==undefined);
      const trust=filtered && requested==="all" ? "verified_tier" : requested;
      if (!["all","verified_tier","verified","audited","self_reported"].includes(trust) ||
          build && !/^[0-9a-f]{64}$/.test(build) || revision && !/^[0-9a-f]{40}$/.test(revision) ||
          [since,until].some(n=>n!==undefined && (!Number.isSafeInteger(n) || n<0 || n>8640000000000000)) ||
          since>until) throw Error("Invalid release or date filter.");
      if (boardId!==undefined && !isValidBoardSlug(boardId))
        throw Error("Invalid board slug.");
      const ruleset=filters.ruleset;
      if (ruleset!==undefined && (id!=="pacifism" || !isPacifismRuleset(ruleset)))
        throw Error("Invalid Pacifism ruleset.");
      const selection=filters.board;
      if (selection!==undefined && (typeof selection!=="string" || !/^[a-f0-9]{64}$/.test(selection)))
        throw Error("Invalid board ID.");
      const safeOffset=Number.isSafeInteger(offset) && offset>=0 ? offset : 0;
      const safeLimit=Number.isSafeInteger(limit) && limit>0 ? Math.min(250,limit) : undefined;
      const query=new URLSearchParams({scope:id,cohort:"all",filter:friends?"friends":"global",trust});
      if (boardId!==undefined) query.set("boardId",boardId);
      if (ruleset!==undefined) query.set("ruleset",String(ruleset));
      if (aroundViewer) query.set("aroundViewer","1");
      if (safeLimit!==undefined) query.set("limit",String(safeLimit));
      if (safeOffset>0) query.set("offset",String(safeOffset));
      if (includeSelfReported===true || trust==="self_reported") query.set("includeSelfReported","1");
      if (trust==="all") query.set("includeOffline","1");
      if (build) query.set("build",build);
      if (revision) query.set("revision",revision);
      if (since!==undefined) query.set("since",String(since));
      if (until!==undefined) query.set("until",String(until));
      if (selection) query.set("board",selection);
      const path="/try/league/api?"+query;
      const challenge=globalThis.crypto?.randomUUID?.().replaceAll("-","");
      const board=await send(path,undefined,undefined,challenge);
      if (board.format!=="id.leaderboard/v1" || board.scope!==id || board.disabled || !Array.isArray(board.rows) ||
          (ruleset!==undefined && board.ruleset!==ruleset))
        throw Error("Verified standings unavailable on this host.");
      const keys=await readRunKeys(send).catch(()=>null);
      const supported=matchesRunIssuer(keys?.issuer,globalThis.location?.origin) &&
        Array.isArray(keys.keys) && keys.keys.length>0 && typeof canonicalRunJson==="function" && !!globalThis.crypto?.subtle;
      if (selection || board.sources?.competition || board.pageProof || typeof board.board==="string" ||
          board.rows.some(r=>r?.source==="competition")) {
        if (!supported || (selection && board.board!==selection) ||
            !await verifyCompetitionPage(board,keys,canonicalRunJson,challenge,path) || !available())
          throw Error("Could not authenticate this competition.");
        return {...board,rawCount:board.rows.length,supported:true,hidden:0};
      }
      const claimedVerified=board.rows.filter(r=>r?.trust==="verified" || r?.trust==="audited");
      const rawCount=board.rows.length;
      const rows=[];
      if (supported && trust!=="self_reported") {
        const checked=await Promise.all(claimedVerified.map(async row=>
          hasStrictVerifiedProvenance(row) &&
          row?.trust===(row?.receipt?.mode==="live"?"audited":"verified") && !row.adjusted && !row.nextTickAssisted &&
          (trust==="all" || trust==="verified_tier" || row.trust===trust) && (!build || row.receipt?.buildSha256===build) &&
          (!revision || row.receipt?.revision===revision) && !(row.receipt?.receivedAt<since || row.receipt?.receivedAt>until) &&
          row.score===row.receipt?.score && await matches(row.receipt,row.runId,row.playerId,keys)));
        checked.forEach((ok,i)=>{ if (ok) rows.push(claimedVerified[i]); });
      }
      const allowSelfReported=includeSelfReported===true || trust==="self_reported" || trust==="all";
      const rawSelf=Array.isArray(board.selfReportedRows) ? board.selfReportedRows : [];
      const selfReportedRows=allowSelfReported
        ? (rawSelf.length ? rawSelf : board.rows.filter(r=>
            normProvenanceToken(r?.trust)==="self_reported" || normProvenanceToken(r?.verificationTier)==="self_reported"))
        : [];
      const stepAssistedRows=trust==="all" && Array.isArray(board.stepAssistedRows) ? board.stepAssistedRows : [];
      const offlineRows=trust==="all" && Array.isArray(board.offlineRows) ? board.offlineRows : [];
      const totalPlayers=Number.isSafeInteger(board.totalPlayers) && board.totalPlayers>0 ? board.totalPlayers : null;
      const viewerRankRaw=board.viewerRank && Number.isSafeInteger(board.viewerRank.rank) ? board.viewerRank : null;
      const viewerRank=viewerRankRaw && (allowSelfReported || hasStrictVerifiedProvenance(viewerRankRaw))
        ? viewerRankRaw : null;
      const viewerWindow=(Array.isArray(board.viewerWindow) ? board.viewerWindow : [])
        .filter(r=>allowSelfReported || hasStrictVerifiedProvenance(r));
      const hasMore=Boolean(board.hasMore);
      const nextCursor=board.nextCursor ?? null;
      return {
        rows,
        selfReportedRows,
        stepAssistedRows,
        offlineRows,
        boardId:board.boardId ?? board.boardSpec?.boardId ?? boardId ?? "main",
        boardSpec:board.boardSpec ?? null,
        boards:Array.isArray(board.boards) ? board.boards : [],
        selfReportedAvailable:board.selfReportedAvailable !== false,
        totalPlayers,
        offset:Number.isSafeInteger(board.offset) ? board.offset : safeOffset,
        rawCount,
        hasMore,
        nextCursor,
        viewerRank,
        viewerWindow,
        viewer:board.viewer,
        supported,
        hidden:claimedVerified.length-rows.length,
      };
    },
    witness(session,viewer,report) {
      if (!available() || typeof session?.watch!=="function") throw Error("Live witnessing unavailable.");
      const header=publicLiveHeader(id,session.header,viewer);
      const initial=session.frames;
      if (initial.length!==1 || initial[0].kind!=="start") throw Error("Start a fresh run.");
      const frames=[publicLiveFrame(header,initial[0],0)];
      const path="/try/runs/"+header.runId;
      let stopped=false, ended=false, sent=0, busy=false, token, timer;
      let size=JSON.stringify({header,frames}).length;
      function stop(message,receipt) {
        if (stopped) return;
        stopped=true;
        clearTimeout(timer);
        unsubscribe();
        report(message,receipt,true);
      }
      function failed() {
        stop("Live sharing stopped. Earlier frames may be public. Review the saved replay to retry.");
      }
      // Only one batch can own the current challenge. A missing challenge
      // permanently removes live eligibility, but leaves replay available.
      async function flush() {
        if (stopped || busy || sent===frames.length) return;
        busy=true;
        try {
          if (!sent) {
            const start=await send("/try/runs/start",{header,liveWitness:true},viewer);
            if (stopped) return;
            token=start.witnessToken;
          }
          const batch=frames.slice(sent,sent+64);
          const reply=await send(path+"/frames",{frames:batch,...(token?{witnessToken:token}:{})},viewer);
          if (stopped) return;
          sent+=batch.length;
          const witnessed=!!token;
          token=token && reply.witnessToken;
          if (ended && sent===frames.length) {
            const result=await send(path+"/verify",{},viewer);
            if (stopped) return;
            if (frames.some(f=>f.offline)) header.offline=true;
            const receipt=await authenticate(result,{header,frames},viewer,witnessed && !header.offline);
            stop(receipt.mode==="live"?"Live witnessed":"Replay checked",receipt);
          } else {
            report(token?"Sharing live":"Sharing for replay check only");
          }
        } catch {
          failed();
        } finally {
          busy=false;
          if (!stopped && sent<frames.length) {
            if (ended || frames.length-sent>=64) void flush();
            else if (!timer) timer=setTimeout(()=>{ timer=null; void flush(); },550);
          }
        }
      }
      const unsubscribe=session.watch(raw=>{
        if (stopped || ended) return;
        try {
          const frame=publicLiveFrame(header,raw,frames.length);
          size+=JSON.stringify(frame).length+1;
          if (size>2*1024*1024 || frames.length>=4096) return failed();
          frames.push(frame);
          ended=frame.kind==="end";
          if (ended || frames.length-sent>=64) {
            clearTimeout(timer);
            timer=null;
            void flush();
          } else if (!timer) {
            timer=setTimeout(()=>{ timer=null; void flush(); },550);
          }
        } catch {
          failed();
        }
      });
      report("Starting live sharing…");
      void flush();
      return ()=>stop("Sharing stopped. Earlier frames may remain public.");
    },
    async review(bundle,viewer,replicate=false) {
      if (!available()) throw Error("Online publication unavailable.");
      const proof=await previewScoreRun(id,bundle,viewer,replicate,canonicalRunJson);
      // Send the immutable JSON the player saw, never re-read the guest,
      // local history or mutable profile after the confirmation gesture.
      const json=JSON.stringify(proof);
      return {json,async publish() {
        const {header,frames}=JSON.parse(json), {runId}=header;
        const path="/try/runs/"+encodeURIComponent(runId);
        await send("/try/runs/start",header,viewer);
        for (let i=0;i<frames.length;i+=64) await send(path+"/frames",{frames:frames.slice(i,i+64)},viewer);
        const result=await send(path+"/verify",{},viewer);
        return authenticate(result,{header,frames},viewer);
      }};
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
export function scoreHistory(rows, id, player, top = false, policy) {
  const mine = rows.filter(r => r.id===id && r.player===player && (!top || !r.practice) &&
    (id!=="bricks" || (r.scoringPolicy ?? classic)===(policy ?? classic)));
  return mine.sort(top ? byPoints : byTime).slice(0,top ? 5 : 10);
}

export function mergeHistory(...sources) {
  const groups = new Map();
  for (const rows of sources) {
    if (!Array.isArray(rows)) continue;
    for (const row of rows) {
      if (!row || !solo.has(row.id) || !validPoints(row.id,row.score,row.scoringPolicy) ||
          !Number.isInteger(row.player) || row.player<0 || row.player>3 ||
          !Number.isSafeInteger(row.at) || row.at<=0 || row.at>8640000000000000 ||
          typeof row.practice!=="boolean") continue;
      const {id,player,score,at,practice}=row;
      const version=id==="bricks" && row.scoringPolicy===bricksCombo ? {scoringPolicy:bricksCombo} : {};
      const key=id+"/"+player+"/"+(version.scoringPolicy ?? "");
      if (!groups.has(key)) groups.set(key,new Map());
      groups.get(key).set(at+"/"+score+"/"+practice,{id,player,score,at,practice,...version});
    }
  }
  const kept=[];
  for (const group of groups.values()) {
    const rows=[...group.values()];
    const {id,player,scoringPolicy}=rows[0];
    kept.push(...new Set([...scoreHistory(rows,id,player,false,scoringPolicy),...scoreHistory(rows,id,player,true,scoringPolicy)]));
  }
  return kept;
}
