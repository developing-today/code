// The guest owns every ledger entry, route and win condition. Even a
// multi-room tap expands to ordinary, individually checked Roc moves.
export const boroughPad = {
  keys: [
    ["stair-01","Queue 0–1"], ["stair-12","Queue 1–2"], ["step","Step"],
    ["left","←"], ["up","↑"], ["down","↓"], ["right","→"],
    ["harvest","Mine"], ["light","Light"], ["undo","Undo"], ["retry","Retry"],
    ["descend","Next district"],
  ],
  hint: "Tap a room to walk there. Queue stairs with 1 or 2, then Step (Space) to build. Arrows or WASD move. H mines two blocks, L lights a beacon, N continues. Undo steps back; Retry keeps earlier stars.",
};
const actions = new Map([["h","Harvest"],["harvest","Harvest"],["l","Light"],["light","Light"],
  ["n","Descend"],["descend","Descend"],["retry","Retry"]]);

export function boroughCommands(token, records) {
  if (typeof token !== "string") return [];
  if (token.trimStart().startsWith("{")) return [token];
  const key = token === " " ? token : token.trim().toLowerCase();
  const send = event => [JSON.stringify(event)];
  if (actions.has(key)) return send({kind:actions.get(key)});
  if (["step"," ","enter"].includes(key)) return send({kind:"Step"});
  if (["1","2","stair-01","stair-12"].includes(key)) {
    const stair = key === "1" || key === "stair-01" ? "stair_01" : "stair_12";
    return send({kind:"OrderStair",stair,priority:1,ready:true});
  }
  const {depth=0,slot=0} = records?.worker ?? {};
  const last = (records?.width ?? 2)-1;
  const move = (depth,slot) => JSON.stringify({kind:"Move",depth,slot});
  if (["left","arrowleft","a"].includes(key)) return [move(depth,Math.max(0,slot-1))];
  if (["right","arrowright","d"].includes(key)) return [move(depth,Math.min(last,slot+1))];
  if (["up","arrowup","w"].includes(key)) return [move(Math.max(0,depth-1),slot)];
  if (["down","arrowdown","s"].includes(key)) return [move(Math.min(2,depth+1),slot)];
  const target = /^walk ([0-2]) ([0-7])$/.exec(key);
  if (!target || Number(target[2])>last) return [];
  const row = Number(target[1]), col = Number(target[2]);
  const steps = [];
  for (let y=depth;y!==row;) {
    const step = Math.sign(row-y);
    const stair = Math.min(y,y+step) === 0 ? records.stair_01 : records.stair_12;
    // A blocked tap reports the barrier without spending any moves.
    if (stair !== "built") return [];
    y += step;
    steps.push(move(y,slot));
  }
  for (let x=slot;x!==col;) {
    x += Math.sign(col-x);
    steps.push(move(row,x));
  }
  return steps;
}

function element(tag,cls,text) {
  const el = document.createElement(tag);
  el.className = cls;
  if (text) el.textContent = text;
  return el;
}

function guide(r) {
  const {worker:w,stage,clear,moves,par,stars,stair_01:a,stair_12:b} = r;
  const earned = moves<=par ? 2 : 1;
  if (clear) return stage===12 ? "Expedition complete · "+(stars+earned)+" of 24 stars!" :
    "Deep chamber reached! +"+earned+" ★ · Choose Next district to continue.";
  if (r.outcome==="unaffordable") return "Out of basalt. Mine a blue seam for two more blocks.";
  if (r.outcome==="isolated-room") return "No stairs yet. Queue the missing flight, then use Step.";
  if (r.mines[w.depth]===w.slot) return "On a seam · Mine here for two blocks of basalt.";
  if (r.targets[w.depth]===w.slot && r.basalt_available) return "Light this beacon for one block.";
  if (stage===1) {
    if (a==="queued" || b==="queued") return "Press Step to build the next flight for one basalt.";
    if (a!=="built") return "Build a path to the gold gate. Start with Queue 0–1.";
    if (b!=="built") return "Queue 1–2 and use Step again to reach the bottom floor.";
    return "Both stairs are open. Tap the gold gate to walk there.";
  }
  if (r.lit<r.beacons) return "Mine blue seams (+2), light each amber beacon (−1) and build both stairs (−1 each).";
  return "All beacons lit. Finish the stairs and reach the gold gate.";
}

export function renderBorough(surface,r,input) {
  const {worker,stage,width,exit,beacons,mines,targets} = r;
  const map = element("div","district");
  const header = element("div","district-info");
  header.append(element("strong","","District "+stage+"/12"),element("span","","★ "+r.stars),
    element("span","",r.moves+" / "+r.par+" moves"));
  const stock = element("div","district-info stock");
  stock.append(element("span","",r.basalt_available+" basalt"),
    element("span","",r.lit+"/"+beacons+" beacons"), element("span","","Turn "+r.clock));
  const help = element("p","district-guide",guide(r));
  help.setAttribute("role","status");
  map.append(header,stock);
  for (let d=0;d<3;d++) {
    const row = element("div","corridor");
    for (let x=0;x<width;x++) {
      const here = worker.depth===d && worker.slot===x;
      const kind = mines[d]===x ? "seam" : targets[d]===x ? "beacon" : d===2 && x===exit ? "gate" : "room";
      const name = "Floor "+d+", room "+x+", "+kind+(here ? ", you are here" : "");
      const cell = element("button","chamber "+kind);
      cell.dataset.room = d+"-"+x;
      cell.type = "button";
      cell.setAttribute("aria-label",name);
      cell.title = name;
      if (here) cell.setAttribute("aria-current","location");
      const symbol = {seam:"◆",beacon:"✦",gate:"⚑",room:"·"}[kind];
      cell.append(element("span","marker",symbol));
      if (here) cell.append(element("span","miner","●"));
      cell.onclick = ()=>{
        const cmd = "walk "+d+" "+x;
        if (!here && !boroughCommands(cmd,r).length) {
          help.textContent = "Build the connecting stairs first. Queue a flight, then press Step.";
          return;
        }
        if (here) {
          if (kind==="seam") input("harvest");
          else if (kind==="beacon") input("light");
          else return;
        } else input(cmd);
        surface.focus({preventScroll:true});
      };
      row.append(cell);
    }
    map.append(row);
    if (d<2) {
      const state = d===0 ? r.stair_01 : r.stair_12;
      map.append(element("div","stair "+state,"↕ "+d+"–"+(d+1)+" · "+state));
    }
  }
  if (stage>1) map.append(element("div","district-legend","◆ Seam     ✦ Beacon     ⚑ Gate     ● You"));
  map.append(help);
  surface.replaceChildren(map);
}

export function boroughTools(keys,r,canUndo=false) {
  const {worker:w} = r;
  const available = {
    "stair-01":r.stair_01==="closed", "stair-12":r.stair_12==="closed",
    harvest:r.mines[w.depth]===w.slot, light:r.targets[w.depth]===w.slot && r.basalt_available>0,
    undo:canUndo,
    descend:r.clear && r.stage<12,
  };
  for (const el of keys.querySelectorAll("button")) {
    const key = el.dataset.key;
    el.hidden = (key==="harvest" || key==="light") && r.stage===1 || key==="descend" && !available.descend;
    if (Object.hasOwn(available,key)) el.disabled = !available[key];
    el.classList.toggle("primary", Boolean(available[key]) && ["harvest","light","descend"].includes(key));
  }
}
