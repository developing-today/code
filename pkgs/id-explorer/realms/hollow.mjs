import { createMine, step, pressOre, locateOre } from "./mine-engine.mjs";
import { drawMine, targetAt, oreIcon } from "./mine-art.mjs";
import { drawTown, lots, people, portrait } from "./town-art.mjs";
import { showPanel } from "./town-panel.mjs";
import { createSaves } from "./hollow-saves.mjs";
import { getSharedAudio } from "../community/audio.mjs";

const $ = id => document.getElementById(id);
const all = sel => document.querySelectorAll(sel);
const sq = $("square").getContext("2d"), shaft = $("shaft").getContext("2d");
const quiet = matchMedia("(prefers-reduced-motion: reduce)");
const names = ["Nella", "Bram", "Ivo"];
const titles = { store:"Storehouse", garden:"Garden", clinic:"Clinic", smith:"Smithy", inn:"Inn", bell:"Bell tower" };
const views = { build:"Town plots", resident:"Townsfolk", bag:"Inventory", workshop:"Workshop", quests:"Town requests" };
const modes = ["Expedition","Cozy","Rush"];
const places = ["Fern Grotto","Frostglass","Cinder Reef","Violet Reach"];
const specs = {
  stone:[2,"Stone"], copper:[3,"Copper"], cap:[4,"Glowcap"],
  crystal:[5,"Crystal"], heart:[6,"Heart"], coins:[10,"Coins"],
};
const materials = Object.keys(specs);
const powers = {pulse:"pulses",flare:"flares",heal:"tonics"};
const descriptions = [
  "Bring back ore before your lamp runs out. Reach the heart to open the next layer.",
  "Explore with unlimited health and light. A clear central route leads to the heart.",
  "Race the 90-second clock for double mine coins. Return early to keep the full haul.",
];
const activeKey = "id.loomdeep.hollow.selected";
let store, module, saves, slot, app, t, mine = null, mode = 0;
let fx = [], audio, sound = false, paused = false, last = 0, remainder = 0, painted = -1;
let pinned = -1;
let dirty = false, unsaved = false, preview = false, toastUntil = 0;
const dialog = $("modal");
const el = (tag, text) => {
  const item = document.createElement(tag);
  if (text != null) item.textContent = text;
  return item;
};
function button(text, fn) {
  const b = el("button",text);
  b.onclick = fn;
  return b;
}
function message(id, value) {
  const node = $(id);
  if (node.textContent !== value) node.textContent = value;
  if (id !== "message") node.hidden = !value;
}
function say(text, duration = 1450) {
  message("toast", text);
  toastUntil = performance.now() + duration;
}
function icon(canvas, id) {
  canvas.width = canvas.height = 24;
  canvas.setAttribute("aria-hidden","true");
  oreIcon(canvas.getContext("2d"),id);
}
function stock(node, items, labels = false) {
  node.replaceChildren();
  for (const key of materials) {
    if (labels && !items[key]) continue;
    const [id, name] = specs[key];
    const span = el("span"), c = el("canvas");
    span.append(c,el("b",items[key] + (labels ? " " + name.toLowerCase() : "")));
    span.title = name;
    span.setAttribute("aria-label", name + " " + items[key]);
    span.dataset.item = key;
    icon(c,id);
    node.append(span);
  }
}
function tone(hz, length=.12, later=0, kind="sine") {
  if (!sound || !audio) return;
  const osc = audio.createOscillator(), gain = audio.createGain(), time = audio.currentTime + later;
  osc.type = kind;
  osc.frequency.setValueAtTime(hz,time);
  osc.frequency.exponentialRampToValueAtTime(hz*.77,time+length);
  gain.gain.setValueAtTime(.04,time);
  gain.gain.exponentialRampToValueAtTime(.0001,time+length);
  osc.connect(gain).connect(audio.destination);
  osc.start(time);
  osc.stop(time+length);
}
function reward() { [523,659,784,1047].forEach((hz,i)=>tone(hz,.34,i*.07)); }
$("sound").onclick = async () => {
  try {
    const shared = getSharedAudio();
    audio = shared.unlock() ?? audio ?? new AudioContext();
    if (audio.state === "suspended") await audio.resume();
    sound = !sound;
    if (sound) shared.startMusic("cavern", { stage: 1, intensity: 0.22, force: true });
    else shared.stopMusic();
    $("sound").setAttribute("aria-pressed",String(sound));
    $("sound").textContent = sound ? "Sound on" : "Sound off";
    tone(660);
  } catch { $("sound").textContent = "No audio"; }
};

function persist() {
  if (!app || preview) return false;
  try {
    saves.save(app,mine,mode);
    dirty = unsaved = false;
    message("warning","");
    $("durable").textContent = "Town " + (slot+1) + " · Cached locally · syncs on Launchpad";
    return true;
  } catch (e) {
    unsaved = true;
    message("warning",e.message);
    $("durable").textContent = "Unsaved · Download a backup";
    return false;
  }
}

function switchView() {
  $("town").hidden = !!mine;
  $("mine").hidden = !mine;
  $("message").textContent = "";
  document.body.dataset.view = mine ? "mine" : "town";
  document.body.dataset.mode = modes[mode];
  document.body.dataset.layer = t.layer;
  document.body.dataset.trips = t.trips;
  clearInput();
  message("toast","");
  last = remainder = 0;
  fx = [];
  if (mine) {
    resize();
    $("mineName").textContent = places[(mine.layer-1)%4];
    updateHud(true);
  } else town();
  window.scrollTo(0,0);
}
function adopt(state) {
  ({app,mine,mode} = state);
  pinned = -1;
  try {
    const saved = store?.getItem(activeKey+".pin."+slot);
    if (["0","1","2"].includes(saved)) pinned = Number(saved);
  } catch { /* preferences are optional */ }
  t = app.records();
  dirty = unsaved = false;
  message("warning","");
  $("durable").textContent = "Town " + (slot+1) + " · Cached locally · syncs on Launchpad";
  switchView();
  if (mine) pause();
}
function selectSlot(i, reset = false) {
  const state = reset ? saves.reset(i) : saves.open(i);
  preview = false;
  slot = i;
  try { store?.setItem(activeKey,String(slot)); } catch { /* backup available */ }
  close();
  adopt(state);
}

function marker(root, point, index, label, action, person=false) {
  const b = button("",action);
  const [x,y] = point;
  b.style.left = x/512*100 + "%";
  b.style.top = (y-(person?14:18))/240*100 + "%";
  b.dataset[person?"npc":"lot"] = index;
  b.append(el("span",label));
  root.append(b);
  return b;
}
function town() {
  const count = t.lots.filter(Boolean).length;
  $("townTitle").textContent = "Town " + (slot+1);
  $("townStats").textContent = count + "/6 lots · " + t.questCount + " quests · Best " + t.best + " m";
  $("lots").replaceChildren();
  lots.forEach((pt,i)=>{
    const key = t.lots[i];
    const label = key ? titles[key] + " " + t[key] : "+ Build";
    const b = marker($("lots"),pt,i,label,()=>panel("build",i));
    b.classList.toggle("vacant",!key);
    b.setAttribute("aria-label","Lot " + (i+1) + " · " + label);
  });
  $("people").replaceChildren();
  people.forEach((pt,i)=>{
    const b = marker($("people"),pt,i,names[i],()=>panel("resident",i),true);
    b.classList.toggle("ready",t.quests[i].ready);
  });
  $("ready").textContent = t.quests.filter(q=>q.ready).length || "";
  stock($("stash"),t);
  $("layer").textContent = "Layer " + t.layer + " · " + t.trips + (t.trips===1?" trip":" trips");
  $("biome").textContent = places[(t.layer-1)%4];
  for (const b of all("[data-mode]")) if (b.tagName === "BUTTON")
    b.setAttribute("aria-pressed",String(Number(b.dataset.mode)===mode));
  $("description").textContent = descriptions[mode];
  const ready = t.quests.findIndex(q=>q.ready);
  const npc = pinned>=0 ? pinned : ready < 0 ? t.questCount%3 : ready;
  const q = t.quests[npc];
  portrait($("face").getContext("2d"),npc,0,quiet.matches);
  $("speaker").textContent = names[npc] + (q.ready?" · Reward ready":pinned>=0?" · Tracking":" · Town request");
  const wanted = materials.filter(k=>q.cost[k]).map(k=>q.cost[k]+" "+specs[k][1].toLowerCase());
  $("ask").textContent = !t.trips && pinned<0 ? "Hold ↓ in the mine for stone and copper. Bring them home to build your first storehouse."
    : q.ready ? "You have the supplies I need. Come talk to me!"
    : q.need && !t[q.need] ? "Can you help me build the " + titles[q.need].toLowerCase() + "?"
    : "I could use " + (wanted.join(" and ") || "a hand") + ". Can you help?";
  $("request").onclick = ()=>panel("resident",npc);
  drawTown(sq,t,performance.now()/1000,quiet.matches);
}

function open(title, key) {
  if (mine) {
    paused = true;
    if (dirty) persist();
  }
  clearInput();
  const root = $("content");
  root.replaceChildren();
  $("title").textContent = title;
  message("feedback","");
  dialog.dataset.page = key;
  if (!dialog.open) dialog.showModal();
  dialog.scrollTop = 0;
  return root;
}
function close() {
  if (dialog.open) dialog.close();
  paused = false;
  clearInput();
  last = remainder = 0;
}
dialog.addEventListener("cancel", e=>{ e.preventDefault(); close(); });
$("close").onclick = close;
function panel(tab, index=-1) {
  if (mine || !views[tab]) return;
  const root = open(tab==="build"?"Lot "+(index+1):views[tab],tab);
  function send(command, next = tab, i = index, feedback) {
    if (command == null) { panel(next,i); return t; }
    const before = app.snapshot();
    app.update(1,command);
    if (before === app.snapshot()) { message("feedback","Check the cost and your available supplies."); return null; }
    const scroll = dialog.scrollTop;
    t = app.records();
    persist();
    town();
    reward();
    panel(next ?? tab,i ?? index);
    if (next===tab && i===index) dialog.scrollTop = scroll;
    message("feedback",feedback || "Done. Your town has been updated.");
    return t;
  }
  showPanel(root,t,tab,index,send,close);
  if (tab==="resident") {
    const trackButton = button(pinned===index ? "Stop tracking" : "Track this request in the mine",()=>{
      choosePin(pinned===index ? -1 : index);
      town();
      panel(tab,index);
      message("feedback",pinned<0?"Tracking off.":"Your compass will help you find the materials.");
    });
    trackButton.id="track";
    root.querySelector(".bh-questions").after(trackButton);
  }
}
for (const b of all("button[data-tab]")) b.onclick = ()=>panel(b.dataset.tab);
for (const b of all("button[data-mode]")) b.onclick = ()=>{
  mode = Number(b.dataset.mode);
  document.body.dataset.mode = modes[mode];
  persist();
  town();
};

function sheet(title,key) {
  const node = el("div");
  node.className = "sheet";
  open(title,key).append(node);
  return node;
}
function primary(label,fn,id) {
  const action = button(label,fn);
  action.className = "primary";
  if (id) action.id = id;
  return action;
}
function pause() {
  if (!mine || dialog.open) return;
  const root = sheet("Mine paused","pause");
  root.append(el("p",modes[mode] + " · " + places[(mine.layer-1)%4] + " · " + mine.depth + " m"),
    primary("Keep mining",close,"resume"),
    button("How to play",guide), button("Save or switch towns",saveMenu),
    button("Return with your pack",()=>returnHome()));
}
function guide() {
  const root = sheet("A miner’s guide","guide");
  root.append(
    el("h3","Your first trip"),
    el("p","Tap ↓ to dig one block or hold to dig straight down. The first seam gives you two stone and a copper. Return with them and choose + Build for a storehouse, or talk to Nella and Bram to earn your first rewards."),
    el("h3","Getting around"),
    el("p","Walk into walls to dig. Hold ↑ to jump and jet over gaps. Use Drill or Space to mine ahead while standing still. Tap a nearby block to dig it, or hold and drag. Dark bedrock is solid. Look sideways for gaps."),
    el("p","Land on creatures from above. Use a flare before you break a hot vent. Glowcaps restore lamp energy. Follow the heart marker to finish a layer and open a new cave."),
    el("h3","What’s in the walls?")
  );
  for (const [id,desc] of [[2,"Stone · building material"],[3,"Copper · tools and trade"],[4,"Glowcap · energy and tonics"],[5,"Crystal · advanced upgrades"],[6,"Cave heart · next layer and bell tower"],[7,"Bedrock · go around"],[8,"Hot vent · costs health"],[9,"Cache · hidden supplies"]]) {
    const row = el("div"), c=el("canvas");
    row.append(c, document.createTextNode(" "+desc));
    icon(c,id);
    root.append(row);
  }
  root.append(
    el("h3","Track requests and manage your pack"),
    el("p","Choose a resident’s request in town or tap the tracker in the mine. The compass points toward the nearest missing material. Tap Pack to turn a spare into coins when you need another slot."),
    el("h3","Use your belt"),
    el("p","1 Pulse clears nearby rock. 2 Flare protects you and lights the way for eight seconds. 3 Tonic restores health and energy. Craft more at the workshop."),
    el("h3","Come home"),
    el("p","Return or R brings everything back. Extra ore beyond your pack turns into coins. If you run out of time, light or health, a rescue costs half of each stack, rounded down in your favor. Cozy has no such penalties."),
    el("p","Tap a resident for requests, a lot to build or upgrade, and Inventory to sell. Bring three items or a heart to activate your town’s production. Quests and bell upgrades keep going after the town fills up."),
    primary(mine ? "Keep mining" : "Back to town",close));
}

function saveMenu() {
  const root = sheet("Your towns","saves");
  root.append(el("p","Each town keeps its buildings, people, pack and active mine. Download a copy before changing browsers."));
  if (unsaved || preview) root.append(el("p",$("warning").textContent));
  const fail = e=>message("feedback",e.message);
  saves.list().forEach((entry,i)=>{
    const selected = !preview && i===slot;
    const info = entry.status==="ok" ? "Layer "+entry.layer+" · "+entry.trips+" trips"+(entry.mining?" · In mine":"")
      : entry.status==="empty" ? "New town" : "Unreadable save";
    const b = button((selected?"✓ ":"")+"Town "+(i+1)+" · "+info,()=>{
      if (selected && !unsaved) return close();
      if (unsaved && !confirm("Discard your unsaved changes and reopen this slot?")) return;
      try { selectSlot(i); } catch (e) { fail(e); }
    });
    b.dataset.slot = i;
    root.append(b);
    if (entry.status==="invalid" || selected) {
      const reset = button("Erase town "+(i+1)+" and start again",()=>{
        if (!confirm("Permanently erase all progress in town "+(i+1)+"?")) return;
        try { selectSlot(i,true); } catch(e) { fail(e); }
      });
      reset.className = "danger";
      reset.dataset.erase = i;
      root.append(reset);
    }
  });
  const dl = primary("Download save",()=>{
    try {
      const blob = new Blob([saves.exportText(app,mine,mode)],{type:"application/json"});
      const a = el("a");
      a.href = URL.createObjectURL(blob);
      a.download = "bell-hollow-town-"+(slot+1)+".json";
      a.click();
      setTimeout(()=>URL.revokeObjectURL(a.href),2000);
    } catch(e) { fail(e); }
  },"export");
  const file = el("input");
  file.type = "file";
  file.id = "import";
  file.hidden = true;
  file.accept = ".json,application/json";
  file.onchange = async ()=>{
    const picked = file.files[0], current = app;
    if (!picked) return;
    file.value = "";
    try {
      if (picked.size > 128*1024) throw Error("Save files must be under 128 KB.");
      const state = saves.parse(await picked.text());
      if (current !== app || dialog.dataset.page !== "saves" || !dialog.open) return;
      if (!confirm("Replace town "+(slot+1)+" with this save from layer "+state.app.records().layer+"?")) return;
      close();
      adopt(state);
      persist();
    } catch (e) { fail(e); }
  };
  const upload = button("Load a save into town "+(slot+1),()=>file.click());
  upload.disabled = preview;
  root.append(dl,file,upload);
}
$("help").onclick = guide;
$("saves").onclick = saveMenu;
$("pause").onclick = pause;
$("home").onclick = ()=>returnHome();
$("depart").onclick = ()=>{
  const seed = crypto.getRandomValues(new Uint32Array(1))[0];
  mine = createMine(seed,mode,t.layer,t);
  switchView();
  persist();
  tone(210,.28);
  $("shaft").focus({preventScroll:true});
  say(t.trips?"Follow the heart marker":"Hold ↓ to dig for stone",2200);
};

// Resolve the haul and retire the mine in the same storage write.
// Rounding the loss down protects a single hard-won item.
function returnHome(reason) {
  if (!mine) return;
  const { bag, depth } = mine;
  const rescued = !!reason && reason!=="finish";
  const previous = t;
  const amounts = materials.map(k=>rescued && k!=="heart" ? Math.ceil(bag[k]/2) : bag[k]);
  app.update(1,["haul",mode,depth,...amounts].join(" "));
  t = app.records();
  if (t.trips === previous.trips) {
    pause();
    message("feedback","Unable to bank this pack. Download a save before leaving.");
    return;
  }
  close();
  mine = null;
  switchView();
  persist();
  const summary = sheet(rescued?"Rescued":bag.heart?"The heart is yours":"Back in town","return");
  const why = { time:"Time ran out.",health:"The crew brought you back.",energy:"Your lantern went out." };
  if (rescued) summary.append(el("p",(why[reason]||"The crew brought you back.")+" You kept at least half of each stack."));
  else reward();
  if (bag.heart) summary.append(el("p","Layer " + t.layer + " opened · " + places[(t.layer-1)%4] + ". Spend your heart at the bell tower."));
  summary.append(el("h3",modes[mode]+" · "+depth+" m"+(depth>previous.best?" · New best":"")));
  const brought = el("div");
  brought.className = "stock";
  stock(brought,Object.fromEntries(materials.map(k=>[k,t[k]-previous[k]])),true);
  if (!brought.children.length) brought.textContent = "Nothing collected. Try digging down from the entrance.";
  summary.append(brought);
  if (t.pulses>previous.pulses) summary.append(el("p","Your smith made "+(t.pulses-previous.pulses)+" extra pulses."));
  const lot = t.lots.indexOf("");
  if (!t.store && lot>=0 && t.prices.store.ready) {
    summary.append(el("p","Build now or help your neighbors first. Both use supplies from your town stores."));
    summary.append(primary("Build a storehouse · +6 pack space",()=>panel("build",lot),"firstBuild"));
  }
  t.quests.forEach((q,i)=>{
    if (q.ready) summary.append(button("Talk to "+names[i]+" · Request ready",()=>panel("resident",i)));
  });
  summary.append(primary("Visit town",close,"visitTown"));
}

// Each held pointer has its own action. A short tap still gets a physics
// step, even if both events arrive in a single display frame.
const actions = new Map(), edges = new Map();
const keymap = {
  ArrowLeft:"left",KeyA:"left",ArrowRight:"right",KeyD:"right",
  ArrowUp:"up",KeyW:"up",ArrowDown:"down",KeyS:"down",Space:"dig",
  Digit1:"pulse",Digit2:"flare",Digit3:"heal",
};
function hold(id,key,value=true) {
  if (!mine || paused) return;
  actions.set(id,{key,value});
  edges.set(key,value);
  document.querySelector('button[data-key="'+key+'"]')?.classList.add("held");
}
function release(id) {
  const key = actions.get(id)?.key;
  actions.delete(id);
  if (key && !Array.from(actions.values()).some(a=>a.key===key))
    document.querySelector('button[data-key="'+key+'"]')?.classList.remove("held");
}
function clearInput() {
  actions.clear();
  edges.clear();
  for (const b of all(".held")) b.classList.remove("held");
}
function input() {
  const keys = Object.fromEntries(edges);
  edges.clear();
  for (const {key,value} of actions.values()) if (!(key in powers)) keys[key]=value;
  return keys;
}
for (const b of all("button[data-key]")) {
  b.oncontextmenu = e=>e.preventDefault();
  b.onpointerdown = e=>{
    if (e.button !== 0) return;
    e.preventDefault();
    try { b.setPointerCapture?.(e.pointerId); } catch {}
    hold(e.pointerId,b.dataset.key);
  };
  b.onlostpointercapture = e=>release(e.pointerId);
  b.onclick = e=>{ if (!e.detail && mine && !paused) edges.set(b.dataset.key,true); };
}
function aim(e) {
  const r = $("shaft").getBoundingClientRect();
  if (!(r.width > 0) || !(r.height > 0)) return;
  const target = targetAt(mine,shaft,(e.clientX-r.left)*shaft.canvas.width/r.width,
    (e.clientY-r.top)*shaft.canvas.height/r.height);
  if (e.type==="pointerdown") {
    const {x,y} = target;
    if (Math.hypot(mine.p.x-x-.5,mine.p.y-y-.95)>2.25) say("Move closer to dig that block",1000);
    else if (mine.tiles[y*mine.w+x]===7) say("Bedrock · Look for a gap",1200);
  }
  hold(e.pointerId,"aim",target);
}
$("shaft").oncontextmenu = e=>e.preventDefault();
$("shaft").onpointerdown = e=>{
  if (!mine || paused || e.button !== 0) return;
  e.preventDefault();
  try { $("shaft").setPointerCapture?.(e.pointerId); } catch {}
  aim(e);
};
$("shaft").onpointermove = e=>{
  if (mine && !paused && actions.has(e.pointerId)) aim(e);
};
$("shaft").onlostpointercapture = e=>release(e.pointerId);
for (const type of ["pointerup","pointercancel"]) window.addEventListener(type,e=>release(e.pointerId));
window.addEventListener("keydown",e=>{
  if (!mine || dialog.open || e.ctrlKey || e.altKey || e.metaKey) return;
  if (e.code==="Escape" || e.code==="KeyP") { e.preventDefault(); if (!e.repeat) pause(); return; }
  if (e.code==="KeyR" && !e.repeat) { returnHome(); return; }
  const key = keymap[e.code];
  if (!key || (e.code==="Space" && e.target.tagName==="BUTTON")) return;
  e.preventDefault();
  if (!e.repeat) hold(e.code,key);
});
window.addEventListener("keyup",e=>release(e.code));

function resize() {
  if (!mine) return;
  const r = $("viewport").getBoundingClientRect();
  if (!r.width || !r.height) return;
  const width = Math.min(640,Math.max(352,Math.round(r.width*.9)));
  shaft.canvas.width = width;
  shaft.canvas.height = Math.min(400,Math.max(180,Math.round(width*r.height/r.width)));
  drawMine(shaft,mine,t,fx,mine.elapsed/60,quiet.matches);
}
new ResizeObserver(resize).observe($("viewport"));
function choosePin(i) {
  pinned=i;
  try { store?.setItem(activeKey+".pin."+slot,String(i)); } catch { /* session only */ }
}
function questHint(i) {
  if (i<0) return "Track a request →";
  const q=t.quests[i];
  const key=materials.find(k=>q.cost[k]>t[k]+mine.bag[k]);
  if (!key) return names[i]+(q.need && !t[q.need] ? " · Build a "+titles[q.need] : " · Return to deliver");
  const vector = locateOre(mine,key);
  let direction = "Next trip";
  if (vector) {
    const {dx,dy}=vector;
    const along = n=>Math.abs(Math.round(n));
    direction = [(along(dx)?(dx<0?"←":"→")+along(dx):""),
      (along(dy)?(dy<0?"↑":"↓")+along(dy):"")].filter(Boolean).join(" ") || "Here";
  }
  return names[i]+" · "+specs[key][1]+" "+(t[key]+mine.bag[key])+"/"+q.cost[key]+" · "+direction;
}
$("tracker").onclick=()=>{
  if (!mine) return;
  const root=sheet("Track a request","track");
  root.append(el("p","Pick a neighbor. Your compass points toward the nearest missing material, even through rock."));
  names.forEach((name,i)=>{
    const b=button(questHint(i),()=>{ choosePin(i); updateHud(); close(); });
    b.dataset.pin=i;
    root.append(b);
  });
  root.append(button("Stop tracking",()=>{ choosePin(-1); updateHud(); close(); }));
};
function managePack() {
  if (!mine) return;
  const root=sheet("Your pack","pack");
  root.append(el("p","Press spare materials into coins to free space. The town market pays more for rarities. Coins don’t take up a slot."));
  for (const key of materials.slice(0,4)) {
    const b=button(specs[key][1]+" × "+mine.bag[key]+" · Press one for "+(key==="crystal"?"3 coins":"1 coin"),()=>{
      if (pressOre(mine,key)) {
        persist();
        updateHud(true);
        tone(530);
        managePack();
        message("feedback","One slot freed · "+mine.bag.coins+" coins in pack");
      }
    });
    b.dataset.press=key;
    b.disabled=!mine.bag[key];
    root.append(b);
  }
  root.append(primary("Resume",close));
}
$("pack").onclick=managePack;
function updateHud(cargo=false) {
  const {p,bag,depth,w,h,tiles,elapsed} = mine;
  const size = bag.stone+bag.copper+bag.crystal+bag.cap;
  const max = 12+6*t.store;
  const limit = Math.max(0,90-Math.floor(elapsed/60));
  message("depth",depth+" m"+(mode===2?" · "+limit+"s":""));
  message("hp",mode===1?"♥ ∞":"♥ "+p.hp+" / "+(5+t.clinic));
  $("energy").max = 100+20*t.garden;
  $("energy").value = mode===1 ? $("energy").max : p.energy;
  $("energy").title = mode===1?"Unlimited light":Math.ceil(p.energy)+" energy";
  message("compass",mine.light>0?"Flare "+Math.ceil(mine.light/60)+"s":"Heart · "+Math.max(0,mine.heart.y-Math.floor(p.y))+" m below");
  message("pack","Pack "+size+" / "+max);
  message("tracker",questHint(pinned));
  if (cargo) stock($("haul"),bag);
  for (const [key,field] of Object.entries(powers)) {
    const b = document.querySelector('button[data-key="'+key+'"]');
    b.disabled = !t[field];
    if (b.lastChild.textContent!==String(t[field])) b.lastChild.textContent = t[field];
  }
  const blocked = tiles[Math.min(h-1,Math.floor(p.y+.05))*w+Math.floor(p.x)]===7;
  message("hint",
    mode===2 && limit<=15 ? "Return now to bank your full haul before the clock runs out." :
    mode!==1 && (p.energy<22 || p.hp<=2) ? "Low supplies. Use a tonic or return now to keep your haul." :
    blocked ? "Hard rock. Look left or right for a gap in the dark shelf." :
    size===max ? "Pack full. Tap Pack to free space. Extra ore sells for coins." :
    depth<3 ? "Hold ↓ to dig. Walk into walls or tap a nearby block to mine it." :
    !t.trips && bag.stone>=2 && bag.copper>=1 ? "Your first haul is ready. Return ↑ to build a storehouse or press on." :
    "Hold ↑ to hover. Land on creatures or light a flare to pass safely.");
}
function tick() {
  const keys = input();
  const events = step(mine,keys,t);
  dirty = true;
  let cargo = false, used = false;
  for (const event of events) {
    const { type, item } = event;
    if (type==="finish" || type==="rescue") {
      returnHome(type==="finish" ? type : event.reason || "rescue");
      return;
    }
    if (type in powers) {
      app.update(1,"use "+type);
      t = app.records();
      used = true;
      tone(type==="pulse"?98:784,.35);
      say(type==="pulse"?"Rock pulse":type==="flare"?"Flare · Protected":"Tonic · Restored");
    } else if (type==="jump") tone(375,.08);
    else if (type==="dig") { tone(123,.09,0,"triangle"); cargo=true; }
    else if (type==="stomp") { cargo=true; say("Creature cleared · +"+event.amount+" coins"); tone(480,.18); }
    else if (type==="hit") { say("Ouch! Jump on creatures or light a flare."); tone(75,.3,0,"triangle"); }
    else if (type==="full") { say("Extra ore sold · Tap Pack for space"); cargo=true; }
    else if (type==="loot") {
      cargo=true;
      tone(610,.13);
      if (item in specs && !used) say("+"+(event.amount||1)+" "+specs[item][1],650);
    }
    if (!quiet.matches) fx.push({...event,age:0});
  }
  if (used || mine.elapsed%120===0) persist();
  if (keys.heal && !used && t.tonics) say("Already at full strength");
  if (keys.flare && !used && mine.light) say("Your flare is still burning");
  for (const event of fx) event.age += 1/60;
  while (fx.length && (fx[0].age>1 || fx.length>56)) fx.shift();
  if (cargo || used || mine.elapsed%6===0) updateHud(cargo || used);
}
function animate(now) {
  if (!document.hidden && !paused && !dialog.open) {
    if (mine) {
      remainder += Math.min(100,last ? now-last : 0);
      last = now;
      while (remainder>=1000/60 && mine) {
        remainder -= 1000/60;
        tick();
      }
      if (mine) drawMine(shaft,mine,t,fx,mine.elapsed/60,quiet.matches);
      if (!$("toast").hidden && now>toastUntil) message("toast","");
    } else if (!quiet.matches && now-painted>110) {
      painted = now;
      drawTown(sq,t,now/1000,false);
    }
  } else last = 0;
  requestAnimationFrame(animate);
}
function away() {
  clearInput();
  if (mine && !dialog.open) pause();
  if (dirty) persist();
}
document.addEventListener("visibilitychange",()=>{ if(document.hidden) away(); });
window.addEventListener("blur",away);
window.addEventListener("pagehide",away);
window.addEventListener("storage",event=>{
  const name="id.loomdeep.hollow.v1."+slot;
  if (event.key===null || event.key===(globalThis.idSaveStorage?.keyFor(name) ?? name)) {
    away();
    message("warning","Another tab changed this town. Download a backup or reopen the slot.");
    unsaved = true;
  }
});

try {
  const response = await fetch("./hollow.wasm");
  if (!response.ok) throw Error("Town rules unavailable");
  module = await WebAssembly.compile(await response.arrayBuffer());
  try { store=globalThis.idSaveStorage ?? localStorage; } catch { store=null; }
  saves = createSaves(store,module);
  for (const canvas of all("[data-icon]")) icon(canvas,Number(canvas.dataset.icon));
  let selected=0;
  try { selected = Math.max(0,Math.min(2,Number(store?.getItem(activeKey))||0)); } catch { /* storage denied */ }
  let state;
  try { state = saves.open(selected); }
  catch (e) {
    // Do not write over the conflicting slot, even if it is slot zero.
    preview = true;
    state = createSaves(null,module).open(0);
  }
  slot = selected;
  $("loading").hidden = true;
  adopt(state);
  if (preview) {
    message("warning","Could not read this town. Pick a different town or explicitly erase this slot. This preview cannot autosave.");
    $("durable").textContent = "Preview · Not saved";
    saveMenu();
  } else if (!store) message("warning","Device storage unavailable. Download a save before leaving.");
  document.body.dataset.state = "ready";
  requestAnimationFrame(animate);
} catch(error) {
  document.body.dataset.state = "error";
  $("town").hidden = $("mine").hidden = true;
  message("loading","Bell Hollow couldn’t start. Reload to try again. Your saved towns were kept.");
  console.error(error);
}
