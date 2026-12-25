import { WebWasmApp } from "../runtime.mjs";
import { cavern, portrait, uniforms } from "./cavern.mjs";
import { getSharedAudio } from "../community/audio.mjs";

const $ = selector => document.querySelector(selector);
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const slot = "id.loomdeep.lantern.LT1";
const liverySlot = "id.loomdeep.lantern.livery";
const companions = [
  ["flick", "Flick", "Lantern moth", "+2 food when you mine ore"],
  ["mica", "Mica", "Velvet mole", "+2 ore when you dig down"],
  ["pip", "Pip", "Fire salamander", "Up to 2 less damage on deep dives"],
];
const crafts = [
  ["garden", "Garden", "food", "+1 food when you farm"],
  ["forge", "Forge", "ore", "+1 ore when you mine"],
  ["ward", "Ward", "hp", "+1 health when you repair"],
];
const jobs = ["dig", "mine", "farm", "mend", "delve", "build"];
const names = {
  dig: "Dig down", mine: "Mine ore", farm: "Grow food", mend: "Repair",
  delve: "Deep dive", build: "Build"
};
const regions = [
  ["Moss Hollow", "Each dig also yields 1 food."],
  ["Sapphire Grotto", "Mining brings 3 extra ore."],
  ["Ember Falls", "Deep dives cost only 1 health."],
  ["Violet Grove", "Farming brings 5 extra food."],
  ["Frostwell", "Repairs restore 4 extra health."],
];
const works = ["Cellar", "Mill", "Pillars"];
const tiers = [6, 18, 36];
const events = [
  ["Lantern moth", "A lost moth blinks beside a seam of ore. Feed it to light your journal, or follow it to a bigger vein.", "Feed the moth", "Follow its glow"],
  ["Root crown", "A tiny crown peeks out of the roots. The gardeners hope you'll help lift it.", "Help the gardeners", "Gather roots"],
  ["Reed whistle", "A tune drifts up from a well. A reed whistle is caught in the stones.", "Free the whistle", "Shore up the well"],
  ["Star lens", "A prospector tilts a shard of glass. A whole constellation spills onto the ceiling.", "Trade for the lens", "Map the vein"],
  ["Bluebell", "A crystal flower rings at the slightest touch. Bats gather around the sound.", "Wrap it in moss", "Harvest batfruit"],
  ["Glass fox", "A little carved fox balances on the last plank of a broken bridge.", "Cross for the fox", "Salvage the bridge"],
  ["Cinder egg", "A warm shell stirs in the furnace ash. Something inside taps back.", "Warm the egg", "Sift the ash"],
  ["Honey coal", "A nest of fire bees hums above a glistening nugget.", "Lure the bees away", "Gather honey"],
  ["Copper sun", "A brass sun turns on a long-forgotten pump. Water trickles through the wall.", "Recover the sun", "Repair the pump"],
  ["Mooncap", "Silver spores ring a mushroom the size of your cart. The ground sparkles.", "Bottle the spores", "Mine the seam"],
  ["Dew harp", "A spider is tuning her web between two enormous violet caps.", "Trade for a harp", "Pick berries"],
  ["Dream spool", "A trail of glowing thread leads to the ruins of a loom.", "Wind the thread", "Reuse the beams"],
  ["Snow compass", "A compass needle trapped in ice points straight down.", "Thaw the compass", "Follow the needle"],
  ["Winter pear", "The last fruit on a frozen tree shines gold through the frost.", "Save its seed", "Share the harvest"],
  ["Ice lantern", "An old watchtower still glows inside a glacier. A lamp burns at the top.", "Climb the tower", "Salvage its stone"],
];
const colors = ["#98e6ac", "#8ecdfc", "#ffab65", "#d1a1ff", "#a2eafa"];
const shapes = {
  ore: ["#84cdf8", "M1 10 5 4 10 2 15 7 13 12 9 14 3 13Z", "M2 10 5 5 9 3 7 9Z"],
  food: ["#a8df75", "M2 6H6V4H9V6H13V8H15V13H12V15H4V13H2ZM8 4V1H13V3H10V5Z", "M4 8H7V10H6V12H4Z"],
  hp: ["#ff877b", "M1 4H3V2H7V4H9V2H13V4H15V9H13V11H11V13H9V15H7V13H5V11H3V9H1Z", "M3 4H6V6H5V7H3Z"],
  dig: ["#f2b55d", "M2 3H9V1H11V4H13V6H15V13H13V10H11V8L4 15H1V12L8 5H2Z", "M2 3H9V5H2ZM12 6H14V9H12Z"],
  build: ["#ffcf80", "M1 6 8 1 15 6V8H14V15H10V10H6V15H2V8H1Z", "M4 6H12V8H4Z"],
  delve: ["#fbb175", "M2 1 8 5 14 1V5L8 9 2 5ZM2 7 8 11 14 7V11L8 15 2 11Z", "M2 2 8 6V7L2 3Z"],
  take: ["#ffe08d", "M8 0 10 5 16 6 12 10 13 16 8 13 3 16 4 10 0 6 6 5Z", "M8 3 9 7 4 7 7 6Z"],
  share: ["#8fe7c5", "M1 4H15V13H1ZM3 2H13V3H3Z", "M7 5H9V11H7Z"],
};
function icon(type, size = 24, tint) {
  const [color, main, glint] = shapes[type];
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("width", size);
  svg.setAttribute("height", size);
  svg.setAttribute("aria-hidden", "true");
  for (const [d, fill] of [[main, tint || color], [glint, "#fff6d2"]]) {
    const p = document.createElementNS(ns, "path");
    p.setAttribute("d", d);
    p.setAttribute("fill", fill);
    p.setAttribute("stroke", "#172534");
    p.setAttribute("stroke-width", ".55");
    svg.append(p);
  }
  return svg;
}
function el(tag, text, cls) {
  const item = document.createElement(tag);
  if (text) item.textContent = text;
  if (cls) item.className = cls;
  return item;
}
const fmt = n => n.toLocaleString();
const describe = (f, next) => {
  if (next.falls > f.falls) return "Rescue · streak resets";
  const changes = [];
  for (const [key, label] of [["depth","floor"],["ore","ore"],["food","food"],["hp","health"]]) {
    const n = next[key] - f[key];
    if (n) changes.push((n > 0 ? "+" : "−") + Math.abs(n) + " " + label + (key === "depth" && n > 1 ? "s" : ""));
  }
  return changes.join(" · ") || "Stores full";
};

let module, app, frame, scene, draft, timer, audio;
let saved = null, saveIssue = "", planning = false, sound = false;
let queue = [];
let coat = 0;
const undo = [];
function fresh(raw) {
  const ex = new WebAssembly.Instance(module).exports;
  const seed = crypto.getRandomValues(new Uint32Array(1))[0];
  const model = new WebWasmApp(ex, ex.web_init(BigInt(seed)));
  if (raw != null) {
    if (raw.length > 1024 || !/^LT[12]\|/.test(raw)) throw new Error("Invalid save");
    model.restore(raw);
    // Roc migrates old trails to LT2. Require a byte-for-byte match for
    // every original field so a malformed input never silently starts over.
    const canonical = raw.startsWith("LT1|") ? "LT2" + raw.slice(3) + "|0".repeat(7) : raw;
    if (model.snapshot() !== canonical) throw new Error("Invalid save");
  }
  return model;
}
function persist() {
  try {
    if (saveStorage().getItem(slot) !== saved)
      saveIssue = "Another tab changed this game. Download this copy before reloading.";
    if (!saveIssue) {
      const raw = app.snapshot();
      saveStorage().setItem(slot, raw);
      saved = raw;
    }
  } catch { saveIssue = "Browser storage is unavailable. Download a save before leaving."; }
  $("#autosave").textContent = saveIssue || "Cached locally · syncs on Launchpad";
}
function chime(celebrate) {
  if (!sound || !window.AudioContext) return;
  try {
    audio ??= new AudioContext();
    audio.resume().catch(() => {});
    const now = audio.currentTime;
    (celebrate ? [330, 494, 659, 988] : [294, 440]).forEach((hz, i) => {
      const tone = audio.createOscillator(), gain = audio.createGain();
      tone.frequency.value = hz;
      const t = now + i * .09;
      gain.gain.setValueAtTime(.035, t);
      gain.gain.exponentialRampToValueAtTime(.0001, t + .24);
      tone.connect(gain).connect(audio.destination);
      tone.start(t);
      tone.stop(t + .25);
    });
  } catch { sound = false; }
}

function stock(key, label, n, low) {
  const box = el("div", "", "stock" + (low ? " low" : ""));
  const detail = el("div");
  detail.append(el("b",fmt(n)), el("span",label));
  box.append(icon(key), detail);
  return box;
}
function job(key, title, symbol, description, primary, warning) {
  const button = el("button", "", "job" + (!jobs.includes(key) ? " choice" : "") +
    (primary ? " primary" : "") + (warning ? " warning" : ""));
  button.dataset.job = key;
  const top = el("span", "", "row");
  top.append(icon(symbol), document.createTextNode(title));
  button.append(top, el("span", description, "forecast"));
  button.onclick = () => choose(key);
  $("#actions").append(button);
  return button;
}
const tasks = ["", "Bring 18 food", "Bring 18 ore", "Keep 18 health", "Bring 12 food and 12 ore", "Beat the pace by 3 days"];
function needed(f, region) {
  const sets = Math.min(...f.relics);
  const counts = region == null ? f.relics : f.relics.slice(region * 3, region * 3 + 3);
  return counts.filter(n => n === sets).length;
}
function suggest(f) {
  const tip = recommend(f);
  if (f.moves[tip[0]]?.falls === f.falls) return tip;
  const safe = ["farm", "mend", "dig", "mine", "build", "delve"].find(key => f.moves[key]?.falls === f.falls);
  return safe ? [safe, "Save the crew", "This job avoids a rescue today. Check the supplies before your next move."] : tip;
}
function recommend(f) {
  if (!f.day) return ["dig", "Light the first gate", "Tap Dig down to find a path. Reach floor 3 to meet your third worker."];
  if (f.hp <= 7) return f.moves.mend
    ? ["mend", "Steady the hall", "A repair now protects your streak. Even a collapse leaves your finds safe."]
    : ["mine", "Gather repair supplies", "Mine ore, then spend 3 on repairs."];
  if (f.food < 6) return ["farm", "Feed the crew", "Each worker eats on even days. Grow food before they miss a meal."];
  if (f.moves.build) return ["build", "Raise a " + works[f.works].toLowerCase(), ["Double winter harvests.", "Mine one extra ore per miner.", "Block one damage from every quake."][f.works]];
  if (f.works < 3 && f.depth >= tiers[f.works]) {
    const need = f.food < 10 ? "farm" : "mine";
    return [need, "Build your " + works[f.works].toLowerCase(), "Save 10 food and 10 ore for a permanent village upgrade."];
  }
  if (!f.moves.dig) return ["mine", "Find a fresh seam", "Mine ore to pay for the next floor. A dig costs " + (f.depth < 3 ? 6 : 9) + " ore and a second worker brings some back."];
  if (f.moves.delve && f.hp >= 12) return ["delve", "Take the shortcut?",
    f.companion === 3 ? "Pip cushions the dive. Go two floors today or dig slowly to save ore." :
      "Dive two floors in one day or dig slowly to save health and ore."];
  return ["dig", f.goal - f.depth === 1 ? "The gate is close" : "Keep digging",
    f.stage === 1 ? "Dig to floor 3. Each button shows the result after meals and quakes." : regions[f.region][1] + " Try to reach the gate in " + f.par + " days."];
}
function blocked(f, key) {
  return {
    dig: "Needs " + (f.depth < 3 ? 6 : 9) + " ore",
    mend: f.hp === 20 ? "Full health" : "Needs 3 ore",
    delve: f.goal - f.depth < 2 ? "Needs 2 floors" : f.hp <= 3 ? "Repair first" : "Needs 18 ore",
    build: "Needs 10 food and 10 ore",
  }[key];
}
function options(f) {
  const atGate = f.depth === f.goal;
  const stop = atGate || f.find;
  const fullPlan = planning && (queue.length === 6 || f.falls > frame.falls);
  $("#village").hidden = !!stop || fullPlan;
  $("#actions").replaceChildren();
  $("#planner").hidden = !!stop && !planning;
  $("#planner").textContent = planning ? "Cancel plan" : "Plan jobs";
  $("#planner").disabled = !f.day;
  $("#sequence").hidden = !planning;
  $("#auto").disabled = queue.length > 0;
  $("#bounty").hidden = !f.task;
  $("#bounty").textContent = f.task ? (f.met ? "✓ " : "") + tasks[f.task] + " at the gate · " +
    (f.stars ? "+2 medals" : "+1 medal") : "";
  $("#undo").disabled = !undo.length || planning;
  if (planning) {
    $("#queue").textContent = queue.map(k => names[k]).join(" → ") || "Tap jobs to preview your plan.";
    $("#run").disabled = !queue.length;
    $("#clear").disabled = !queue.length;
    if (stop || fullPlan) {
      heading("Preview", "Ready to go", stop ? "Your crew will stop here for a decision." :
        f.falls > frame.falls ? "This plan ends in a rescue. Clear the plan to try again." : "All six days are planned.");
      return;
    }
  }
  if (f.find) {
    const [name, story, keep, share] = events[f.find - 1];
    const wanted = f.relics[f.find - 1] === Math.min(...f.relics);
    heading(wanted ? "Needed for your collection" : "Familiar discovery", name, story);
    job("take", keep, "take", "Keep the find · " + describe(f,f.moves.take), f.stage === 1, f.moves.take.falls > f.falls);
    job("share", share, "share", describe(f,f.moves.share));
  } else if (atGate) {
    heading("Lantern gate · +" + f.reward + (f.reward === 1 ? " medal" : " medals"), "Choose the next cave",
      (f.stage === 1 ? "A third worker joins! " : "") + "Camp here for up to 4 food and 4 health. The long route earns a bonus medal.");
    for (const key of ["left","right"]) {
      const next = f.moves[key];
      const [name, bonus] = regions[next.region];
      const missing = needed(f, next.region);
      job(key, name, key === "left" ? "dig" : "delve",
        (next.goal - f.depth) + " floors · " + (key === "left" ? "Short" : "Long") + " route. " + bonus +
          (missing ? " Still needed here · " + missing + " of 3 finds." : " Set complete here."), key === "left");
    }
  } else {
    const [suggested, title, detail] = suggest(f);
    heading(planning ? "Preview · job " + (queue.length + 1) :
      f.day ? "Next move" : "First steps · no timer", title, detail);
    const symbols = { dig:"dig", mine:"ore", farm:"food", mend:"hp", delve:"delve", build:"build" };
    for (const key of jobs) {
      if (key === "build" && (f.works === 3 || f.depth < tiers[f.works])) continue;
      if (key === "delve" && f.depth < 3) continue;
      const next = f.moves[key];
      const text = key === "build" ? "Build " + works[f.works].toLowerCase() : names[key];
      const button = job(key, text, symbols[key], next ? describe(f,next) : blocked(f,key),
        key === suggested, next?.falls > f.falls);
      button.disabled = !next;
    }
  }
}
function heading(phase, title, detail) {
  $("#phase").textContent = phase;
  $("#prompt").textContent = title;
  $("#hint").textContent = detail;
}
function draw(action = "", message = "") {
  frame = app.records();
  const f = planning ? draft.records() : frame;
  const season = ["Spring","Summer","Autumn","Winter"][Math.floor(f.day / 12) % 4];
  $("#chapter").textContent = (planning ? "Preview · " : "") + "Cave " + fmt(f.stage) + " · " + f.crew + " crew";
  $("#name").textContent = regions[f.region][0];
  $("#day").textContent = "Day " + fmt(f.day);
  $("#season").textContent = season + " · Year " + fmt(1 + Math.floor(f.day / 48));
  $("#progress").max = f.goal - f.start;
  $("#progress").value = f.depth - f.start;
  $("#distance").textContent = "Floor " + fmt(f.depth) + " / " + fmt(f.goal);
  const remaining = f.par - (f.day - f.since);
  $("#pace").textContent = f.stage === 1 && f.depth < f.goal ? "Find the gate" :
    remaining >= 0 ? "Bonus · " + remaining + (remaining === 1 ? " day left" : " days left") : "Explore freely";
  $("#stocks").replaceChildren(stock("food","Food",f.food,f.food < 6),
    stock("ore","Ore",f.ore,f.ore < 3), stock("hp","Health",f.hp,f.hp <= 7));
  const warning = f.day % 12 === 11 ? "Quake next turn. " : "";
  $("#status").textContent = warning + (message || (planning ? "Preview only. Nothing changes until you run the plan." :
    regions[f.region][1] + " · " + fmt(f.wallet) + (f.wallet === 1 ? " medal" : " medals")));
  const friend = companions[f.companion - 1];
  $("#cavern").setAttribute("aria-label", regions[f.region][0] + ", floor " + f.depth + ", " + f.crew +
    " workers" + (friend ? " with " + friend[1] + " the " + friend[2].toLowerCase() : ""));
  const available = f.moves.beacon || f.moves.garden;
  const invite = !friend && f.moves.flick;
  $("#camp").disabled = planning;
  $("#camp").classList.toggle("ready", !!(available || invite));
  $("#camp").textContent = invite ? "Camp · Pick a pal" : available ? (f.moves.beacon ? "Camp · Light star" : "Camp · Upgrade") :
    friend ? "Camp · " + friend[1] : "Camp";
  scene.render({ ...f, coat }, action);
  options(f);
  // Tools and embedded hosts need the committed position even while
  // the scene and stocks are showing a hypothetical sequence.
  document.body.dataset.stage = frame.stage;
  document.body.dataset.companion = frame.companion;
  document.body.dataset.stars = frame.stars;
  document.body.dataset.day = frame.day;
  document.body.dataset.preview = String(planning);
  document.body.dataset.state = "ready";
}
function pop(text) {
  clearTimeout(timer);
  $("#toast").hidden = !text;
  $("#toast").textContent = text || "";
  if (text) timer = setTimeout(() => { $("#toast").hidden = true; }, 2200);
}
function remember() {
  undo.push(app.snapshot());
  if (undo.length > 24) undo.shift();
}
function choose(key) {
  if (planning) {
    draft.update(1,key);
    queue.push(key);
    draw();
    return;
  }
  apply([key]);
}
function apply(keys) {
  const before = frame;
  remember();
  for (const key of keys) app.update(1,key);
  const after = app.records();
  const key = keys.at(-1);
  planning = false;
  draft = null;
  const found = after.find > 0, gate = after.depth === after.goal;
  const loss = after.falls > before.falls;
  const joined = companions.find(([id]) => id === key);
  const upgrade = crafts.find(([id]) => id === key);
  const special = joined ? joined[1] + " joined! " + joined[3] + "." :
    upgrade ? upgrade[1] + " rank " + after[key] + " · " + upgrade[3] + " per rank." :
    key === "beacon" ? "Star " + fmt(after.stars) + " lit! " + describe(before,after) : "";
  const reward = !!special || key === "take" || after.stage > before.stage || found || gate;
  const note = special || (loss ? "Rescued! Supplies restored. You kept your floors and finds." :
    key === "take" ? events[before.find - 1][0] + " added to your journal." :
    after.stage !== before.stage ? "+" + before.reward + " medals · " + regions[after.region][1] :
    after.works > before.works ? works[after.works - 1] + " built. Its benefit lasts through every cave." :
    key === "share" ? "Supplies received · " + describe(before,after) :
    keys.length > 1 ? keys.length + " jobs complete · " + describe(before,after) :
    names[key] + " · " + describe(before,after));
  draw(loss ? "rescue" : reward ? "celebrate" : key, note);
  pop(loss ? "Crew rescued" : found ? "Something glimmers…" : gate ? "Gate reached!" :
    after.works > before.works ? "Village upgraded!" : after.stage > before.stage ? "Cave " + after.stage : "");
  persist();
  chime(reward);
  if (found || gate || before.find || before.stage !== after.stage) $("#prompt").focus({preventScroll:true});
}
function plan(active) {
  planning = active;
  queue = [];
  draft = active ? fresh(app.snapshot()) : null;
  pop("");
  draw();
}
function openBook() {
  const f = frame;
  $("#summary").replaceChildren(...[fmt(f.stage - 1) + " caves cleared",fmt(f.medals) + " medals earned",
    fmt(f.streak) + " in a row",fmt(f.best) + " best streak",fmt(f.falls) + " rescues",fmt(f.treasures) + " finds"].map(s=>el("b",s)));
  if (f.depth >= 36) $("#summary").append(el("b", fmt(f.wallet) + " unspent"),
    el("b", fmt(f.stars) + (f.stars === 1 ? " star lit" : " stars lit")));
  const sets = Math.min(...f.relics);
  $("#collection").textContent = (15 - needed(f)) + " / 15 discoveries · Set " + (sets + 1);
  $("#sets").textContent = fmt(sets) + (sets === 1 ? " complete set" : " complete sets") +
    ". Find one of each treasure to complete a set. Extras count toward future sets.";
  $("#relics").replaceChildren(...f.relics.map((count,i) => {
    const item = el("div", "", count > sets ? "relic" : "relic unseen");
    item.append(icon(["take","ore","build"][i%3],30,colors[Math.floor(i/3)]),
      el("div",count ? events[i][0] + (count > 1 ? " ×" + count : "") : regions[Math.floor(i/3)][0]));
    return item;
  }));
  $("#buildings").replaceChildren(...works.map((name,i) =>
    el("li", name + " · " + (f.works > i ? "Built" : "Floor " + tiers[i] + ", 10 food and 10 ore") + ". " +
       ["Double winter harvests.", "One extra ore per miner.", "One less damage per quake."][i])));
  $("#book").showModal();
}
function previewSite(key) {
  const f = planning ? draft.records() : frame;
  const next = f.moves[key];
  const details = {
    mine: "The crew brings ore back to the hall. Spend it on digging, repairs or village works.",
    farm: "Stock the pantry. Each worker eats one food on even days. Missing a meal costs 2 health.",
    mend: "Spend 3 ore to shore up the hall against quakes. The hall holds up to 20 health.",
  };
  $("#siteTitle").textContent = names[key];
  $("#siteDescription").textContent = details[key];
  $("#siteForecast").textContent = next ? "Day " + fmt(f.day + 1) + " · " + describe(f,next) : blocked(f,key);
  const send = $("#sendJob");
  send.disabled = !next;
  send.textContent = planning ? "Add to plan" : "Send crew · 1 day";
  send.onclick = () => {
    $("#jobPreview").close();
    choose(key);
  };
  $("#jobPreview").showModal();
}
for (const site of document.querySelectorAll("[data-site]"))
  site.onclick = () => previewSite(site.dataset.site);

function sprite(id, color = coat) {
  const canvas = el("canvas");
  canvas.setAttribute("aria-hidden", "true");
  portrait(canvas, id, color);
  return canvas;
}
function orderButton(key, image, name, effect) {
  const button = el("button");
  const text = el("span");
  text.append(el("strong", name), el("span", effect));
  button.append(image, text);
  button.dataset.order = key;
  button.disabled = !frame.moves[key];
  button.onclick = () => {
    $("#campPanel").close();
    apply([key]);
  };
  return button;
}
function selectCoat(i) {
  coat = i;
  let message = uniforms[coat][0] + " · Cached locally.";
  try { saveStorage().setItem(liverySlot, String(i)); }
  catch { message = uniforms[coat][0] + " · Browser storage unavailable. Colors last for this visit."; }
  $("#coatInfo").textContent = message;
  for (const button of document.querySelectorAll("[data-coat]"))
    button.setAttribute("aria-pressed", String(button.dataset.coat === String(coat)));
  scene.render({ ...frame, coat });
}
function showBeacon(f, paused) {
  $("#beacons").hidden = f.stage < 2;
  if (f.stage < 2) return;
  const unlocked = f.depth >= 36;
  const ranks = f.garden + f.forge + f.ward;
  $("#beaconTitle").textContent = "Beacon · " + fmt(f.stars) + (f.stars === 1 ? " star" : " stars") +
    " · " + fmt(f.wallet) + (f.wallet === 1 ? " medal" : " medals") + " to spend";
  $("#beaconProgress").hidden = !unlocked;
  $("#beaconProgress").value = ranks;
  $("#upgrades").replaceChildren();
  $("#beaconInfo").textContent = !unlocked ? "Reach floor 36 to spend medals on upgrades and light your first star." :
    "Star " + fmt(f.stars + 1) + " · " + ranks + " / 3 upgrades. " +
    (paused ? "Finish the cave decision to resume crafting." :
      ranks === 3 ? "Keep your upgrades or trade all three for a star." :
      "Each rank costs 4 medals. Mix and match or improve one skill again." +
      (f.wallet < 4 ? " Earn " + (4 - f.wallet) + " more at the gates." : ""));
  $("#starInfo").textContent = !unlocked ? "" :
    (f.stars ? "Gate requests earn 2 medals. " : "Your first star doubles the reward for gate requests. ") +
    (f.stars < 5 ? "The next star adds one floor to future routes, up to five extra floors." :
      "Future routes have five extra floors. Light as many stars as you like.");
  if (!unlocked) return;
  for (const [key, name, symbol, effect] of crafts) {
    $("#upgrades").append(orderButton(key, icon(symbol, 30), name + " · Rank " + f[key], effect + " per rank"));
  }
  if (ranks === 3) {
    const next = f.moves.beacon;
    const light = orderButton("beacon", icon("take", 30), "Light star " + fmt(f.stars + 1),
      "Reset all ranks" + (next ? " · " + describe(f,next) : ""));
    light.classList.add("primary");
    $("#upgrades").append(light);
  }
}
function openCamp() {
  const f = frame;
  const paused = f.find || f.depth === f.goal;
  $("#companionInfo").textContent = f.stage === 1 ? "Reach cave 2 to invite a companion." :
    f.picked ? "Your companion stays with you. You can switch again in the next cave." :
    paused ? "Finish the cave decision to choose a companion." :
    "Invite one for free. They stay until you switch, up to once per cave. No days pass.";
  $("#companions").replaceChildren();
  if (f.stage >= 2) {
    companions.forEach(([key,name,kind,bonus],i) => {
      const button = orderButton(key, sprite(i+1), name + " · " + kind, bonus);
      button.setAttribute("aria-pressed", String(f.companion === i+1));
      $("#companions").append(button);
    });
  }
  showBeacon(f, paused);
  $("#coatInfo").textContent = "Dress the crew and change the hall flag (cached locally; syncs on Launchpad).";
  $("#liveries").replaceChildren(...uniforms.map(([name],i) => {
    const button = el("button");
    button.dataset.coat = i;
    button.setAttribute("aria-pressed", String(i === coat));
    button.append(sprite(0,i), el("strong", name));
    button.onclick = () => selectCoat(i);
    return button;
  }));
  $("#campPanel").showModal();
  $("#campPanel").scrollTop = 0;
}
$("#camp").onclick = openCamp;
$("#planner").onclick = () => plan(!planning);
$("#clear").onclick = () => plan(true);
$("#auto").onclick = () => {
  for (let i = 0; i < 6; i++) {
    const f = draft.records();
    if (f.find || f.depth === f.goal || f.falls > frame.falls) break;
    const [key] = suggest(f);
    if (!f.moves[key] || f.moves[key].falls > f.falls) break;
    draft.update(1, key);
    queue.push(key);
  }
  draw();
  if (!queue.length) $("#queue").textContent = "No safe jobs left. Pick a job to start a rescue.";
};
$("#run").onclick = () => { if (queue.length) apply(queue); };
$("#undo").onclick = () => {
  if (!undo.length || planning) return;
  app.restore(undo.pop());
  pop("");
  draw("", "Last decision undone.");
  persist();
};
$("#journal").onclick = () => app && openBook();
$("#help").onclick = () => $("#rules").showModal();
for (const b of document.querySelectorAll("[data-close]")) b.onclick = () => b.closest("dialog").close();
$("#menu").onclick = () => {
  if (!app) return;
  $("#save-info").textContent = saveIssue || (globalThis.idSaveStorage
    ? "Every decision caches locally and syncs privately to Cloudflare when signed in to Launchpad."
    : "Cached locally after every decision; syncs when signed in to Launchpad. Use a file to continue elsewhere.");
  $("#file-status").textContent = "";
  $("#settings").showModal();
};
$("#sound").onclick = () => {
  const shared = getSharedAudio();
  sound = !sound;
  if (sound) {
    audio = shared.unlock() ?? audio;
    shared.startMusic("cavern", { stage: 1, intensity: 0.18, force: true });
  } else {
    shared.stopMusic();
  }
  chime(true);
  $("#sound").textContent = sound ? "Sound on" : "Sound off";
  $("#sound").setAttribute("aria-pressed", String(sound));
};
$("#export").onclick = () => {
  const link = el("a");
  const url = URL.createObjectURL(new Blob([app.snapshot()],{type:"text/plain"}));
  link.href = url;
  link.download = "Loomdeep-stage-" + frame.stage + ".txt";
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 12000);
};
$("#import").onclick = () => $("#file").click();
function replace(model) {
  remember();
  app = model;
  $("#settings").close();
  plan(false);
  persist();
}
$("#file").onchange = async e => {
  const file = e.target.files[0];
  if (!file) return;
  e.target.value = "";
  try {
    if (file.size > 1024) throw new Error();
    const other = fresh((await file.text()).trim());
    if (confirm("Load cave " + other.records().stage + " in place of this expedition?")) replace(other);
  } catch { $("#file-status").textContent = "That file isn’t a valid Lantern Trail save. Your game is unchanged."; }
};
$("#reset").onclick = () => {
  if (confirm("Start again with a new route? Download your current save first if you want to keep it.")) replace(fresh());
};

try {
  const response = await fetch("./trail.wasm");
  if (!response.ok) throw new Error();
  module = await WebAssembly.compile(await response.arrayBuffer());
  try { saved = saveStorage().getItem(slot); } catch { saveIssue = "Storage unavailable. Use a save file."; }
  try { app = fresh(saved); }
  catch {
    app = fresh();
    saveIssue = "Could not read your old save. It was kept. Download a file to save this game.";
  }
  try {
    const selected = Number(saveStorage().getItem(liverySlot));
    if (Number.isInteger(selected) && uniforms[selected]) coat = selected;
  } catch { /* Colors still work for this visit. */ }
  scene = cavern($("#cavern"));
  $("main").hidden = false;
  $("#loading").hidden = true;
  draw();
  persist();
} catch (error) {
  document.body.dataset.state = "error";
  $("main").hidden = true;
  $("#loading").hidden = false;
  $("#loading").textContent = "The trail couldn’t load. Check your connection and reload. Your previous save is unchanged.";
  console.error(error);
}
