// Exact public subset of id.run/v1, shared by the scorebook and publisher.
// This checks disclosure only. A validator must still replay every frame.
const controls = new Map([
  ["asteroids", ["a","d","w"," ","h"]],
  ["bricks", ["a","d"]],
  ["space-invaders", ["a","d"," ","Enter"]],
  ["trio-drop", ["a","d","w","s","x"]],
  ["yacht", ["roll",..."12345","ones","twos","threes","fours","fives","sixes",
    "three_kind","four_kind","full_house","small_straight","large_straight","yacht","chance"]],
  ["pacifism", ["a","d","w","s","c","v"]],
]);
const only = (obj, keys) => obj && typeof obj==="object" && !Array.isArray(obj) &&
  Object.keys(obj).every(key=>keys.includes(key));
const uint = n => Number.isSafeInteger(n) && n>=0;
const hash = value => typeof value==="string" && /^[0-9a-f]{64}$/.test(value);

function allowedSettings(id, settings) {
  if (!only(settings,["appVersion","walls","curve","feel","backdrop"]) ||
      !["string","number"].includes(typeof settings.appVersion) ||
      !/^\d{1,10}(?:\.\d{1,10}){0,2}$/.test(String(settings.appVersion))) return false;
  if (id!=="pacifism") return only(settings,["appVersion"]);
  return ["classic","safe"].includes(settings.walls) &&
    [undefined,"ramp-v1"].includes(settings.curve) &&
    ["linear","fine","fast"].includes(settings.feel) &&
    ["grid","plain","contrast"].includes(settings.backdrop);
}

function publicInput(id, text) {
  if (controls.get(id).includes(text)) return true;
  if (id!=="pacifism" || typeof text!=="string" || text.length>64) return false;
  const {dx,dy}=JSON.parse(text);
  return Number.isInteger(dx) && Number.isInteger(dy) && dx*dx+dy*dy<=36*36 &&
    text===JSON.stringify({cap:"steer",dx,dy});
}

function publicFrame(header, frame, index, length) {
  if (!only(frame,["seq","kind","mode","dtMs","nowMs","seat","offline","payload","stateHash"]) ||
      frame.seq!==index+1 || !uint(frame.dtMs) || !uint(frame.nowMs) ||
      ![0,1].includes(frame.seat) || typeof frame.offline!=="boolean" ||
      (frame.stateHash!==undefined && !hash(frame.stateHash)) ||
      (frame.kind==="tick" ? frame.mode!=="play" : frame.mode!==undefined)) return false;
  const p=frame.payload, id=header.appId;
  if (index===0) {
    if (frame.kind!=="start" || !only(p,["paused","seed","settings","settingsHash","bootstrap"]) ||
        typeof p.paused!=="boolean" || p.seed!==header.seed || p.settingsHash!==header.settingsHash ||
        !allowedSettings(id,p.settings) ||
        !Object.keys({...p.settings,...header.settings}).every(k=>p.settings[k]===header.settings[k])) return false;
    if (!p.bootstrap) return p.bootstrap===undefined;
    const {walls,curve}=p.settings;
    return id==="pacifism" && Array.isArray(p.bootstrap) && p.bootstrap.length===1 &&
      only(p.bootstrap[0],["seat","text"]) && p.bootstrap[0].seat===1 &&
      p.bootstrap[0].text===JSON.stringify({action:"pacifism.start",walls,curve});
  }
  if (index===length-1) return frame.kind==="end" && only(p,["reason"]) &&
    ["finished","game_over"].includes(p.reason);
  switch (frame.kind) {
    case "input":
      return only(p,["text","actorType"]) && [undefined,"human"].includes(p.actorType) && publicInput(id,p.text);
    case "tick":
      return only(p,["interval","now","preInputs"]) && uint(p.interval) && p.now===frame.nowMs &&
        (p.preInputs===undefined || id==="asteroids" && Array.isArray(p.preInputs) && p.preInputs.length<=4 &&
          p.preInputs.every(event=>only(event,["seat","text"]) && event.seat===1 && ["a","d","w"," "].includes(event.text)));
    case "pause":
    case "resume":
      return only(p,["reason"]) && [undefined,"begin_input","clock_sync"].includes(p.reason);
    default:
      return false;
  }
}

function allowedHeader(h) {
  try {
    const {consent,participants}=h;
    return Boolean(only(h,["format","runId","appId","appVersion","buildSha256","modeRoot","seed",
      "settings","settingsHash","startedAt","participants","offline","consent"]) &&
      h.format==="id.run/v1" && typeof h.runId==="string" && /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,127}$/.test(h.runId) &&
      controls.has(h.appId) && h.modeRoot==="player" && hash(h.buildSha256) && hash(h.settingsHash) &&
      typeof h.seed==="string" && /^\d{1,20}$/.test(h.seed) && uint(h.startedAt) && typeof h.offline==="boolean" &&
      allowedSettings(h.appId,h.settings) && h.appVersion===String(h.settings.appVersion) &&
      only(consent,["privateArchive","publicGraph","replicate"]) && consent.publicGraph===true &&
      typeof consent.privateArchive==="boolean" && [undefined,false,true].includes(consent.replicate) &&
      Array.isArray(participants) && participants.length===1 && only(participants[0],["seat","playerId"]) &&
      participants[0].seat===1 && participants[0].playerId==="local");
  } catch {
    return false;
  }
}

export function publicScoreRun(bundle) {
  try {
    const {header,frames}=bundle;
    return allowedHeader(header) && Array.isArray(frames) && frames.length>=3 &&
      frames.every((f,i)=>publicFrame(header,f,i,frames.length));
  } catch {
    return false;
  }
}

export function publicLiveHeader(id,h,viewer) {
  if (h?.appId!==id || h?.offline!==false || !viewer || h.participants?.length!==1 ||
      !["local",viewer].includes(h.participants[0]?.playerId)) throw Error("Live witnessing unavailable.");
  const header={...h,runId:crypto.randomUUID(),participants:[{seat:1,playerId:"local"}],
    consent:{privateArchive:true,publicGraph:true}};
  if (!allowedHeader(header)) throw Error("Unsupported live settings.");
  return header;
}

export function publicLiveFrame(header,raw,index) {
  const frame=structuredClone(raw);
  if (index===0) delete frame.payload.restartedFromRunId;
  const end=frame.kind==="end";
  if (end) delete frame.payload.app_result;
  if (!publicFrame(header,frame,index,end?index+1:Infinity) || (index===0 || end) && !hash(frame.stateHash))
    throw Error("Unsupported input. Live sharing stopped.");
  return frame;
}

// The operator binding and browser location must each name the exact
// origin. Allow HTTP only for local development, including test servers.
export function matchesRunIssuer(issuer, origin) {
  if (typeof issuer !== "string" || issuer !== origin) return false;
  try {
    const url = new URL(issuer);
    return url.origin === issuer && (url.protocol === "https:" ||
      url.protocol === "http:" && ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname));
  } catch {
    return false;
  }
}

// Older Launchpad WebViews block /.well-known/ subresources. Prefer the
// equivalent player endpoint there. A server still on the previous release
// may lack the alias. Never retry a registry that fails receipt validation.
export async function readRunKeys(read, agent = globalThis.navigator?.userAgent) {
  if (agent?.includes("IDLaunchpadAndroid/")) {
    try { return await read("/try/player/run-keys.json"); }
    catch (error) {
      if (error?.name === "AbortError" || error?.name === "TimeoutError") throw error;
    }
  }
  return read("/.well-known/id-run-keys.json");
}

// Use the host's id.run/v1 serializer for both identity and signing. Keys
// come from the active site's HTTPS endpoint, never from a result or peer.
const bytes = text => new TextEncoder().encode(text);
const unhex = hex => Uint8Array.from(hex.match(/../g),pair=>parseInt(pair,16));
async function digest(data) {
  const sum=await crypto.subtle.digest("SHA-256",data);
  return Array.from(new Uint8Array(sum),byte=>byte.toString(16).padStart(2,"0")).join("");
}
export const SUPPORTED_RECEIPT_ABIS = Object.freeze([
  "id.roc-web-wasm/v1",
  "id.vm-replay/v1",
  "id.vm-watch/v1",
  "id.vm-telemetry/v1",
]);
export const VALID_RECEIPT_METRICS = Object.freeze([
  "points", "score", "timeMs", "ms", "frames", "level", "pct",
  "elo", "kda", "wins", "moves", "count", "speed", "ratio",
  "presses", "pings", "loops", "gems", "writes", "tests",
  "laps", "coins", "deaths", "kills", "assists", "health",
  "bestLapMs", "completionPct", "levelReached", "levelsCompleted",
]);

export async function verifyScoreReceipt(receipt, keyset, canonicalRunJson) {
  if (!matchesRunIssuer(receipt?.issuer,globalThis.location?.origin)) return false;
  return verifyWithRegistry(receipt, keyset, canonicalRunJson);
}

// For local playback only. A peer's assertion about its origin is not a
// registry. This function only attributes a receipt to the user's chosen key.
export async function verifyPeerReceipt(receipt, publicKey, canonicalRunJson) {
  if (!hash(publicKey) || !matchesRunIssuer(receipt?.issuer,receipt?.issuer)) return false;
  const key = { algorithm: "Ed25519", publicKey, keyId: await digest(unhex(publicKey)) };
  return verifyWithRegistry(receipt, { issuer: receipt.issuer, keys: [key] }, canonicalRunJson);
}

// A private competition receipt can confirm its owner's submission.
// It cannot stand in for a replay receipt or an authenticated public page.
export async function verifyCompetitionReceipt(receipt, keyset, canonicalRunJson) {
  return matchesRunIssuer(receipt?.issuer,globalThis.location?.origin) && hash(receipt?.board?.id) &&
    verifyWithRegistry(receipt,keyset,canonicalRunJson,"id.score.board/v1");
}

export async function verifyCompetitionPage(body, keyset, canonicalRunJson, challenge, request) {
  try {
    const {pageProof,...page}=body;
    return matchesRunIssuer(pageProof?.issuer,globalThis.location?.origin) && hash(page.board) &&
      page.sources?.competition===true && typeof challenge==="string" && /^[a-f0-9]{32}$/.test(challenge) &&
      pageProof.challenge===challenge && pageProof.request===request &&
      await digest(bytes(canonicalRunJson(page)))===pageProof.evidenceSha256 &&
      await verifyWithRegistry(pageProof,keyset,canonicalRunJson,"id.score.page/v1");
  } catch { return false; }
}

async function verifyWithRegistry(receipt, keyset, canonicalRunJson, format="id.run.receipt/v1") {
  try {
    const {signature,...signed}=receipt, {resultId,...result}=signed;
    if (signed.format!==format || signed.issuer!==keyset.issuer ||
        signature.algorithm!=="Ed25519" || !hash(signature.keyId) ||
        typeof signature.signature!=="string" || !/^[a-f0-9]{128}$/.test(signature.signature) ||
        !hash(resultId) || !hash(signed.evidenceSha256)) return false;
    const key=keyset.keys.find(k=>k.algorithm==="Ed25519" && k.keyId===signature.keyId);
    if (!hash(key?.publicKey) || await digest(unhex(key.publicKey))!==signature.keyId ||
        await digest(bytes(canonicalRunJson(result)))!==resultId) return false;
    const imported=await crypto.subtle.importKey("raw",unhex(key.publicKey),"Ed25519",false,["verify"]);
    return await crypto.subtle.verify("Ed25519",imported,unhex(signature.signature),
      bytes("id.run.receipt/v1\n"+canonicalRunJson(signed)));
  } catch {
    return false;
  }
}

// Keep the original (possibly private) run immutable. Repeated reviews of
// the same evidence and disclosure choice produce the same public run ID.
export async function previewScoreRun(id, bundle, viewer, replicate, canonicalRunJson) {
  const {header:h,summary,frames}=bundle ?? {};
  if (!h || !Array.isArray(frames) || h.appId!==id || summary?.lifecycle!=="ended" ||
      !hash(frames[0]?.stateHash) || !hash(frames.at(-1)?.stateHash))
    throw Error("Missing evidence. Finish a recorded game first.");
  if (summary.truncated || summary.nextTickAssisted || summary.restarted || summary.settingsChanged ||
      frames[0].payload?.restoredFromSnapshot)
    throw Error("Practice only. Start a fresh game without assists or restored saves.");
  if (!viewer || h.participants?.length!==1 || !["local",viewer].includes(h.participants[0]?.playerId))
    throw Error("This run belongs to another player.");
  const header={...h,runId:"preview-only",participants:[{seat:1,playerId:"local"}],
    consent:{privateArchive:true,publicGraph:true,...(replicate===true?{replicate:true}:{})}};
  const proof=structuredClone({header,frames});
  delete proof.frames[0].payload.restartedFromRunId;
  delete proof.frames.at(-1).payload.app_result;
  if (!publicScoreRun(proof))
    throw Error("Unsupported or private replay. Only standard game controls can be published.");
  proof.header.runId="score-"+await digest(bytes(canonicalRunJson({viewer,...proof})));
  if (proof.frames.length>4096 || bytes(canonicalRunJson(proof)).length>2*1024*1024)
    throw Error("Replay exceeds this host’s verification limit.");
  return proof;
}

export const scoreEvidenceDigest=(proof,canonicalRunJson)=>digest(bytes(canonicalRunJson(proof)));
