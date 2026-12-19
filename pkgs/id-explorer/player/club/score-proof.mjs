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

function publicFrame(header, frame, index, frames) {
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
  if (index===frames.length-1) return frame.kind==="end" && only(p,["reason"]) &&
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

export function publicScoreRun(bundle) {
  try {
    const {header:h,frames}=bundle, {consent,participants}=h;
    return Boolean(only(h,["format","runId","appId","appVersion","buildSha256","modeRoot","seed",
      "settings","settingsHash","startedAt","participants","offline","consent"]) &&
      h.format==="id.run/v1" && typeof h.runId==="string" && /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,127}$/.test(h.runId) &&
      controls.has(h.appId) && h.modeRoot==="player" && hash(h.buildSha256) && hash(h.settingsHash) &&
      typeof h.seed==="string" && /^\d{1,20}$/.test(h.seed) && uint(h.startedAt) && typeof h.offline==="boolean" &&
      allowedSettings(h.appId,h.settings) && h.appVersion===String(h.settings.appVersion) &&
      only(consent,["privateArchive","publicGraph","replicate"]) && consent.publicGraph===true &&
      typeof consent.privateArchive==="boolean" && [undefined,false,true].includes(consent.replicate) &&
      Array.isArray(participants) && participants.length===1 && only(participants[0],["seat","playerId"]) &&
      participants[0].seat===1 && participants[0].playerId==="local" &&
      Array.isArray(frames) && frames.length>=3 && frames.every((f,i)=>publicFrame(h,f,i,frames)));
  } catch {
    return false;
  }
}
