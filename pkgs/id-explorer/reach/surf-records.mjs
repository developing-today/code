// Automatic Cloudflare sync for Wake Rush runs, with localStorage cache and
// offline retry queue. Replays verify server-side with separate trust tiers.
import {fetchWakeProof} from "./wake-proof.mjs";
const key = "aurora.wake.records.v1";
const queueKey = "aurora.wake.queue.v1";
const inputs = { touch: "Touch", pointer: "Mouse / pen", keyboard: "Keyboard",
  gamepad: "Controller", mixed: "Mixed input", unknown: "Unspecified" };
const levels = ["Calm", "Arcade", "Storm"];
const goals = ["Full run", "Bay 1", "Bay 2", "Bay 3"];
const integer = (n,min,max) => Number.isSafeInteger(n) && n >= min && n <= max;
function valid(r) {
  return r && integer(r.level,0,2) && integer(r.stage,0,3) && integer(r.lap,0,99999) &&
    integer(r.score,0,999999999) && integer(r.frames,1,3240*(r.stage ? 1 : 3*(r.lap+1))) &&
    typeof r.id === "string" && r.id.length <= 120 && integer(r.posted,1,8640000000000000) &&
    typeof r.control === "string" && Object.hasOwn(inputs,r.control) &&
    typeof r.practice === "boolean" && typeof r.finished === "boolean";
}
export function resultsFor(event, posted = Date.now()) {
  if (!event || !["upgrade","won","lost"].includes(event.status) || !integer(event.stage,1,3) ||
    (event.status === "won" && event.stage !== 3) || (event.status === "upgrade" && event.stage === 3) ||
    typeof event.runId !== "string" || event.runId.length > 80 || !event.runId ||
    !integer(event.attempt,1,1000000000)) return [];
  const {level,lap,stage,control,status,runId,attempt} = event;
  const base = {level,lap,control,posted,practice:event.practice !== false,finished:status !== "lost"};
  const id = [runId,attempt,lap,stage].join("/");
  const rows = [{...base,id,stage,score:event.stageScore,frames:event.stageFrames}];
  if (status !== "upgrade") rows.unshift({...base,id:id+"/run",stage:0,score:event.score,frames:event.runFrames});
  return rows.filter(valid);
}
export function ranked(rows, {level,stage,lap,control,sort}) {
  const filtered = rows.filter(r => r.level === level && r.stage === stage && r.lap === lap &&
    (control === "all" || control === r.control));
  if (sort === "recent") return filtered.sort((a,b) => b.posted-a.posted);
  return filtered.filter(r => !r.practice && r.finished).sort(sort === "fast"
    ? (a,b) => a.frames-b.frames || b.score-a.score : (a,b) => b.score-a.score || a.frames-b.frames);
}
export function remember(old, fresh) {
  const seen = new Set(), keep = new Set(), best = new Map(), fast = new Map();
  // Preserve the two independent personal records per input class even
  // after newer attempts push them out of the recent history.
  const rows = [...old,...fresh].filter(r => valid(r) && !seen.has(r.id) && seen.add(r.id))
    .sort((a,b) => b.posted-a.posted);
  for (const row of rows) {
    if (row.practice || !row.finished) continue;
    const k = [row.level,row.stage,row.lap,row.control].join("/");
    const high = best.get(k), quick = fast.get(k);
    if (!high || row.score > high.score || (row.score === high.score && row.frames < high.frames)) best.set(k,row);
    if (!quick || row.frames < quick.frames || (row.frames === quick.frames && row.score > quick.score)) fast.set(k,row);
  }
  for (const row of [...best.values(),...fast.values()]) keep.add(row);
  return rows.filter((r,i) => i < 250 || keep.has(r)).slice(0,1500);
}
function store() {
  return globalThis.idSaveStorage ?? localStorage;
}
function historyRows() {
  const raw = store().getItem(key);
  if (!raw) return [];
  const rows = JSON.parse(raw);
  if (!Array.isArray(rows) || rows.length > 1500 || !rows.every(valid)) throw Error("Unreadable score history.");
  return rows;
}
function readQueue() {
  try {
    const raw = store().getItem(queueKey);
    if (!raw) return [];
    const items = JSON.parse(raw);
    if (!Array.isArray(items)) return [];
    return items.filter(item => item && valid(item.row) && item.row.lap < 1000).slice(-32);
  } catch { return []; }
}
function writeQueue(items) {
  const trimmed = items.slice(-32);
  if (!trimmed.length) {
    try { store().removeItem(queueKey); } catch {}
    return;
  }
  try {
    store().setItem(queueKey,JSON.stringify(trimmed));
  } catch {
    // If embedded replays blow storage quota, keep the score entries queued so scores still sync.
    try {
      store().setItem(queueKey,JSON.stringify(trimmed.map(({row})=>({row,replay:null}))));
    } catch {}
  }
}
function replayMatchesRow(replay, row) {
  return !!(replay && typeof replay === "object" && replay.level === row.level &&
    Array.isArray(replay.bays) && replay.bays.length === row.lap * 3 + (row.stage || 3));
}
function node(tag, text) {
  const el = document.createElement(tag);
  if (text !== undefined) el.textContent = text;
  return el;
}
function button(label, action) {
  const el = node("button",label);
  el.type = "button";
  el.onclick = action;
  return el;
}
function time(frames) {
  const ms = Math.round(frames*1000/60);
  return Math.floor(ms/60000)+":"+String(Math.floor(ms/1000)%60).padStart(2,"0")+"."+String(ms%1000).padStart(3,"0");
}
export function publicResult(row) {
  if (!valid(row) || !row.finished || row.practice || row.lap >= 1000) throw Error("Only completed standard runs can be ranked.");
  return {action:"result", score:row.score, frames:row.frames, control:row.control};
}
export function requireWakeBoard(data,checked) {
  if(data?.selfReported !== !checked || !Array.isArray(data.rows) ||
    (checked && data.rows.some(r=>r?.trust!=="verified" || !r.artifactId || r.artifactId!==r.receipt?.resultId || r.id!==r.receipt?.playerId)))
    throw Error("Unexpected score provenance.");
  return data;
}
async function wakeRequest(b, message, signal, checked=false) {
  if (document.body.dataset.league !== "1") throw Error("Cloudflare standings unavailable in offline edition.");
  const params = new URLSearchParams({game:"wake-rush",difficulty:b.level,stage:b.stage,
    lap:b.lap,control:b.control,sort:b.sort});
  if (checked) params.set("trust","verified");
  const response = await fetch("/try/league/api?"+params,{
    credentials:"same-origin",cache:"no-store",redirect:"error",signal,
    ...(message ? {method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify(message)} : {}),
  });
  let data;
  try { data = await response.json(); } catch { data = {}; }
  if (!response.ok) {
    const error = Error(data.error || "Cloudflare standings temporarily unavailable.");
    error.status = response.status;
    throw error;
  }
  return data;
}
async function fetchBadgeName(signal) {
  try {
    const response = await fetch("/try/player/profile",{
      credentials:"same-origin",cache:"no-store",redirect:"error",signal,
      headers:{accept:"application/vnd.launchpad.badge+json"},
    });
    if (!response.ok) return "";
    const data = await response.json();
    const raw = typeof data?.name === "string" ? data.name.trim() : "";
    return raw ? [...raw].slice(0,24).join("") : "";
  } catch { return ""; }
}
async function fetchGlobalRank(signal) {
  try {
    const response = await fetch("/try/league/api?scope=wake-rush&trust=all&cohort=all&aroundViewer=1",{
      credentials:"same-origin",cache:"no-store",redirect:"error",signal,
    });
    if (!response.ok) return null;
    const data = await response.json();
    const total = data?.viewerRank?.totalPlayers ?? data?.totalPlayers;
    if (!Number.isSafeInteger(total) || total < 0) return null;
    const rank = data?.viewerRank?.rank;
    if (Number.isSafeInteger(rank) && rank >= 1) return { rank, totalPlayers: total };
    if (total > 0) return { rank: null, totalPlayers: total };
    return null;
  } catch { return null; }
}
export function installWakeRecords() {
  const dialog = node("dialog");
  dialog.id = "wakeScores";
  dialog.setAttribute("aria-label","Wake Rush scores");
  document.body.append(dialog);
  let unavailable = false, revision = 0, lifetime, flushing = false, rerun = false;
  let lastSync = {
    state: document.body.dataset.league === "1" ? "synced" : "local-cache",
    pending: 0,
    label: document.body.dataset.league === "1" ? "Synced to Cloudflare" : "Cached locally (offline edition)",
  };
  let activeSyncBanner = null, refreshOpen = null;
  function updateSyncBanner(detail) {
    if (!activeSyncBanner) return;
    activeSyncBanner.dataset.state = detail.state || "";
    activeSyncBanner.textContent = detail.label || "";
  }
  function emitSync(state, pending, label) {
    lastSync = { state, pending, label };
    window.dispatchEvent(new CustomEvent("id-sync-state",{detail:lastSync}));
  }
  window.addEventListener("id-sync-state", ({detail}) => {
    if (detail && typeof detail === "object") {
      lastSync = { state: detail.state || lastSync.state, pending: detail.pending ?? lastSync.pending, label: detail.label || "" };
      updateSyncBanner(lastSync);
    }
  });
  let memoryQueue = readQueue();
  function queueEntries(entries) {
    const byId = new Map(memoryQueue.map(item => [item.row.id, item]));
    for (const item of entries) {
      const prev = byId.get(item.row.id);
      if (prev?.replay && !item.replay) continue;
      byId.set(item.row.id, item);
    }
    memoryQueue = [...byId.values()].slice(-32);
    writeQueue(memoryQueue);
  }
  async function flushQueue() {
    if (document.body.dataset.league !== "1") return;
    if (flushing) { rerun = true; return; }
    if (!memoryQueue.length) memoryQueue = readQueue();
    if (!memoryQueue.length) return;
    if (typeof navigator !== "undefined" && navigator.onLine === false) {
      const n = memoryQueue.length;
      emitSync("offline", n, "Offline · "+n+" run"+(n===1?"":"s")+" queued");
      return;
    }
    flushing = true;
    try {
      let syncedAny = false;
      do {
        rerun = false;
        const pending = [...memoryQueue];
        if (!pending.length) break;
        emitSync("uploading", pending.length, "Syncing Wake run…");
        const first = pending[0];
        const firstBoard = { level: first.row.level, stage: first.row.stage, lap: first.row.lap,
          control: first.row.control, sort: "recent" };
        let boardState;
        try {
          boardState = await wakeRequest(firstBoard, null, undefined, !!first.replay);
        } catch {
          if (first.replay) {
            try { boardState = await wakeRequest(firstBoard, null, undefined, false); } catch (err) {
              const n = memoryQueue.length;
              emitSync(typeof navigator !== "undefined" && navigator.onLine === false ? "offline" : "queued",
                n, "Queued · "+n+" run"+(n===1?"":"s")+" waiting to sync");
              return;
            }
          } else {
            const n = memoryQueue.length;
            emitSync(typeof navigator !== "undefined" && navigator.onLine === false ? "offline" : "queued",
              n, "Queued · "+n+" run"+(n===1?"":"s")+" waiting to sync");
            return;
          }
        }
        if (!boardState?.viewer) {
          const n = memoryQueue.length;
          emitSync("local-cache", n, "Cached locally (sign in to sync)");
          return;
        }
        const ensureProfile = async (board) => {
          const badgeName = await fetchBadgeName();
          const profileMsg = badgeName ? { action: "profile", name: badgeName } : { action: "profile" };
          try {
            await wakeRequest(board, profileMsg, undefined, false);
          } catch (error) {
            if (error.status === 400 && badgeName) {
              await wakeRequest(board, { action: "profile" }, undefined, false);
            } else {
              throw error;
            }
          }
        };
        let hasProfile = !!boardState.profile;
        let profileRetried = false;
        let profileRecoveryFailed = false;
        if (!hasProfile) {
          try {
            await ensureProfile(firstBoard);
            hasProfile = true;
          } catch (error) {
            const n = memoryQueue.length;
            if (error.status === 401) {
              emitSync("local-cache", n, "Cached locally (sign in to sync)");
              return;
            }
            emitSync("queued", n, "Queued · "+n+" run"+(n===1?"":"s")+" waiting to sync");
            return;
          }
        }
        const remaining = [];
        let signedOut = false;
        let rejectedCount = 0;
        let rejectLabel = "";
        const rejectRun = (message) => {
          rejectedCount++;
          rejectLabel = message || "Run couldn't be ranked · cached locally";
        };
        for (const item of pending) {
          if (signedOut) { remaining.push(item); continue; }
          const b = { level: item.row.level, stage: item.row.stage, lap: item.row.lap,
            control: item.row.control, sort: "recent" };
          let uploaded = false;
          const recoverProfile = async (board) => {
            profileRetried = true;
            try {
              // Omit name so recovery never overwrites a player's existing custom League name.
              await wakeRequest(board, { action: "profile" }, undefined, false);
              hasProfile = true;
              return { ok: true };
            } catch (profErr) {
              if (profErr.status === 401) { signedOut = true; remaining.push(item); return { ok: false, done: true }; }
              if ([400, 403, 422].includes(profErr.status)) {
                rejectRun("Run couldn't be ranked · cached locally");
                return { ok: false, done: true };
              }
              profileRecoveryFailed = true;
              remaining.push(item);
              return { ok: false, done: true };
            }
          };
          if (item.replay) {
            const postReplay = () => wakeRequest(b, { action: "replay", file: item.replay, control: item.row.control, consent: true }, undefined, true);
            try {
              await postReplay();
              uploaded = true;
              syncedAny = true;
            } catch (error) {
              if (error.status === 401) { signedOut = true; remaining.push(item); continue; }
              if (error.status === 403) { rejectRun("Run couldn't be ranked · cached locally"); continue; }
              if (error.status === 409) {
                if (!/storage limit/i.test(error?.message || "")) {
                  if (!profileRetried) {
                    const rec = await recoverProfile(b);
                    if (!rec.ok) continue;
                    try {
                      await postReplay();
                      uploaded = true;
                      syncedAny = true;
                    } catch (retryErr) {
                      if (retryErr.status === 401) { signedOut = true; remaining.push(item); continue; }
                      if (retryErr.status === 403) { rejectRun("Run couldn't be ranked · cached locally"); continue; }
                      if (![400, 404, 409, 413, 422, 503].includes(retryErr.status)) { remaining.push(item); continue; }
                    }
                  } else if (profileRecoveryFailed) {
                    remaining.push(item);
                    continue;
                  }
                }
                // Replay storage-limit 409 (or post-recovery 409) falls through to postResult so the score still ranks.
              } else if (![400, 404, 413, 422, 503].includes(error.status)) {
                remaining.push(item);
                continue;
              }
            }
          }
          if (!uploaded) {
            let payload;
            try {
              payload = publicResult(item.row);
            } catch {
              rejectRun("Run couldn't be ranked · cached locally");
              continue;
            }
            const postResult = () => wakeRequest(b, payload, undefined, false);
            try {
              await postResult();
              uploaded = true;
              syncedAny = true;
            } catch (error) {
              if (error.status === 401) { signedOut = true; remaining.push(item); continue; }
              if ([400, 403, 422].includes(error.status)) {
                rejectRun("Run couldn't be ranked · cached locally");
                continue;
              }
              if (error.status === 409) {
                if (!profileRetried) {
                  const rec = await recoverProfile(b);
                  if (!rec.ok) continue;
                  try {
                    await postResult();
                    uploaded = true;
                    syncedAny = true;
                  } catch (retryErr) {
                    if (retryErr.status === 401) { signedOut = true; remaining.push(item); continue; }
                    if ([400, 403, 409, 422].includes(retryErr.status)) {
                      rejectRun("Run couldn't be ranked · cached locally");
                      continue;
                    }
                    remaining.push(item);
                    continue;
                  }
                } else if (profileRecoveryFailed) {
                  remaining.push(item);
                  continue;
                } else {
                  rejectRun("Run couldn't be ranked · cached locally");
                  continue;
                }
              } else {
                remaining.push(item);
              }
            }
          }
        }
        // Merge any entries that arrived during the network round-trip, preserving newly attached replays.
        const pendingById = new Map(pending.map(item => [item.row.id, item]));
        const late = memoryQueue.filter(item => {
          const prev = pendingById.get(item.row.id);
          if (!prev) return true;
          return !prev.replay && Boolean(item.replay);
        });
        const lateIds = new Set(late.map(item => item.row.id));
        memoryQueue = [...remaining.filter(item => !lateIds.has(item.row.id)), ...late].slice(-32);
        writeQueue(memoryQueue);
        if (signedOut) {
          emitSync("local-cache", memoryQueue.length, "Cached locally (sign in to sync)");
          return;
        }
        if (!memoryQueue.length) {
          if (rejectedCount > 0 && !syncedAny) {
            emitSync("local-cache", 0, rejectLabel || "Run couldn't be ranked · cached locally");
          } else if (rejectedCount > 0) {
            emitSync("synced", 0, "Synced · "+rejectedCount+" run"+(rejectedCount===1?"":"s")+" couldn't be ranked");
          } else {
            emitSync("synced", 0, "Synced to Cloudflare");
          }
        } else {
          const n = memoryQueue.length;
          emitSync(typeof navigator !== "undefined" && navigator.onLine === false ? "offline" : "queued",
            n, "Queued · "+n+" run"+(n===1?"":"s")+" waiting to sync");
          if (remaining.length > 0) break;
          rerun = true;
        }
      } while (rerun);
      if (syncedAny && dialog.open && refreshOpen) refreshOpen();
    } finally {
      flushing = false;
    }
  }
  dialog.onclose = () => { revision++; lifetime?.abort(); activeSyncBanner = null; refreshOpen = null; };
  window.addEventListener("online", () => {
    if (document.body.dataset.league === "1") void flushQueue();
  });
  window.addEventListener("wake-result", ({detail}) => {
    const fresh = resultsFor(detail);
    if (!fresh.length) return;
    try {
      const rows = remember(historyRows(),fresh);
      store().setItem(key,JSON.stringify(rows));
      unavailable = false;
    } catch { unavailable = true; }
    const completed = fresh.filter(r => r.finished && !r.practice && r.lap < 1000);
    if (!completed.length) return;
    if (document.body.dataset.league !== "1") {
      emitSync("local-cache", 0, "Cached locally (offline edition)");
      return;
    }
    const replay = detail?.replay || null;
    queueEntries(completed.map(row => ({ row, replay: replayMatchesRow(replay, row) ? replay : null })));
    void flushQueue();
  });
  window.addEventListener("wake-records", ({detail}) => {
    const online = document.body.dataset.league === "1";
    let history = [];
    try { history = historyRows(); } catch { unavailable = true; }
    const header = node("header");
    header.append(node("h2","Wake Rush scores"),button("Close",()=>dialog.close()));
    const filters = node("div"), note = node("p"), list = node("section");
    const syncBanner = node("p"), rankBanner = node("p");
    filters.className = "filters";
    syncBanner.className = "sync-status";
    syncBanner.setAttribute("role","status");
    rankBanner.className = "rank-summary";
    rankBanner.hidden = true;
    note.setAttribute("role","status");
    activeSyncBanner = syncBanner;
    updateSyncBanner(lastSync);
    dialog.replaceChildren(header,syncBanner,rankBanner,filters,note,list);
    function picker(label, options, value) {
      const el = node("select");
      el.setAttribute("aria-label",label);
      for (const [key,title] of Object.entries(options)) el.add(new Option(title,key));
      el.value = String(value);
      el.onchange = () => render();
      filters.append(el);
      return el;
    }
    const source = picker("Leaderboard",online ? {verified:"Replay checked",global:"Self-reported",local:"Cached runs"} : {local:"Cached runs"},online ? "verified" : "local");
    const order = picker("Rank by",{recent:"Recent",best:"High scores",fast:"Fastest"},"recent");
    const difficulty = picker("Difficulty",levels,detail.level);
    const stage = picker("Result type",goals,detail.stage === 3 || history[0]?.stage === 0 ? 0 : detail.stage);
    const lap = node("input");
    lap.type = "number"; lap.min = "1"; lap.max = "100000"; lap.step = "1"; lap.required = true;
    lap.value = String(detail.lap+1);
    lap.setAttribute("aria-label","Through lap");
    lap.onchange = () => render();
    const lapLabel = node("label","Lap ");
    lap.size = 5; lapLabel.append(lap);
    const control = picker("Controls",{all:"All controls",...inputs},"all");
    filters.append(lapLabel);
    const status = node("p");
    status.setAttribute("role","status");
    filters.after(status);
    if (unavailable) status.textContent = "Saving unavailable. Some results may be missing.";
    const board = () => ({level:+difficulty.value,stage:+stage.value,lap:+lap.value-1,
      control:control.value,sort:order.value});
    function display(rows, shared, b, checked=false) {
      const {signal}=lifetime;
      list.replaceChildren();
      if (!rows.length) {
        list.append(node("p",shared ? "No ranked runs in this category yet." :
          "No cached runs yet. Finish a bay or change the filters."));
        return;
      }
      let rank = 0;
      for (const [i,r] of rows.slice(0,100).entries()) {
        const row = node("article"), fast = b.sort === "fast";
        const metric = fast ? "frames" : "score";
        if (!i || rows[i-1][metric] !== r[metric]) rank=i+1;
        const prefix = b.sort === "recent" ? "" : "#"+(r.rank ?? rank)+" · ";
        const label = shared ? r.name : (r.practice ? "Practice" : r.finished ? "Finished" : "Incomplete");
        const name = node("strong",prefix+label);
        if (shared) name.title = r.id;
        const points = r.score.toLocaleString()+" pts", elapsed = time(r.frames);
        row.append(name,node("b",fast ? elapsed : points),
          node("small",new Date(r.posted).toLocaleString()+" · "+inputs[r.control]+" · "+(fast ? points : elapsed)));
        if (!shared) {
          const replay = detail.replayFor?.(r);
          if (replay) row.append(button("Replay",replay.watch));
          else row.append(node("small","Replay unavailable"));
        } else if (checked) {
          const verify=button("Verify & replay",async()=>{
            verify.disabled=true;
            status.textContent="Checking the signed replay…";
            try {
              const proof=await fetchWakeProof(r,{signal,board:b});
              if(signal.aborted)return;
              status.textContent="Signature and replay checked.";
              detail.watchChecked(proof.file,{...r,level:b.level,lap:b.lap,stage:b.stage,
                finished:true,practice:false},proof.receipt);
            } catch (error) {
              if(!signal.aborted)status.textContent="Replay unavailable. "+error.message;
            } finally {verify.disabled=false;}
          });
          row.append(verify);
        }
        list.append(row);
      }
    }
    async function render() {
      const current = ++revision, b = board();
      const checked = source.value === "verified";
      status.textContent=unavailable?"Saving unavailable. Some results may be missing.":"";
      lifetime?.abort();
      lifetime = new AbortController();
      const {signal} = lifetime;
      list.replaceChildren();
      if (!lap.validity.valid) { note.textContent = "Choose lap 1 to 100,000."; return; }
      if (source.value === "local") {
        rankBanner.textContent = "";
        rankBanner.hidden = true;
        note.textContent = (b.sort === "recent" ? "Recent includes practice and incomplete attempts. " :
          "Completed runs without retries. ") + (b.stage ? "Only this bay counts." :
          "Cumulative through the selected lap.") + (online ? "" : " Cached locally (offline edition).");
        display(ranked(history,b),false,b);
        return;
      }
      note.textContent = "Loading Cloudflare standings…";
      const rankPromise = online ? fetchGlobalRank(signal) : Promise.resolve(null);
      try {
        const result = requireWakeBoard(await wakeRequest(b,null,signal,checked),checked);
        if (revision !== current) return;
        note.textContent = (checked ? "Cloudflare replay-checked standings · Verify a row to check its signed replay. " :
          "Cloudflare self-reported standings · ")+(b.sort === "recent" ? "Latest submission per player." :
          "Best per player. Ties share rank.")+" Times use 60 simulation frames per second.";
        display(result.rows,true,b,checked);
        if (result.profile) list.append(button("Remove League profile and all scores",async()=>{
          if (!confirm("Remove your public League name, follows and scores across all games?")) return;
          try {
            await wakeRequest(b,{action:"withdraw"},signal,checked);
            if (revision === current) render();
          } catch (e) { if (!signal.aborted) note.textContent=e.message; }
        }));
      } catch (error) {
        if (signal.aborted) return;
        note.textContent = checked
          ? "Cloudflare checked standings unavailable — runs stay cached and queued."
          : "Cloudflare standings unavailable — runs stay cached and queued.";
        list.append(button("Retry",()=>render()),button("Cached runs",()=>{source.value="local";render();}));
      }
      const globalRank = await rankPromise;
      if (revision !== current || signal.aborted) return;
      if (globalRank && globalRank.rank !== null) {
        rankBanner.textContent = "Global rank #"+globalRank.rank.toLocaleString()+" of "+globalRank.totalPlayers.toLocaleString();
        rankBanner.hidden = false;
      } else if (globalRank && globalRank.totalPlayers > 0) {
        rankBanner.textContent = "Unranked · "+globalRank.totalPlayers.toLocaleString()+" player"+(globalRank.totalPlayers===1?"":"s")+" ranked";
        rankBanner.hidden = false;
      } else {
        rankBanner.textContent = "";
        rankBanner.hidden = true;
      }
    }
    refreshOpen = () => {
      try { history = historyRows(); } catch {}
      void render();
    };
    dialog.showModal();
    dialog.scrollTop=0;
    void render();
    if (online && memoryQueue.length) void flushQueue();
  });
  globalThis.wakeScoresReady = true;
}

if (typeof document !== "undefined") installWakeRecords();
