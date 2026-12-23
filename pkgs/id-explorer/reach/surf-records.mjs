// Only an explicit public selection can access League. Never attach a
// replay to legacy self-reports or send controls when reading a board.
import {fetchWakeProof} from "./wake-proof.mjs";
const key = "aurora.wake.records.v1";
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
function historyRows() {
  const raw = (globalThis.idSaveStorage ?? localStorage).getItem(key);
  if (!raw) return [];
  const rows = JSON.parse(raw);
  if (!Array.isArray(rows) || rows.length > 1500 || !rows.every(valid)) throw Error("Unreadable score history.");
  return rows;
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
  if (!valid(row) || !row.finished || row.practice) throw Error("Only completed standard runs can be shared.");
  return {action:"result", score:row.score, frames:row.frames, control:row.control};
}
export function requireWakeBoard(data,checked) {
  if(data?.selfReported !== !checked || !Array.isArray(data.rows) ||
    (checked && data.rows.some(r=>r?.trust!=="verified" || !r.artifactId || r.artifactId!==r.receipt?.resultId || r.id!==r.receipt?.playerId)))
    throw Error("Unexpected score provenance.");
  return data;
}
export function installWakeRecords() {
  const dialog = node("dialog");
  dialog.id = "wakeScores";
  dialog.setAttribute("aria-label","Wake Rush scores");
  document.body.append(dialog);
  let unavailable = false, revision = 0, lifetime;
  dialog.onclose = () => { revision++; lifetime?.abort(); };
  window.addEventListener("wake-result", ({detail}) => {
    const fresh = resultsFor(detail);
    if (!fresh.length) return;
    try {
      const rows = remember(historyRows(),fresh);
      (globalThis.idSaveStorage ?? localStorage).setItem(key,JSON.stringify(rows));
      unavailable = false;
    } catch { unavailable = true; }
  });
  window.addEventListener("wake-records", ({detail}) => {
    const online = document.body.dataset.league === "1";
    let history = [];
    try { history = historyRows(); } catch { unavailable = true; }
    const header = node("header");
    header.append(node("h2","Wake Rush scores"),button("Close",()=>dialog.close()));
    const filters = node("div"), note = node("p"), list = node("section");
    filters.className = "filters";
    note.setAttribute("role","status");
    dialog.replaceChildren(header,filters,note,list);
    function picker(label, options, value) {
      const el = node("select");
      el.setAttribute("aria-label",label);
      for (const [key,title] of Object.entries(options)) el.add(new Option(title,key));
      el.value = String(value);
      el.onchange = () => render();
      filters.append(el);
      return el;
    }
    const source = picker("Leaderboard",online ? {local:"My scores",verified:"Replay checked",global:"Self-reported"} : {local:"My scores"},"local");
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
    async function request(b, message, signal, checked=false) {
      if (!online || document.body.dataset.league !== "1") throw Error("League unavailable here.");
      const params = new URLSearchParams({game:"wake-rush",difficulty:b.level,stage:b.stage,
        lap:b.lap,control:b.control,sort:b.sort});
      if (checked) params.set("trust","verified");
      const response = await fetch("/try/league/api?"+params,{
        credentials:"same-origin",cache:"no-store",redirect:"error",signal,
        ...(message ? {method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify(message)} : {}),
      });
      const data = await response.json();
      if (!response.ok) throw Error(data.error || "League temporarily unavailable.");
      return data;
    }
    function display(rows, shared, b, checked=false) {
      const {signal}=lifetime;
      list.replaceChildren();
      if (!rows.length) {
        list.append(node("p",shared ? "No published scores in this category." :
          "No matching results yet. Finish a bay or change the filters."));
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
          else row.append(node("small","No local replay"));
          if (online && r.finished && !r.practice) {
            if (replay?.review) {
              const review=button("Review & share replay",()=>render(r,replay));
              review.className="publish";
              row.append(review);
            }
            row.append(button("Share score only",()=>render(r)));
          }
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
    async function render(submission,replay) {
      const current = ++revision, b = board();
      const checked=!!replay || source.value==="verified";
      status.textContent=unavailable?"Saving unavailable. Some results may be missing.":"";
      lifetime?.abort();
      lifetime = new AbortController();
      const {signal} = lifetime;
      list.replaceChildren();
      if (!lap.validity.valid) { note.textContent = "Choose lap 1 to 100,000."; return; }
      if (!submission && source.value === "local") {
        note.textContent = (b.sort === "recent" ? "Recent includes practice and incomplete attempts. " :
          "Completed runs without retries. ") + (b.stage ? "Only this bay counts." :
          "Cumulative through the selected lap.") + (online ? "" : " Local scores only in this edition.");
        display(ranked(history,b),false,b);
        return;
      }
      note.textContent = "Loading League…";
      try {
        const result = requireWakeBoard(await request(b,null,signal,checked),checked);
        if (revision !== current) return;
        if (!submission) {
          note.textContent = (checked ? "Server-checked replays · No live witness. Verify a row to check its signed replay. " :
            "Public, self-reported · ")+(b.sort === "recent" ? "Latest submission per player." :
            "Best per player. Ties share rank.")+" Times use 60 simulation frames per second.";
          display(result.rows,true,b,checked);
          if (result.profile) list.append(button("Remove League profile and all scores",async()=>{
            if (!confirm("Remove your public League name, follows and scores across all games?")) return;
            try {
              await request(b,{action:"withdraw"},signal,checked);
              if (revision === current) render();
            } catch (e) { if (!signal.aborted) note.textContent=e.message; }
          }));
          return;
        }
        const cancel = button("Back",()=>render());
        if (!result.viewer) {
          note.textContent="Sign in to Launchpad to publish a score.";
          const link=node("a","Open Launchpad");link.href="/try/store/";
          list.append(link,cancel);return;
        }
        note.textContent = (checked?"Review public replay · ":"Public · self-reported · ")+
          levels[b.level]+" · "+goals[b.stage]+" · lap "+(b.lap+1);
        const name = node("input");
        name.placeholder="Public League name";name.maxLength=24;
        name.setAttribute("aria-label","Public League name");
        list.append(node("p",submission.score.toLocaleString()+" points · "+time(submission.frames)+" · "+
          inputs[submission.control]+". This shares your public ID, League name, result, input type and publication time."));
        if (result.profile) list.append(node("strong",result.profile.name));
        else list.append(node("p","Also create a public League profile for all games."),name);
        let file;
        const consent=node("input");
        consent.type="checkbox";
        if (replay) {
          try { file=await replay.review(); }
          catch (error) {
            if(!signal.aborted) {
              note.textContent="This replay cannot be shared. "+error.message;
              list.replaceChildren(cancel);
            }
            return;
          }
          if(signal.aborted)return;
          const preview=node("details");
          preview.append(node("summary","Preview replay JSON"),node("code",JSON.stringify(file)));
          const label=node("label");
          label.className="consent";
          label.append(consent,"I agree to publish this replay and its signed result.");
          list.append(node("p","Anyone can download the full route through this bay, including earlier bays, "+
            "steering, dashes, upgrades, seed, difficulty, game build and final state. "+
            "Public copies may remain after withdrawal. The server checks playback. It cannot confirm live play."),
            preview,button("Watch before sharing",replay.watch),label);
        }
        const publish = button(checked?"Publish replay":"Publish result",async()=>{
          if(checked && !consent.checked)return;
          publish.disabled=consent.disabled=true;
          try {
            if (!result.profile) {
              if (!name.value.trim()) throw Error("Choose a public name.");
              await request(b,{action:"profile",name:name.value.trim(),avatar:"owl"},signal,checked);
            }
            if(signal.aborted)return;
            const message=checked ? {action:"replay",file,control:submission.control,consent:true} : publicResult(submission);
            await request(b,message,signal,checked);
            if (current === revision) {
              source.value=checked?"verified":"global"; order.value="recent"; render();
            }
          } catch (e) {
            if (!signal.aborted) { note.textContent=e.message; publish.disabled=consent.disabled=false; }
          }
        });
        if(checked) {
          publish.disabled=true;
          consent.onchange=()=>{publish.disabled=!consent.checked;};
        }
        list.append(publish,cancel);
      } catch (error) {
        if (signal.aborted) return;
        note.textContent = checked?"Checked standings unavailable. Personal replays stay private.":"League unavailable. Personal scores stay private.";
        list.append(button("Retry",()=>render(submission,replay)),button("My scores",()=>{source.value="local";render();}));
      }
    }
    dialog.showModal(); dialog.scrollTop=0; render();
  });
  globalThis.wakeScoresReady = true;
}

if (typeof document !== "undefined") installWakeRecords();
