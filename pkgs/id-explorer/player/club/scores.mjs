import {accountSuffix} from "./identity.mjs";
import { competitionKey } from "./competition.mjs";
// The local scorebook is a personal-best table. Reloading a save or
// drawing a frame twice cannot duplicate a win. Private backup never
// submits a league result. Only the league buttons can publish a score.
import { hasSoloBoard, mergeHistory, scoreHistory, soloFinished, soloPoints } from "./app-services.mjs";
import { portrait } from "./playhouse.mjs";

const avatars = ["fox","owl","cat","frog"];
const tiles = ["dusk","mint","ember"];
const levels = ["","Easy","Normal","Hard"];
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const slot = "id-midway/players/v1";
// Stable league cohorts; server accepts only 21 through 28 for Pacifism.
const pacifismBoards = new Map([
  [21,"Pacifism · Classic · Ramp"], [22,"Pacifism · Safe walls · Ramp"],
  [23,"Pacifism · Classic · Legacy"], [24,"Pacifism · Safe walls · Legacy"],
  [25,"Shepard · Classic · Ramp"], [26,"Shepard · Safe walls · Ramp"],
  [27,"Shepard · Classic · Legacy"], [28,"Shepard · Safe walls · Legacy"],
]);
export function pacifismLevel(records) {
  const {walls,curve}=records?.initial ?? {}, mode=records?.mode;
  if (!["pacifism","shepard"].includes(mode) || !["classic","safe"].includes(walls) ||
      (curve!==undefined && curve!=="ramp-v1")) return null;
  return 21+(walls==="safe"?1:0)+(curve===undefined?2:0)+(mode==="shepard"?4:0);
}
const levelOf = (id,records) => hasSoloBoard(id) ? 2 : id==="pacifism" ? pacifismLevel(records) :
  [1,2,3].includes(records.difficulty) ? records.difficulty : 2;
const validScore = score => Number.isSafeInteger(score) && score >= 0 && score <= 1e9;
const boardKey = (id,level) => id+"/"+level;
const cleanName = name => Array.from(String(name).trim().replace(/[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g,"")).slice(0,24).join("").trim();

export function readBook(raw) {
  let value;
  try { value = JSON.parse(raw); } catch {}
  const players = avatars.map((avatar,i)=>{
    const user = value?.players?.[i];
    return {
      name: typeof user?.name==="string" && cleanName(user.name) || "Player "+(i+1),
      avatar: avatars.includes(user?.avatar) ? user.avatar : avatar,
    };
  });
  const best = {};
  for (const [key,scores] of Object.entries(value?.best || {})) {
    if ((/^(?!pacifism\/)[a-z][a-z0-9-]{0,47}\/[123]$/.test(key) ||
        /^pacifism\/2[1-8]$/.test(key)) && Array.isArray(scores)) {
      best[key] = players.map((_,i)=>validScore(scores[i]) ? scores[i] : null);
    }
  }
  const order = value?.order;
  return {players,best,history:mergeHistory(value?.history),tiles:tiles.includes(value?.tiles) ? value.tiles : "dusk",
    order:Array.isArray(order) && order.length===4 && new Set(order).size===4 &&
      order.every(n=>Number.isInteger(n) && n>=0 && n<4) ? order : [0,1,2,3]};
}

export function assignSeat(book,seat,person) {
  const old = book.order.indexOf(person);
  if (old<0 || !Number.isInteger(seat) || seat<0 || seat>=4) return;
  [book.order[old],book.order[seat]]=[book.order[seat],book.order[old]];
}

const pairFields = {
  "pig-picnic":["p1","p2"], "pairs-parlor":["rose","teal"],
  "lantern-boxes":["a_score","b_score"], "pebble-sow":["a_score","b_score"],
  "glass-orchard":["amber_score","blue_score"], cairn:["x_score","o_score"],
  "dockyard-dash":["a","b"], "lantern-karts":["a","b"],
};

// Only a human's own seat qualifies. The shared match score is often the
// winning bot's total. Match-only worlds use a 2/1/0 win/draw/loss scale.
export function finalScores(id,r) {
  if (hasSoloBoard(id)) {
    const points=soloPoints(id,r);
    return points===null ? [] : [points];
  }
  const result = r?.app_result;
  if (!result || result.app_id!==id || !result.outcome || result.outcome==="in_progress") return [];
  let scores;
  if (id==="pacifism") {
    if (r.phase!=="lost" || result.outcome!=="game_over" || pacifismLevel(r)===null) return [];
    scores=[result.score];
  } else if (Number.isInteger(r.humans) && r.humans>=1 && r.humans<=4) {
    scores = Array.from({length:r.humans},(_,i)=>r["p"+(i+1)]);
  } else if (Object.hasOwn(pairFields,id)) {
    scores = pairFields[id].map(field=>r[field]);
  } else if (id==="crank-castle") {
    scores = [result.score,result.score];
  } else if (id==="loomdeep") {
    scores = r.iris?.owner && r.iris.owner!=="0" ? [r.moss.score,r.iris.score] : [result.score];
  } else if (validScore(result.score)) {
    scores = [result.score];
  } else if (result.result_kind==="match" && result.players?.length===2) {
    scores = result.players.map(p=>result.outcome==="draw" ? 1 : result.outcome===p ? 2 : 0);
  }
  return scores?.every(validScore) ? scores : [];
}

// The hotel only receives a summary for this game and the active owner.
// A personal score is never a league receipt. Keep partial runs watchable.
export function cabinetHistoryRow(run, appId, owner) {
  const header=run?.header, summary=run?.summary;
  if (!owner || header?.appId!==appId || run.appId!==appId || header.runId!==run.runId ||
      !/^[A-Za-z0-9_-]{8,128}$/.test(run.runId) ||
      header.participants?.[0]?.playerId!==owner || !Array.isArray(run.frames) ||
      run.frames.length<2 || !summary || summary.frameCount!==run.frames.length) return null;
  const ended=summary.lifecycle==="ended";
  const records=summary.records;
  let score=null;
  if (ended && records) {
    try {
      const points=finalScores(appId,records)[0];
      if (validScore(points)) score=points;
      // Personal practice scores can be ineligible for public verification.
      else if (hasSoloBoard(appId) && soloFinished(appId,records) && validScore(records.score)) score=records.score;
    } catch { /* An unrecognized record cannot supply points. */ }
  }
  return {runId:run.runId,appId,owner,startedAt:run.startedAt,endedAt:ended?summary.endedAt:null,
    frameCount:run.frames.length,score,offline:!!run.offline,local:true,
    replayable:!summary.truncated && run.frames[0]?.kind==="start"};
}

export function recordBest(book,id,r) {
  const scores = finalScores(id,r);
  if (!scores.length) return false;
  const key = boardKey(id,levelOf(id,r));
  const best = book.best[key] ??= [null,null,null,null];
  let changed = false;
  scores.forEach((score,seat)=>{
    const index = book.order[seat];
    if (best[index]===null || score>best[index]) {
      best[index]=score;
      changed=true;
    }
  });
  return changed;
}

export function standings(book,id,level) {
  const best=book.best[boardKey(id,level)] || [];
  let rank=0, prev=null;
  return best.map((score,i)=>({score,i,...book.players[i]}))
    .filter(row=>validScore(row.score))
    .sort((a,b)=>b.score-a.score)
    .map((row,index)=>{
      if (row.score!==prev) rank=index+1;
      prev=row.score;
      return {...row,rank};
    });
}

function node(tag,text) {
  const el=document.createElement(tag);
  if (text!=null) el.textContent=text;
  return el;
}
function button(label,fn) {
  const el=node("button",label);
  el.type="button";
  el.onclick=fn;
  return el;
}
function picker(label,choices,selected,choose) {
  const el=node("select");
  el.setAttribute("aria-label",label);
  choices.forEach(([value,text])=>el.add(new Option(text,value)));
  el.value=selected;
  el.onchange=()=>choose(el.value);
  return el;
}
function face(avatar) {
  const image=node("canvas");
  image.setAttribute("aria-hidden","true");
  image.width=image.height=80;
  const ctx=image.getContext("2d");
  if (ctx) portrait(ctx,avatars.includes(avatar)?avatar:avatars[0],40,40,34);
  return image;
}
function ranking(rows,action) {
  const list=node("ol");
  for (const row of rows) {
    const entry=node("li");
    const name=node("bdi",row.name);
    if (row.id) name.title=row.id;
    entry.append(node("span","#"+row.rank),face(row.avatar),name,node("strong",String(row.score)));
    if (action) entry.append(action(row));
    list.append(entry);
  }
  return list;
}

function replayLink(receipt) {
  const link=node("a","Watch replay");
  link.href="/try/runs/"+encodeURIComponent(receipt.runId)+"?format=html";
  return link;
}

const POOL_EXCLUDED_RE = /^(?:super-)?(?:backroom-)?pool(?:-table)?$/;
function isPoolApp(appId) {
  if (typeof appId !== "string") return false;
  const norm = appId.trim().toLowerCase().replace(/[\s_./\\:+]+/g, "-").replace(/^-+|-+$/g, "");
  return POOL_EXCLUDED_RE.test(norm) || POOL_EXCLUDED_RE.test(norm.replace(/-/g, ""));
}

function releaseFilters(filters,apply) {
  const panel=node("details"), grid=node("div"), status=node("p");
  grid.className="release-filters";
  status.setAttribute("role","status");
  function field(name,type,value) {
    const input=node("input"), label=node("label",name);
    input.type=type;
    input.value=value ?? "";
    label.append(input);
    grid.append(label);
    return input;
  }
  const date=ms=>ms===undefined?"":new Date(ms).toISOString().slice(0,10);
  const build=field("Build SHA-256","text",filters.build);
  const revision=field("Source revision","text",filters.revision);
  const first=field("Received from (UTC)","date",date(filters.since));
  const last=field("Through (UTC)","date",date(filters.until));
  const trust=picker("Validation mode",[["all","All ranked"],["verified_tier","Live and replay"],["audited","Live only"],
    ["verified","Replay only"]],filters.trust || "all",()=>{});
  const label=node("label","Validation mode");
  label.append(trust);
  grid.append(label);
  const submit=button("Apply filters",()=>{
    const values={build:build.value.trim().toLowerCase(),revision:revision.value.trim().toLowerCase(),trust:trust.value};
    if (values.build && !/^[0-9a-f]{64}$/.test(values.build)) {
      status.textContent="Enter all 64 hexadecimal digits of the build ID.";
      return;
    }
    if (values.revision && !/^[0-9a-f]{40}$/.test(values.revision)) {
      status.textContent="Enter all 40 hexadecimal digits of the source revision.";
      return;
    }
    if (first.value) values.since=first.valueAsNumber;
    if (last.value) values.until=last.valueAsNumber+86400000-1;
    if (!first.validity.valid || !last.validity.valid || values.since<0 || values.until<0 || values.since>values.until) {
      status.textContent="Choose a valid date range beginning in 1970 or later.";
      return;
    }
    apply(values);
  });
  const active=filters.build || filters.revision || filters.since!==undefined || filters.until!==undefined ||
    filters.trust && filters.trust!=="all";
  panel.append(node("summary","Filter by release or date"+(active?" · Active":"")),grid,submit,
    button("Clear filters",()=>apply({})),status);
  return panel;
}

function checkedScores(rows,narrow) {
  // A server may return different releases or settings. Do not compare a
  // score across distinct executable, validator or rules boundaries.
  const groups=new Map();
  for (const row of rows) {
    const r=row.receipt;
    const key=competitionKey(r,row.cohort);
    if (!groups.has(key)) groups.set(key,[]);
    groups.get(key).push(row);
  }
  const panel=node("div");
  for (const group of groups.values()) {
    const r=group[0].receipt;
    const meta=node("details");
    meta.append(node("summary",r.appId+" · "+(r.gameMode || "Standard")+" · Build "+r.buildSha256.slice(0,10)+
      " · Source "+(r.revision?.slice(0,10) || "unknown")+" · Validator "+r.validatorSha256.slice(0,10)),
      node("p","Build "+r.buildSha256),button("Show only this build",()=>narrow({build:r.buildSha256})),
      node("p","Source revision "+(r.revision || "unavailable")),node("p","Validator "+r.validatorSha256),
      node("p","ABI "+(r.abi || "unavailable")+" · "+r.issuer),
      node("p","Controls and settings "+JSON.stringify(r.settings ?? {})));
    if (r.revision) meta.append(button("Show only this revision",()=>narrow({revision:r.revision})));
    const list=node("ol");
    let rank=0,last;
    group.sort((a,b)=>b.score-a.score).forEach((row,index)=>{
      const receipt=row.receipt;
      if (last!==row.score) rank=index+1;
      last=row.score;
      const entry=node("li"), details=node("details"), line=node("div");
      line.className="score-line";
      line.append(node("span","#"+rank),node("bdi",row.displayName || receipt.playerId),node("strong",String(receipt.score)));
      const date=new Date(receipt.receivedAt);
      details.append(node("summary","Receipt · "+date.toLocaleDateString()),
        node("p","Issued by "+receipt.issuer+" · "+date.toISOString()),
        node("p","Player "+receipt.playerId),node("p","Result "+receipt.resultId),
        node("p","Evidence "+receipt.evidenceSha256),node("p","Signing key "+receipt.signature.keyId));
      entry.append(line,node("small",(receipt.mode==="live"?"Live witnessed":"Replay checked")+
        " · "+(receipt.elapsedMs/1000).toFixed(2)+" s"),replayLink(receipt),details);
      list.append(entry);
    });
    panel.append(meta,list);
  }
  return panel;
}

export function mountScorebook({id,game,host,redraw,services,eligible=()=>false,storage=saveStorage,
  exportRun=()=>null,listStoredRuns=async()=>[],restartForWitness}) {
  let raw;
  try { raw=storage().getItem(slot); } catch {}
  const book=readBook(raw);
  const pacifism=id==="pacifism", solo=hasSoloBoard(id);
  let level=pacifism?21:2, liveLevel=null, finished=false, lastSeat, lastLevel, lastHumans, lastCPU;
  const boardLabel=()=>pacifism ? " · "+pacifismBoards.get(level) : game.playhouse ? " · "+levels[level] : "";
  const summary=node("summary","Players & high scores");
  const notice=node("p");
  notice.setAttribute("role","status");
  const playerList=node("section");
  const appearance=node("div");
  appearance.className="row";
  const local=node("section");
  const publicPanel=node("section"), witnessPanel=node("section");
  witnessPanel.hidden=true;
  const turn=node("div");
  turn.className="score-turn";
  turn.hidden=true;
  document.getElementById("status").after(turn);
  const help=node("p",isPoolApp(id)
    ? "Pool has no leaderboard — play freely in the backroom."
    : "Runs, replays, and scores sync automatically to Cloudflare and rank under your Launchpad profile.");
  host.append(summary,help,playerList,appearance,notice,witnessPanel,local,publicPanel);
  const board= pacifism ? picker("Pacifism leaderboard", [...pacifismBoards], level, value=>{
    level=Number(value);
    localBoard();
    resetOnline();
  }) : null;
  if (board) {
    const labelled=node("label","Leaderboard ");
    labelled.append(board);
    appearance.append(labelled);
  }
  host.hidden=false;

  function save() {
    try {
      const copy=readBook(storage().getItem(slot));
      for (const [key,values] of Object.entries(copy.best)) {
        const ours=book.best[key] ??= [null,null,null,null];
        values.forEach((s,i)=>{ if (validScore(s) && (ours[i]===null || ours[i]<s)) ours[i]=s; });
      }
      book.history=mergeHistory(book.history,copy.history);
      storage().setItem(slot,JSON.stringify(book));
      notice.textContent="Cached locally · syncing automatically to Cloudflare.";
    } catch {
      notice.textContent="Browser storage is unavailable. Changes last until you leave.";
    }
  }
  function style() {
    return {tiles:book.tiles,avatars:book.order.map(i=>book.players[i].avatar)};
  }
  function updateProfile() {
    save();
    lastSeat=null;
    localBoard();
    profiles();
    redraw();
    resetOnline();
  }
  let realProfile=null;
  if (services?.online && !isPoolApp(id)) {
    fetch("/try/player/profile",{
      headers:{Accept:"application/vnd.launchpad.badge+json"},
      credentials:"same-origin",
      cache:"no-store",
    }).then(r=>r.ok?r.json():null).then(badge=>{
      if (badge?.id) {
        realProfile=badge;
        const idx=book.order[0];
        if (typeof badge.name==="string" && badge.name.trim()) {
          book.players[idx]={...book.players[idx],name:cleanName(badge.name.trim())||badge.name.trim()};
        }
        profiles();
        localBoard();
      }
    }).catch(()=>{});
  }
  function profiles() {
    playerList.replaceChildren();
    if (isPoolApp(id)) return;
    if (realProfile?.id) {
      const card=node("div");
      card.className="row";
      const label=node("strong",realProfile.name || "Launchpad account");
      const tail=node("small"," · "+String(realProfile.id).slice(0,10)+"…"+String(realProfile.id).slice(-6));
      card.append(label,tail);
      playerList.append(card);
    }
    if (!solo && !pacifism) {
      for (let seat=0;seat<4;seat++) {
        const person=book.order[seat];
        const row=node("div");
        row.className="row";
        const seatLabel=seat===0 && realProfile?.name ? realProfile.name : "Seat "+(seat+1);
        const select=picker("Seat "+(seat+1)+" player",book.players.map((_,i)=>[i,i===0 && realProfile?.name ? realProfile.name : "Seat "+(i+1)]),person,value=>{
          assignSeat(book,seat,Number(value));
          updateProfile();
        });
        select.disabled=finished;
        row.append(node("strong","P"+(seat+1)+" · "+seatLabel),select);
        playerList.append(row);
      }
    }
  }
  if (game.playhouse) appearance.append(node("span","Shared tile set"),
    picker("Tile set",tiles.map(t=>[t,t]),book.tiles,value=>{
      book.tiles=value;
      updateProfile();
    }));
  function historyPanel() {
    const index=book.order[0];
    const panel=node("details"), list=node("div");
    const toggle=picker("Personal score history",[["recent","Recent attempts"],["top","Top 5"]],"recent",render);
    function render() {
      const top=toggle.value==="top";
      const rows=scoreHistory(book.history,id,index,top);
      list.replaceChildren();
      const dates=new Intl.DateTimeFormat(undefined,{dateStyle:"short",timeStyle:"short"});
      for (const row of rows) {
        const line=node("div");
        line.className="row";
        line.append(node("strong",String(row.score)),node("small",dates.format(row.at)));
        if (row.practice) line.append(node("small","Practice"));
        list.append(line);
      }
      if (!rows.length) list.append(node("p",top?"No standard finishes yet.":"Finish a game to start your history."));
    }
    panel.append(node("summary","My scores · "+book.players[index].name),toggle,list);
    panel.addEventListener("toggle",()=>{ if (panel.open) render(); });
    return panel;
  }
  function localBoard() {
    const rows=standings(book,id,level);
    const title="High scores"+boardLabel();
    local.replaceChildren(node("h3",title),rows.length?ranking(rows):node("p","Complete a game to save a score."));
    if (["morris-mill","crown-crossing","tide-lines"].includes(id)) {
      local.append(node("p","Win 2 · Draw 1 · Loss 0"));
    }
    if (solo) {
      const practice=book.best[boardKey(id+"-practice",2)]?.[book.order[0]];
      if (validScore(practice)) local.append(node("p","Practice best · "+practice+" · Private"));
      local.append(historyPanel());
    }
    const mine=rows.find(r=>r.i===book.order[0]);
    summary.textContent=(pacifism?"Pacifism leaderboards":"Players & high scores")+(mine ? " · P1 best "+mine.score : "");
  }

  let generation=0, refreshTimer;
  function discussionLinks(tools) {
    const links=services.discussions();
    if (verified && services.online) links.push({label:"Public replay library",href:"/try/player/replays/"});
    for (const {label,href} of links) {
      const link=node("a",label);
      link.href=href;
      tools.append(link);
    }
  }
  // Refresh only after the player opens standings. Background reads must
  // never repeat a POST or replace a control while the player is using it.
  function scheduleRefresh(token,friends) {
    clearTimeout(refreshTimer);
    refreshTimer=setTimeout(()=>{
      if (token!==generation || !host.isConnected || !services.online) return;
      if (document.hidden || !host.open || publicPanel.contains(document.activeElement)) {
        scheduleRefresh(token,friends);
        return;
      }
      void load(friends,undefined,true);
    },30000);
  }
  const verified=solo || pacifism;
  let selectedFilters={};
  function provenanceLabel(raw) {
    if (raw==="audited") return "Live verified";
    if (raw==="verified") return "Replay verified";
    if (raw==="self_reported" || raw==="self-reported") return "Self-reported";
    if (raw==="step_assisted" || raw==="step-assisted") return "Step-assisted";
    if (raw==="offline") return "Offline";
    return "Ranked";
  }
  function renderTierRows(container, label, tierRows) {
    if (!tierRows.length) return;
    container.append(node("h4",label));
    const list=node("ol");
    for (const [idx,row] of tierRows.entries()) {
      const entry=node("li");
      const name=node("bdi",row.displayName || row.name || "Player");
      if (row.playerId) name.title=row.playerId;
      const badge=node("small"," · "+provenanceLabel(row.trust));
      entry.append(node("span","#"+(row.rank ?? idx+1)),name,node("strong",String(row.score)),badge);
      if (row.runId || row.receipt?.runId) entry.append(" ",replayLink({runId:row.runId || row.receipt.runId}));
      list.append(entry);
    }
    container.append(list);
  }
  async function loadVerified(friends=false, published, offset=0, accumulated=[]) {
    if (isPoolApp(id)) {
      publicPanel.replaceChildren(node("p","Pool has no leaderboard — play freely in the backroom."));
      return;
    }
    const token=++generation;
    clearTimeout(refreshTimer);
    const controls=node("div"), standings=node("div");
    controls.className="row";
    controls.append(button("Refresh",()=>loadVerified(friends,undefined,0,[])));
    discussionLinks(controls);
    standings.className="verified-scores";
    standings.setAttribute("aria-live","polite");
    standings.append(node("p","Checking Cloudflare standings…"));
    const apply=filters=>{ selectedFilters=filters; return loadVerified(friends,undefined,0,[]); };
    publicPanel.replaceChildren(node("h3","Leaderboard · "+game.name),controls,
      releaseFilters(selectedFilters,apply),standings);
    if (published) {
      const confirmation=node("p","Replay verified · "+published.score+" · ");
      confirmation.append(replayLink(published));
      publicPanel.prepend(confirmation);
    }
    try {
      const activeTrust=selectedFilters.trust || "all";
      const data=await services.verifiedStandings(friends,{...selectedFilters,trust:activeTrust,aroundViewer:true,offset});
      if (generation!==token) return;
      const {
        rows=[],selfReportedRows=[],stepAssistedRows=[],offlineRows=[],
        totalPlayers,viewerRank,viewerWindow=[],hasMore=false,viewer,supported,hidden=0,
      }=data;
      standings.replaceChildren();
      if (viewerRank) {
        const total=Number.isSafeInteger(viewerRank.totalPlayers) ? viewerRank.totalPlayers : (totalPlayers ?? viewerRank.rank);
        const banner=node("p","Your rank: #"+viewerRank.rank.toLocaleString()+" of "+total.toLocaleString()+
          (Number.isFinite(viewerRank.score)?" · Score "+viewerRank.score.toLocaleString():"")+
          (viewerRank.trust?" · "+provenanceLabel(viewerRank.trust):""));
        banner.className="viewer-rank-banner";
        banner.setAttribute("role","status");
        standings.append(banner);
      } else if (Number.isSafeInteger(totalPlayers) && totalPlayers>0) {
        standings.append(node("p",totalPlayers.toLocaleString()+" ranked players on Cloudflare."));
      }
      if (viewer) {
        controls.append(button(friends?"Everyone":"Following",()=>loadVerified(!friends,undefined,0,[])));
      } else {
        const sign=node("a","Sign in to sync your rank");
        sign.href="/try/store/?signin=1";
        controls.append(sign);
      }
      const visible=pacifism ? rows.filter(({receipt:r})=>
        r && pacifismLevel({initial:r.settings,mode:r.gameMode})===level) : rows;
      const merged=[...accumulated,...visible];
      if (!supported && !selfReportedRows.length && !stepAssistedRows.length && !offlineRows.length) {
        standings.append(node("p","Receipt verification unavailable on this host."));
      }
      if (hidden) standings.append(node("p",hidden+" hidden · Missing or invalid evidence."));
      if (merged.length) {
        standings.append(checkedScores(merged,change=>apply({...selectedFilters,...change})));
      }
      if (activeTrust==="all") {
        renderTierRows(standings,"Self-reported scores",selfReportedRows);
        renderTierRows(standings,"Step-assisted scores",stepAssistedRows);
        renderTierRows(standings,"Offline scores",offlineRows);
      }
      if (viewerWindow.length) {
        const seen=new Set([
          ...merged.map(r=>r.runId||r.receipt?.runId),
          ...selfReportedRows.map(r=>r.runId),
          ...stepAssistedRows.map(r=>r.runId),
          ...offlineRows.map(r=>r.runId),
        ].filter(Boolean));
        const nearby=viewerWindow.filter(r=>!r.runId || !seen.has(r.runId));
        if (nearby.length) renderTierRows(standings,"Around your rank",nearby);
      }
      const totalShown=merged.length+selfReportedRows.length+stepAssistedRows.length+offlineRows.length;
      if (!totalShown && !viewerRank) {
        standings.append(node("p","No scores"+boardLabel()+" yet. Play a round to get ranked automatically."));
      }
      if (hasMore) {
        const nextOffset=(Number.isSafeInteger(data.offset)?data.offset:offset)+(rows.length || 50);
        standings.append(button("Load more",()=>loadVerified(friends,undefined,nextOffset,merged)));
      }
    } catch {
      if (generation===token) standings.replaceChildren(node("p","Cloudflare standings unavailable right now. Cached scores are shown above."));
    }
  }

  let stopWitness, starting=false;
  async function startWitness(viewer,token) {
    if (starting || stopWitness || !services.online || token!==generation) return;
    starting=true;
    function report(text,receipt,done) {
      witnessPanel.hidden=false;
      const status=node("p",text+(receipt?" · "+receipt.score+" · ":""));
      status.setAttribute("role","status");
      if (done) stopWitness=null;
      if (receipt) status.append(replayLink(receipt));
      witnessPanel.replaceChildren(status);
      if (!done) witnessPanel.append(button("Stop sharing",()=>stopWitness?.()));
    }
    try {
      const session=await restartForWitness();
      if (!session || !services.online) throw Error();
      stopWitness=services.witness(session,viewer,report);
    } catch {
      report("Could not start live sharing. Play locally or review a finished replay.",null,true);
    } finally {
      starting=false;
    }
  }

  function publication(editor,viewer,token) {
    const message=node("div"), selection=node("div"), replicate=node("input");
    selection.className="row";
    replicate.type="checkbox";
    const consent=node("label","Allow other servers to keep permanent public copies");
    consent.prepend(replicate);
    const tools=node("div");
    tools.className="row";
    tools.append(button("Review current run",()=>review(exportRun)),button("Saved runs",saved));
    editor.append(tools,selection,consent,message);
    if (restartForWitness) {
      const live=node("details");
      live.append(node("summary","Share a live run"),
        node("p","Start over and send one public game to this site as you play. Anyone can copy your player ID, game and build, timestamp, seed, settings, game controls, timing and state hashes."),
        node("p","Posting starts immediately under "+viewer+". Stopping can leave earlier frames public. A gap in play or connection may limit the result to a replay check."),
        button("Start over & share live",()=>startWitness(viewer,token)));
      editor.append(live);
    }
    let revision=0;
    const active=n=>token===generation && n===revision && services.online;
    replicate.onchange=()=>{
      revision++;
      message.replaceChildren(node("p","Review the run again to confirm the change."));
    };
    async function saved() {
      const n=++revision;
      selection.replaceChildren();
      message.replaceChildren(node("p","Reading cached replays…"));
      try {
        const runs=await listStoredRuns();
        if (!active(n)) return;
        const eligible=runs.filter(r=>r.header?.appId===id && r.summary?.lifecycle==="ended" &&
          ["local",viewer].includes(r.header.participants?.[0]?.playerId));
        message.replaceChildren();
        if (!eligible.length) {
          message.append(node("p","No completed replays cached for this player."));
          return;
        }
        const list=picker("Saved replay",eligible.map((r,i)=>[i,
          new Date(r.header.startedAt).toLocaleString()+(r.header.offline?" · Offline":"")]),0,()=>{
            revision++;
            message.replaceChildren();
          });
        selection.append(list,button("Inspect cached run",()=>review(()=>eligible[Number(list.value)])));
      } catch {
        if (active(n)) message.replaceChildren(node("p","Cached replays unavailable."));
      }
    }
    async function review(source) {
      const n=++revision;
      message.replaceChildren(node("p","Preparing summary…"));
      try {
        const draft=await services.review(source(),viewer,replicate.checked);
        if (!active(n)) return;
        const {header,frames}=JSON.parse(draft.json);
        const details=node("details");
        details.append(node("summary","View exact run data"),node("pre",draft.json));
        message.replaceChildren(node("h4","Synced run summary · "+header.appId),
          node("p",new Date(header.startedAt).toLocaleString()+" · "+frames.length+" frames · Build "+header.buildSha256.slice(0,10)),
          node("p","Runs sync and verify automatically on Cloudflare under your Launchpad profile."),details,button("Close",()=>{
            revision++;
            message.replaceChildren();
          }));
      } catch (error) {
        if (active(n)) message.replaceChildren(node("p",error.message));
      }
    }
  }

  function resetOnline() {
    generation++;
    clearTimeout(refreshTimer);
    publicPanel.replaceChildren();
    if (isPoolApp(id)) {
      publicPanel.append(node("p","Pool has no leaderboard — play freely in the backroom."));
      return;
    }
    if (!services?.online) {
      if (verified) publicPanel.append(node("p","Cloudflare standings unavailable offline. Cached scores stay available and queued runs sync when online."));
      return;
    }
    const tools=node("div");
    tools.className="row";
    tools.append(button("Public standings",()=>verified ? loadVerified() : load(false)));
    discussionLinks(tools);
    publicPanel.replaceChildren(tools,node("p","Completed runs upload and rank automatically on Cloudflare under your Launchpad profile."));
  }

  async function load(friends,action,background=false) {
    const token=++generation;
    const player=book.players[book.order[0]];
    const status=node("p","Loading standings…");
    status.setAttribute("role","status");
    clearTimeout(refreshTimer);
    if (!background) publicPanel.replaceChildren(status);
    try {
      const result=await services.standings(level,friends,action);
      if (token!==generation) return;
      if (background && (!host.open || document.hidden || publicPanel.contains(document.activeElement))) {
        scheduleRefresh(token,friends);
        return;
      }
      const {viewer,following,profile,best,rows}=result;
      const tools=node("div");
      tools.className="row";
      if (verified) tools.append(button("Verified standings",()=>loadVerified(friends)));
      tools.append(button("Refresh",()=>load(friends)));
      if (viewer) tools.append(button(friends?"Everyone":"Following",()=>load(!friends)));
      discussionLinks(tools);
      const follow=row=>{
        if (row.id===viewer) return node("span","You");
        const active=following.some(other=>other.id===row.id);
        const control=button(active?"Unfollow":"Follow",()=>load(friends,{action:"follow",id:row.id,follow:!active}));
        control.setAttribute("aria-label",control.textContent+" "+row.name+accountSuffix(row.id));
        return control;
      };
      const scope=friends?"Following + you":"Public top 100";
      publicPanel.replaceChildren(node("h3",(verified?"Legacy · ":"")+scope+(pacifism ? boardLabel() : " · "+game.name+boardLabel())),
        node("p","Self-reported scores. Ties share rank. Following lists are private."),tools);
      if (!viewer) {
        const sign=node("a","Sign in to sync your rank");
        sign.href="/try/store/?signin=1";
        tools.append(sign);
      } else {
        const info=node("p",profile ? "Signed in as "+(realProfile?.name || profile.name)+" · Best "+(best??"—") : "Runs sync automatically under your Launchpad profile.");
        const profileTools=node("div");
        profileTools.className="row";
        if (profile) profileTools.append(button("Withdraw profile",()=>{
          if (confirm("Remove your public profile, scores across all games, followers and following list?")) load(false,{action:"withdraw"});
        }));
        publicPanel.append(info,profileTools);
        if (following.length) {
          const people=node("details");
          people.append(node("summary","Following ("+following.length+")"));
          for (const person of following) {
            const entry=node("div");
            entry.className="row";
            entry.append(face(person.avatar),node("bdi",person.name),node("small",accountSuffix(person.id)),follow(person));
            people.append(entry);
          }
          publicPanel.append(people);
        }
      }
      publicPanel.append(rows.length?ranking(rows,viewer?follow:null):node("p","No scores on this board yet."));
      scheduleRefresh(token,friends);
    } catch (error) {
      if (token!==generation) return;
      if (background && services.online) {
        scheduleRefresh(token,friends);
        return;
      }
      resetOnline();
      status.textContent=error.message;
      publicPanel.prepend(status);
    }
  }

  // Seeing an already-complete saved board on first paint is not a new attempt.
  let played=false;
  function sync(records) {
    const nextLevel=levelOf(id,records);
    const result=records.app_result;
    const end=solo ? soloFinished(id,records) : pacifism ? nextLevel!==null && records.phase==="lost" && result?.outcome==="game_over" :
      Boolean(result?.outcome && result.outcome!=="in_progress");
    if (solo && !end && result?.app_id===id && result.outcome==="in_progress") played=true;
    const endChanged=end!==finished;
    if (endChanged || nextLevel!==liveLevel) {
      const modeChanged=nextLevel!==liveLevel;
      liveLevel=nextLevel;
      if (nextLevel!==null && (modeChanged || end)) {
        level=nextLevel;
        if (board) board.value=String(level);
      }
      finished=end;
      const practice=solo && finished && !eligible();
      const points=solo && finished ? soloPoints(id,records) : null;
      const attempt=played && points!==null;
      if (attempt) book.history=mergeHistory(book.history,[{
        id,player:book.order[0],score:points,practice,at:Date.now(),
      }]);
      if (finished) played=false;
      let changed=false;
      if (practice && attempt) {
        const best=book.best[boardKey(id+"-practice",2)] ??= [null,null,null,null];
        const index=book.order[0];
        if (best[index]===null || points>best[index]) {
          best[index]=points;
          changed=true;
        }
      } else if (finished && !practice && (!solo || attempt)) changed=recordBest(book,id,records);
      if (changed || attempt) save();
      localBoard();
      for (const form of playerList.children) form.querySelector("select").disabled=finished;
      resetOnline();
      if (solo && !finished) notice.textContent="";
      if (finished) {
        const scores=finalScores(id,records);
        if (solo && !scores.length) notice.textContent="This result is outside the leaderboard rules.";
        else if (practice) notice.textContent="Practice · "+points+" · Assisted and restored runs are tagged on the leaderboard automatically.";
        else notice.textContent=(changed?"New personal best. ":"")+scores.map((s,i)=>"P"+(i+1)+" · "+s).join("   ")+(changed?" "+notice.textContent:"");
      }
    }
    if (game.playhouse && (records.seat!==lastSeat || records.cpu!==lastCPU || level!==lastLevel || records.humans!==lastHumans || endChanged)) {
      lastSeat=records.seat;
      lastLevel=level;
      lastHumans=records.humans;
      lastCPU=records.cpu;
      const user=book.players[book.order[lastSeat-1]] || book.players[book.order[0]];
      const text=finished?"Finished · "+finalScores(id,records).map((s,i)=>"P"+(i+1)+" "+s).join(" · ") :
        (lastCPU?"CPU "+lastSeat+" thinking…":"P"+lastSeat+" · "+user.name);
      turn.replaceChildren(face(user.avatar),node("bdi",text),node("span",levels[level]));
      turn.hidden=false;
    }
  }
  profiles();
  localBoard();
  resetOnline();
  // Checkpoints refer to local slots, never names or public account IDs.
  return {
    style,sync,
    openStandings() {
      if (!services?.online) return false;
      host.open=true;
      if (verified) void loadVerified();
      else void load(false);
      publicPanel.scrollIntoView({block:"start"});
      return true;
    },
    seats:()=>[...book.order],
    restoreSeats(order) {
      if (!Array.isArray(order) || order.length!==4 || new Set(order).size!==4 ||
          !order.every(i=>Number.isInteger(i) && i>=0 && i<4)) return;
      played=false;
      book.order=order.slice();
      finished=false;
      liveLevel=null;
      lastSeat=null;
      profiles();
      localBoard();
      resetOnline();
    },
  };
}
