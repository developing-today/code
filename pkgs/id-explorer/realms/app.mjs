import { createMap, crest, guildColors } from "./map-art.mjs";
import { mountJourneys, journeySites } from "./journeys.mjs";
import { accountDialog } from "./account.mjs";
import { startPlayerPresence } from "../community/presence.mjs";

startPlayerPresence({ appId: "realms" });

const $ = selector => document.querySelector(selector);
const world = Number(new URL(location.href).searchParams.get("world"));
const realm = Number.isInteger(world) && world >= 1 && world <= 64 ? world : 1;
const privateMode = new URL(location.href).searchParams.get("party") === "1";
const soloVale = !privateMode && new URL(location.href).searchParams.get("vale") === "1";
let valeActive = false;
let party;
async function openAdventure(mode) {
  if (valeActive) return;
  valeActive = true;
  clearTimeout(timer);
  function exit() {
    valeActive = false;
    if (soloVale) location.assign("./?world=" + realm);
    else {
      $("#enterVale").focus();
      if (!privateMode) sync();
    }
  }
  try {
    const {enterVale} = await import("./vale-game.mjs");
    enterVale({root:$("#valeGame"), world:realm, mode, party, exit});
  } catch {
    delete document.body.dataset.vale;
    $("#valeGame").hidden = true;
    valeActive = false;
    notify("Could not load Lantern Vale. Reload to try again.", true);
  }
}
$("#enterVale").onclick = () => openAdventure(privateMode ? "party" : "cloud");
$("#enterVale").textContent = privateMode ? "Enter party town" : "Enter shared town";
$("#playVale").href = "./?world=" + realm + "&vale=1";
$("#playVale").hidden = privateMode;
$("#valeGate").hidden = privateMode;
let connected = [];
function partyRoster(online = connected) {
  connected = online;
  if (!privateMode || !mine) return;
  const root = $("#partyRoster");
  root.hidden = false;
  for (const s of data.sites.slice(0,4)) {
    let button = root.children[s.id-1];
    if (!button) {
      button = element("button", "");
      button.dataset.seat = s.id;
      button.append(element("strong", ""), element("small", ""), element("span", ""));
      button.onclick = () => {
        watching = s.id;
        inspect();
        follow(s.id);
        reveal("#inspector", "#site");
      };
      root.append(button);
    }
    const here = online.includes(s.id);
    button.dataset.online = here;
    button.children[0].textContent = "#" + s.id + (s === mine ? " · You" : s.id === 1 ? " · Host" : " · Friend");
    button.children[1].textContent = here ? "Online" : "Away";
    button.children[2].textContent = s.signal ? signals[s.signal] :
      s === mine ? s.x + ", " + s.y : distance(mine,s) + " steps";
  }
}
const api = `./api?world=${realm}`;
const size = 4096;
const presets = {
  Build: "FMFMBJMGFMPJ", Keep: "FMMGPJMF?FBJ",
  Raid: "MFSMSJFGMFPJ", Works: "FMVMBJMGFMPJ",
};
const instructions = {
  F: "Farm 5 food, 3 in autumn or 1 in winter.",
  M: "Mine 3 ore.",
  B: "Build a floor for 6 ore, rising to 9 after three floors.",
  G: "Guard for 3 ore to regain up to 4 HP when hurt.",
  S: "Spend 2 ore to deal 1 damage and erase rival slot (address + 2) modulo 12.",
  C: "Spend 1 ore to copy the next instruction into rival slot (address + 3) modulo 12.",
  P: "Patch for 2 ore to restore your plan and block writes today.",
  J: "Jump back five cells.",
  H: "Return to the worker’s starting address.",
  "?": "Skip one cell with at least 14 food.",
  O: "Skip one cell with at least 9 ore.",
  D: "Skip one cell at full health with intact memory.",
  V: "Construct the next permanent project if ready.",
  N: "Wait one day and advance.",
  ".": "Damaged cell. Executing it costs 2 HP.",
};
const terrain = ["Spring · +1 food/day", "Lode · +1 ore/day", "Refuge · +1 HP at season’s end", "Plain"];
let validator, data, mine, watching, busy = false, stale = false;
let timer;
let editing = false, targeting = false;
const hall = id => data.sites[id - 1];
const wrap = n => (n % size + size) % size;
const delta = (a, b) => wrap(a - b + size / 2) - size / 2;
const distance = (a, b) => Math.max(Math.abs(delta(a.x, b.x)), Math.abs(delta(a.y, b.y)));
const biome = (x, y) => {
  const sx = Math.floor(x / 64), sy = Math.floor(y / 64);
  return Math.min(3, (sx * 7 + sy * 11 + sx * sy + realm) % 5);
};

function element(tag, text) {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
}

function definitions(selector, entries) {
  $(selector).replaceChildren(...Object.entries(entries)
    .flatMap(([k, v]) => [element("dt", k), element("dd", v)]));
}

function notify(message, error = false) {
  const notice = $(".social[open] .feedback") || $("#notice");
  clearTimeout(notice.timer);
  notice.textContent = message;
  notice.classList.toggle("error", error);
  notice.timer = setTimeout(() => { notice.textContent = ""; }, error ? 15000 : 5000);
}

const map = $("#map");
const mapArt = createMap(map);
const updateJourneys = mountJourneys($("#journeys"), {preview(pos) {
  pick(pos, 4);
  map.scrollIntoView({block:"center"});
}});
let zoom = 1, cursor = { x: 2048, y: 2048 }, center = cursor;
function draw() {
  mapArt.draw({ data, mine, watching, zoom, center, cursor, landmarks:data ? journeySites(data) : [] });
  $("#coords").textContent = `${cursor.x}, ${cursor.y} · ${terrain[biome(cursor.x, cursor.y)]}`;
  $("#scale").textContent = `${size / zoom}²`;
  $("#in").disabled = zoom === 16;
  $("#out").disabled = zoom === 1;
}

// A public hall link opens an inspector. Watching never changes travel
// inputs and requires no persistent subscription or account identifier.
const linkedHall = Number(new URL(location.href).searchParams.get("hall"));
let following = 0;
function follow(id) {
  following = id;
  $("#follow").textContent = id ? "Unfollow" : "Follow";
  $("#follow").setAttribute("aria-pressed", String(!!id));
  if (!id) return;
  zoom = Math.max(4,zoom);
  center = hall(id);
  $("#hint").textContent = "Following hall #" + id + ". Tap the map to choose a destination instead.";
  draw();
}
$("#follow").onclick = () => {
  if (following) {
    follow(0);
    $("#hint").textContent = "Stopped following. Pick a destination or inspect another hall.";
  } else {
    follow(watching);
    reveal(".atlas", "#map");
  }
};
$("#copyHall").onclick = async () => {
  const url = new URL("./?world=" + realm + "&hall=" + watching, location.href).href;
  const field = $("#permalink input");
  const message = $("#permalink span");
  field.value = url;
  $("#permalink").hidden = false;
  message.textContent = "Public link to hall #" + watching;
  try {
    await navigator.clipboard.writeText(url);
    if (field.value === url) message.textContent = "Hall link copied";
  } catch {
    if (field.value !== url) return;
    message.textContent = "Select and copy the public hall link";
    field.select();
  }
};

function view(next, pos = cursor) {
  if (following) {
    follow(0);
    $("#hint").textContent = "Pick a destination or inspect another hall.";
  }
  zoom = Math.max(1, Math.min(16, next));
  center = zoom === 1 ? { x: 2048, y: 2048 } : pos;
  draw();
}

function pick(pos, next = zoom) {
  cursor = { x: pos.x, y: pos.y };
  if (mine) $("#hint").textContent = "Your hall is mint. Tap a destination or find a site, then Set course.";
  $("#x").value = pos.x;
  $("#y").value = pos.y;
  view(next);
}

$("#in").onclick = () => view(zoom * 2);
$("#out").onclick = () => view(zoom / 2);
$("#home").onclick = () => view(1);
$("#locate").onclick = () => pick(hall(watching), Math.max(4, zoom));
map.onclick = e => {
  const rect = map.getBoundingClientRect();
  const unit = size / zoom / rect.width;
  const pos = {
    x: wrap(center.x + Math.floor((e.clientX - rect.left - rect.width / 2) * unit)),
    y: wrap(center.y + Math.floor((e.clientY - rect.top - rect.height / 2) * unit)),
  };
  const nearest = data.sites.reduce((best, s) =>
    !best || distance(pos, s) < distance(pos, best) ? s : best, null);
  if (nearest && distance(pos, nearest) <= 12 * unit) {
    watching = nearest.id;
    inspect();
    pick(nearest);
  } else pick(pos);
};
map.onkeydown = e => {
  const step = e.shiftKey ? 64 : 1;
  const moves = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] };
  if (e.key in moves) {
    const [dx, dy] = moves[e.key];
    pick({ x: wrap(cursor.x + dx), y: wrap(cursor.y + dy) });
  } else if (e.key === "+" || e.key === "=") view(zoom * 2);
  else if (e.key === "-") view(zoom / 2);
  else return;
  e.preventDefault();
};

function inspect() {
  const s = hall(watching);
  if (following && following !== watching) {
    follow(0);
    $("#hint").textContent = "Pick a destination or follow the selected hall.";
  }
  if ($("#permalink").dataset.hall !== String(watching)) {
    $("#permalink").dataset.hall = watching;
    $("#permalink").hidden = true;
    $("#permalink input").value = "";
  }
  $("#site").hidden = $("#report").hidden = !s;
  $("#empty").hidden = !!s;
  if (!s) return;
  $("#site").value = s.id;
  badge($("#insignia"), s.crest);
  $("#affiliation").textContent = guildName(s.guild) + " · " + s.pledges + (s.pledges === 1 ? " pledge" : " pledges");
  $("#affiliation").style.color = guildColors[s.guild];
  $("#beacon").textContent = signalText(s);
  $("#beacon").classList.toggle("lit", !!s.signal);
  $("#interact").hidden = !mine || s === mine;
  $("#location").textContent = `${s.x}, ${s.y} · ${terrain[biome(s.x, s.y)].split(" · ")[0]}`;
  definitions("#stats", {
    Depth: s.depth, Health: `${s.hp}/20`, Food: s.food,
    Ore: s.ore, Aid: s.aid, Falls: s.falls,
  });
  const works = ["No works", "Cellar", "Cellar + mill", "Cellar + mill + pillars"][s.works];
  const target = s.link ? `Link #${s.link}` : "Local loop";
  $("#state").textContent = `${works} · ${target}`;
  $("#crew").textContent = `${s.crew} workers`;
  const workers = ["a", "b", "c"].slice(0, s.crew);
  const cells = [...s.ram].map((op, i) => {
    const cell = element("div", op);
    cell.title = `${i} · ${instructions[op]}`;
    const names = workers.filter(w => s[w] === i).join("").toUpperCase();
    cell.classList.toggle("marked", !!names);
    cell.classList.toggle("changed", op !== s.plan[i]);
    cell.append(element("small", names));
    return cell;
  });
  $("#ram").replaceChildren(...cells);
  $("#code").textContent = s.plan;
  $("#workers").textContent = "Next addresses · " +
    workers.map(w => w.toUpperCase() + " " + s[w]).join(" / ");
}

const colors = ["Mint", "Amber", "Blue", "Rose", "Violet", "Coral", "Lime", "Ice"];
const symbols = ["Gem", "Crown", "Tree", "Moon", "Sun", "Tower", "Waves", "Wing"];
const signals = ["Quiet", "Request aid", "Offering supplies", "Rally here", "Share plan"];
const guildName = id => id ? "Guild " + id + " · " + colors[id - 1] : "Independent";
const selectedCrest = () => Number($("#palette").value) * 8 + Number($("#symbol").value);
const pageSize = 6;
let guildId = 1, page = 0;

function badge(canvas, value) {
  if (canvas.dataset.crest === String(value)) return;
  crest(canvas, value);
  canvas.dataset.crest = value;
  canvas.setAttribute("aria-label", colors[Math.floor(value / 8)] + " " + symbols[value % 8]);
}

function signalText(s) {
  if (!s.signal) return "Quiet";
  const days = s.signalUntil - data.day;
  return signals[s.signal] + " · " + days + (days === 1 ? " day left" : " days left");
}

function openDialog(selector) {
  const dialog = $(selector);
  dialog.querySelector(".feedback").textContent = "";
  dialog.showModal();
  dialog.scrollTop = 0;
}

for (const button of document.querySelectorAll("[data-close]"))
  button.onclick = () => button.closest("dialog").close();
colors.forEach((name, i) => $("#palette").add(new Option(name, i)));
symbols.forEach((name, i) => $("#symbol").add(new Option(name, i)));
signals.forEach((name, i) => {
  $("#signal").add(new Option(name, i));
  if (i) $("#hallFilter").add(new Option(name, i));
});
$("#hallGuild").add(new Option(guildName(0), 0));
for (let id = 1; id <= 8; id++) {
  $("#hallGuild").add(new Option(guildName(id), id));
  const tile = element("button", "");
  tile.dataset.guild = id;
  const icon = element("canvas", "");
  icon.className = "badge";
  icon.setAttribute("aria-hidden", "true");
  badge(icon, (id - 1) * 9);
  const label = element("span", guildName(id));
  label.append(element("small", ""));
  tile.append(icon, label);
  tile.onclick = () => {
    guildId = id;
    showGuild();
    controls();
  };
  $("#guildTiles").append(tile);
}

function showGuild() {
  const counts = Array(9).fill(0);
  for (const s of data.sites) counts[s.guild]++;
  for (const tile of $("#guildTiles").children) {
    const id = Number(tile.dataset.guild);
    const level = data.guilds[id - 1].level;
    tile.querySelector("small").textContent =
      "Lv " + level + " · " + counts[id] + (counts[id] === 1 ? " hall" : " halls");
    tile.setAttribute("aria-pressed", String(id === guildId));
  }
  const g = data.guilds[guildId - 1];
  const joined = mine?.guild === g.id;
  $("#guildName").textContent = guildName(g.id) + " · Lv " + g.level;
  $("#pledgeCount").textContent = g.progress + " / " + g.goal;
  $("#guildProgress").max = g.goal;
  $("#guildProgress").value = g.progress;
  const bonus = ["+1 food every sixth day", "+1 ore every sixth day", "+1 health every twelfth day"][g.level];
  $("#guildReward").textContent = "At level " + (g.level + 1) + " · Supply drop" + (bonus ? " and " + bonus : "") + ".";
  $("#joinGuild").hidden = !mine;
  $("#joinGuild").textContent = joined ? "Leave guild" : mine?.guild ? "Switch guild" : "Join guild";
  $("#joinGuild").classList.toggle("primary", !joined);
  $("#guildStatus").textContent = !mine ? "Claim a hall to join a guild."
    : (joined ? "Joined" : guildName(mine.guild)) + " · " + (mine.guildAt > data.day
      ? "You can change guilds on day " + mine.guildAt + "."
      : "Each change starts a 12-day wait.");
  $("#contribute").hidden = !joined;
  if (joined) {
    $("#pledgeStatus").textContent = "Your lifetime pledges · " + mine.pledges + ". " +
      (mine.pledgeAt > data.day ? "Pledge again on day " + mine.pledgeAt + "."
        : mine.food < 4 || mine.ore < 4 ? "Store 4 food and 4 ore to pledge."
        : "One pledge available today. You have " + mine.food + " food and " + mine.ore + " ore.");
  }
}

$("#guilds").onclick = () => {
  guildId = mine?.guild || 1;
  showGuild();
  openDialog("#guildHall");
  controls();
};
$("#joinGuild").onclick = () => {
  const next = mine.guild === guildId ? 0 : guildId;
  sync("guild " + next, next ? "Joined " + guildName(next) + "." : "Left the guild.");
};
$("#pledge").onclick = () => sync("pledge", "Pledge delivered.");
$("#guildMembers").onclick = () => {
  $("#guildHall").close();
  $("#hallGuild").value = guildId;
  $("#hallFilter").value = $("#hallSearch").value = "";
  page = 0;
  openRoster();
};

function resetBanner() {
  $("#palette").value = Math.floor(mine.crest / 8);
  $("#symbol").value = mine.crest % 8;
  $("#signal").value = mine.signal;
}
$("#banner").onclick = () => {
  resetBanner();
  openDialog("#heraldry");
  controls();
};
$("#palette").onchange = $("#symbol").onchange = $("#signal").onchange = () => controls();
$("#saveCrest").onclick = () => sync("crest " + selectedCrest(), "New crest raised.");
$("#sendSignal").onclick = () => {
  const next = Number($("#signal").value);
  sync("signal " + next, next ? "Signal sent to the realm." : "Signal cleared.");
};

function socialControls(locked) {
  if ($("#guildHall").open) {
    $("#joinGuild").disabled = locked || !mine || mine.guildAt > data.day;
    $("#pledge").disabled = locked || mine?.guild !== guildId || mine.pledgeAt > data.day ||
      mine.food < 4 || mine.ore < 4;
  }
  if ($("#heraldry").open && mine) {
    badge($("#crestPreview"), selectedCrest());
    $("#signalNow").textContent = "Current · " + signalText(mine);
    $("#saveCrest").disabled = locked || selectedCrest() === mine.crest;
    const next = Number($("#signal").value);
    $("#sendSignal").disabled = locked || (!next && !mine.signal);
    $("#sendSignal").textContent = !next ? "Clear signal" : next === mine.signal ? "Renew signal" : "Send signal";
  }
}

function roster() {
  const origin = mine || cursor;
  const search = $("#hallSearch").value.trim().replace(/^#/, "");
  const guild = $("#hallGuild").value, signal = $("#hallFilter").value, sort = $("#hallSort").value;
  const rank = s => sort === "near" ? distance(s, origin) : sort === "id" ? s.id : -s[sort];
  const rows = data.sites.filter(s =>
    (!search || String(s.id).startsWith(search)) &&
    (!guild || s.guild === Number(guild)) &&
    (!signal || (signal === "*" ? s.signal : s.signal === Number(signal))));
  rows.sort((a, b) => Number(b.id === Number(search)) - Number(a.id === Number(search)) ||
    rank(a) - rank(b) || a.id - b.id);
  const pages = Math.ceil(rows.length / pageSize);
  page = Math.max(0, Math.min(pages - 1, page));
  const start = page * pageSize;
  const visible = rows.slice(start, start + pageSize);
  $("#prevPage").disabled = page === 0;
  $("#nextPage").disabled = page + 1 >= pages;
  $("#pageCount").textContent = rows.length ? (start + 1) + "–" + (start + visible.length) + " of " + rows.length : "0 halls";
  $("#distances").textContent = mine ? "Steps from your hall · Give aid within 128 steps."
    : "Steps from the map cursor · Choose a hall to inspect.";
  // Keep keyboard focus on the same hall across realm updates.
  const focused = document.activeElement?.dataset.hall;
  $("#hallRows").replaceChildren(...visible.map(s => {
    const button = element("button", "");
    button.dataset.hall = s.id;
    const icon = element("canvas", "");
    icon.className = "badge";
    icon.setAttribute("aria-hidden", "true");
    badge(icon, s.crest);
    const info = element("span", "#" + s.id + (mine === s ? " · You" : "") + " · " + guildName(s.guild));
    const status = element("small", s.signal ? signals[s.signal] : s.x + ", " + s.y);
    status.classList.toggle("lit", !!s.signal);
    info.append(status);
    const offset = element("span", distance(s, origin) + " steps");
    offset.className = "offset";
    const detail = sort === "aid" ? "Aid " + s.aid : sort === "pledges" ? "Pledges " + s.pledges : "Depth " + s.depth;
    offset.append(element("small", detail));
    button.append(icon, info, offset);
    return button;
  }));
  if (focused) $('[data-hall="' + focused + '"]')?.focus({ preventScroll: true });
  if (!rows.length) $("#hallRows").append(element("p", data.sites.length ?
    "No matches. Try a different guild, signal or hall number." : "This realm awaits its first hall."));
}

function openRoster() {
  roster();
  openDialog("#roster");
}

function reveal(section, control) {
  $(control).focus({ preventScroll: true });
  $(section).scrollIntoView({ block: "center" });
}

$("#directory").onclick = openRoster;
$("#hallGuild").onchange = $("#hallFilter").onchange = $("#hallSort").onchange = $("#hallSearch").oninput = () => {
  page = 0;
  roster();
};
$("#prevPage").onclick = () => { page--; roster(); };
$("#nextPage").onclick = () => { page++; roster(); };
$("#hallRows").onclick = e => {
  const button = e.target.closest("button");
  if (!button) return;
  watching = Number(button.dataset.hall);
  $("#roster").close();
  inspect();
  draw();
  reveal("#inspector", "#site");
};
$("#visit").onclick = () => {
  const s = hall(watching);
  pick(s, Math.max(zoom, 4));
  const days = Math.ceil(distance(mine, s) / 32);
  $("#hint").textContent = "To hall #" + s.id + " · " + (days ? days + (days === 1 ? " day" : " days")
    : "Already here") + ". Set course to travel to these coordinates.";
  reveal("#move", "#move button");
};
$("#assist").onclick = () => {
  $("#link").value = watching;
  targeting = true;
  range();
  reveal("#neighbors", "#link");
};
$("#copyPlan").onclick = () => {
  $("#advanced").open = true;
  $("#plan").value = hall(watching).plan;
  step = 0;
  editing = true;
  draft();
  reveal("#advanced", "#plan");
};

function social(changed) {
  $("#social").hidden = false;
  $("#banner").hidden = !mine;
  $("#membership").textContent = mine?.guild ? colors[mine.guild - 1] + " · Lv " + data.guilds[mine.guild - 1].level : "Team up";
  const active = data.sites.filter(s => s.signal).length;
  $("#activeCount").textContent = active + (active === 1 ? " signal" : " signals");
  if (mine) {
    badge($("#crestNow"), mine.crest);
    $("#broadcast").textContent = mine.signal ? "Signaling" : "Customize";
    if (changed && $("#heraldry").open) resetBanner();
  } else if ($("#heraldry").open) $("#heraldry").close();
  if ($("#guildHall").open) showGuild();
  if ($("#roster").open) roster();
}

function range() {
  if (!mine) return;
  const target = hall(Number($("#link").value));
  const nearby = target && distance(mine, target) <= 128;
  const sent = mine.aidAt > data.day;
  const stocked = mine.food >= 5 && mine.ore >= 5;
  const room = target && target.food <= 43 && target.ore <= 43;
  $("#range").textContent = !target ? "Choose a hall within 128 steps to give aid. Set a link to enable Raid."
    : !nearby ? "Out of range. Move within 128 steps on each axis for a live link or aid."
    : sent ? "Aid sent today. You can give again tomorrow."
    : !stocked ? "In range. Stock at least 5 food and 5 ore to give aid."
    : !room ? "In range. The recipient needs space for 5 food and 5 ore."
    : "In range. Link to read and write code, or give aid without linking.";
  $("#sendAid").disabled = busy || stale || !!data.behind || !nearby || sent || !stocked || !room;
}

// Editing a step or copying a neighbor only changes the local preview.
// Both editors share the input's validation and the explicit Install action.
const jobs = {
  F: "Farm", M: "Mine", B: "Build", G: "Guard", S: "Strike", C: "Copy",
  P: "Patch", J: "Jump", H: "Return home", "?": "Check food",
  O: "Check ore", D: "Check health", V: "Upgrade", N: "Wait",
};
let step = 0;
for (const [op, label] of Object.entries(jobs)) $("#instruction").add(new Option(op + " · " + label, op));
for (let i = 0; i < 12; i++) {
  const button = element("button", "");
  button.type = "button";
  button.append(element("small", i), element("strong", ""));
  button.onclick = () => { step = i; draft(); };
  $("#slots").append(button);
}
$("#instruction").onchange = () => {
  const code = $("#plan").value.toUpperCase();
  $("#plan").value = code.slice(0, step) + $("#instruction").value + code.slice(step + 1);
  editing = true;
  draft();
};
$("#restorePlan").onclick = () => {
  $("#plan").value = mine.plan;
  editing = false;
  draft();
};

function draft() {
  const code = $("#plan").value.toUpperCase();
  const valid = $("#plan").checkValidity() && code.length === 12;
  $("#draft").textContent = code === mine.plan ? "Installed. Choose a preset or edit a step to preview a change."
    : !valid ? "Use 12 instructions from the field guide or reset to your installed plan."
    : "Preview only. Install to share these orders with this world and put them to work.";
  $("#slots").hidden = $("#instruction").hidden = $("#stepTitle").hidden = $("#explainStep").hidden = !valid;
  if (!valid) return;
  Array.from($("#slots").children).forEach((button, i) => {
    button.lastChild.textContent = code[i];
    button.setAttribute("aria-label", "Step " + i + " · " + jobs[code[i]]);
    button.setAttribute("aria-pressed", String(step === i));
    button.classList.toggle("edited", code[i] !== mine.plan[i]);
  });
  $("#stepTitle").textContent = "Step " + step;
  $("#instruction").value = code[step];
  $("#explainStep").textContent = instructions[code[step]];
}

// Goals use the hall's current status, so every device sees the same
// challenge after a reconnect. No deadline, streak penalty or separate save.
function challenge() {
  if (mine.depth < 3) return [
    "Recruit a third worker", mine.depth, 3,
    "Build normally digs the first floor on day 5. Each floor costs 6 ore. A third worker joins at depth 3.",
  ];
  const season = Math.floor(data.day / 12) % 7;
  if (season === 0 || season === 2 || season === 5) {
    const type = season === 0 ? 0 : season === 2 ? 1 : 2;
    const name = ["Spring", "Lode", "Refuge"][type];
    return [
      ["Reach fresh water", "Settle on a rich vein", "Shelter from quakes"][type],
      Number(biome(mine.x, mine.y) === type), 1,
      `Tap ${name} under the map to preview a destination, then Set course.`,
    ];
  }
  if (season === 1) return ["Stock the pantry", mine.food, 24, "Use Build and live near a spring to store 24 food."];
  if (season === 3) return ["Mend the walls", mine.hp, 20, "Keep uses 3 ore to restore up to 4 health when a worker repairs the hall."];
  if (season === 4 && (mine.aidAt > data.day || data.sites.some(s => s !== mine && distance(mine, s) <= 128 && s.food <= 43 && s.ore <= 43)))
    return ["Deliver supplies today", Number(mine.aidAt > data.day), 1, "Choose a nearby hall in Neighbors and give 5 food and 5 ore."];
  if (season === 6 && mine.depth >= 6)
    return ["Raise permanent upgrades", mine.works, mine.depth >= 36 ? 3 : mine.depth >= 18 ? 2 : 1, "Use Works with 10 food and 10 ore in store."];
  return ["Fill the ore bin", mine.ore, 18, "Move to a lode for one extra ore a day. Try Keep to save ore between repairs."];
}

function coach() {
  const name = Object.keys(presets).find(key => presets[key] === mine.plan);
  $("#own").textContent = `Your hall #${mine.id} · ${name || "Custom"}`;
  $("#stock").textContent = `Depth ${mine.depth} · ${mine.hp}/20 health · ${mine.food} food · ${mine.ore} ore`;
  const [title, value, target, tip] = challenge();
  const met = value >= target;
  const turns = 12 - data.day % 12;
  $("#questWhen").textContent = mine.depth < 3 ? "First goal" : `Goal · ${turns} turn${turns === 1 ? "" : "s"} left`;
  $("#mission").classList.toggle("met", met);
  $("#questTitle").textContent = title;
  $("#questCount").textContent = met ? "Met ✓" : `${value} / ${target}`;
  $("#questProgress").max = target;
  $("#questProgress").value = value;
  $("#questHint").textContent = met ? "Goal met. Keep it up until the season turns or explore another corner of the map." : tip;
  const next = [6, 18, 36][mine.works];
  $("#advice").textContent = mine.food < mine.crew * 2 ? "Food is low. Use Build near a spring to avoid missed meals."
    : mine.ram !== mine.plan ? "Your orders are damaged. Keep can patch them with 2 ore. Check your style again after repairs."
    : mine.hp <= 8 ? "Weak walls. Try Keep for repairs. A refuge restores 1 health at season’s end."
    : mine.link && distance(mine, hall(mine.link)) > 128 ? "Your linked hall is out of range. Move closer to reconnect."
    : next && mine.depth >= next ? "Your hall is deep enough for an upgrade. Choose Works and save 10 food and 10 ore."
    : next ? `Next upgrade at depth ${next}. ` + (privateMode ? "Your crew works each day the host advances." : "Your crew keeps working while you’re away.")
    : "All upgrades built. Keep digging or deliver supplies to advance your realm’s era.";
  for (const button of $("#styles").children)
    button.setAttribute("aria-pressed", String(button.dataset.style === name));
}

// Choose the closest matching sector center, including across map seams.
// This only previews the trip. The explicit Set course submits the order.
$("#seek").onclick = e => {
  if (!mine || !e.target.matches("button")) return;
  const type = Number(e.target.dataset.site);
  let aim = mine;
  if (biome(mine.x, mine.y) !== type) {
    let best = Infinity;
    for (let x = 32; x < size; x += 64) for (let y = 32; y < size; y += 64) {
      if (biome(x, y) !== type) continue;
      const steps = distance(mine, { x, y });
      if (steps < best) {
        best = steps;
        aim = { x, y };
      }
    }
  }
  pick(aim, 4);
  const days = Math.ceil(distance(mine, aim) / 32);
  $("#hint").textContent = days ? `Trip takes ${days} game day${days === 1 ? "" : "s"}. Tap Set course to go.`
    : "You’re already here. Set course to stay put if your hall is moving.";
};

$("#styles").onclick = e => {
  const button = e.target.closest("button");
  if (!button || button.disabled) return;
  const style = button.dataset.style;
  sync(presets[style], `${style} selected. Your crew acts next game day.`);
};

function controls() {
  const locked = busy || stale || !!data?.behind;
  socialControls(locked);
  $("#refresh").disabled = busy;
  $("#account").disabled = busy;
  $("#join").disabled = locked || !data || data.sites.length >= data.capacity;
  for (const button of document.querySelectorAll("#orders button, #move button, #contact button")) button.disabled = locked;
  $("#instruction").disabled = locked;
  if (mine) {
    const linked = hall(mine.link);
    const inRange = linked && distance(mine, linked) <= 128;
    for (const button of $("#styles").children) {
      const style = button.dataset.style;
      button.disabled = locked || presets[style] === mine.plan || (style === "Raid" && !inRange);
    }
  }
  range();
}

function clock() {
  if (!data) return;
  if (privateMode) {
    $("#clock").textContent = document.body.dataset.state === "disconnected"
      ? "Disconnected" : data.me === 1 ? "Host clock" : "On host time";
    return;
  }
  const remaining = Math.max(0, Math.ceil((data.nextAt - Date.now()) / 1000));
  $("#clock").textContent = stale ? "Offline · last view"
    : !data.sites.length ? "Awaiting first hall"
    : data.behind ? `Catching up · ${data.behind} days`
    : `Next day in ${Math.floor(remaining / 60)}:${String(remaining % 60).padStart(2, "0")}`;
}

function render(next, command) {
  const first = !data;
  const external = mine && !command && data.version !== next.version;
  const changed = !data || data.me !== next.me || external;
  if (external) notify("Your orders changed elsewhere. Showing current orders. Check them before editing.", true);
  const rebuild = changed || data.sites.length !== next.sites.length;
  data = { ...next, world: realm };
  mine = hall(data.me);
  $("#valeGate").hidden = privateMode && !mine;
  $("#enterVale").hidden = !mine;
  if (changed || !hall(watching)) watching = mine?.id || data.sites[0]?.id;
  const invited = first && hall(linkedHall);
  if (invited) watching = invited.id;
  const season = ["Spring", "Summer", "Autumn", "Winter"][Math.floor(data.day % 48 / 12)];
  $("#season").textContent = `${season} · Y${1 + Math.floor(data.day / 48)}`;
  $("#day").textContent = `Day ${data.day}`;
  $("#count").textContent = `${data.sites.length}/${data.capacity}`;
  const eras = Math.floor(data.progress / data.goal);
  $("#score").textContent = `${data.progress % data.goal} / ${data.goal}`;
  $("#era").textContent = `Era ${eras + 1} · ${data.progress.toLocaleString()} shared depth + aid`;
  $("#history").replaceChildren(...data.history.map(entry =>
    element("li", "By day " + entry.day + " · " + entry.event)));
  $("#chronicle").hidden = !data.history.length;
  $("#goal progress").max = data.goal;
  $("#goal progress").value = data.progress % data.goal;

  $("#terms").textContent = data.sites.length >= data.capacity && !mine
    ? "This realm is full. Choose another realm above to claim a hall."
    : "Claim one permanent hall in this realm. Its location and orders are public.";
  $("#account").textContent = data.signedIn ? "Profile" : "Sign in";
  $("#account").hidden = privateMode;
  $("#welcome").hidden = !!mine;
  $("#orders").hidden = $("#neighbors").hidden = $("#seek").hidden = $("#move").hidden = $("#route").hidden = !mine;
  $("#join").textContent = data.sites.length >= data.capacity ? "Realm full"
    : data.signedIn ? "Claim a hall" : "Sign in to join";
  const option = s => new Option(`Hall #${s.id}${s === mine ? " · You" : ""}`, s.id);
  if (rebuild) $("#site").replaceChildren(...data.sites.map(option));
  updateJourneys(data, mine);
  partyRoster();
  social(changed);
  inspect();
  if (mine) {
    coach();
    $("#route").textContent = mine.tx === mine.x && mine.ty === mine.y
      ? `At rest · ${mine.x}, ${mine.y}`
      : `En route · ${mine.x}, ${mine.y} → ${mine.tx}, ${mine.ty}`;
    if (changed || command === $("#plan").value.toUpperCase()) editing = false;
    if (!editing) $("#plan").value = mine.plan;
    draft();
    if (changed || command === "link " + $("#link").value) targeting = false;
    const target = targeting ? $("#link").value : mine.link;
    const neighbors = data.sites.filter(s => s !== mine)
      .map(s => ({ id: s.id, steps: distance(mine, s) }))
      .sort((a, b) => a.steps - b.steps || a.id - b.id);
    $("#link").replaceChildren(new Option("Local loop", 0), ...neighbors.map(({id, steps}) =>
      new Option(`#${id} · ${steps} steps`, id)));
    $("#nearest").hidden = !neighbors.length;
    $("#link").value = target;
    if (changed) pick({ x: mine.tx, y: mine.ty });
  }
  $(".atlas").hidden = $(".stack").hidden = false;
  $(".ledger").hidden = $(".layout").hidden = false;
  if (invited) {
    follow(invited.id);
    reveal("#inspector","#site");
  } else {
    if (following) center = hall(following);
    draw();
  }
  clock();
  document.body.dataset.state = "ready";
}

// A sleeping tab keeps no scheduled fetch. Resume against server time on visibility.
function poll() {
  clearTimeout(timer);
  if (document.hidden || busy) return;
  const wait = stale ? 15000 : data?.behind ? 150 : data?.sites.length
    ? Math.min(15000, Math.max(5000, data.nextAt - Date.now() + 250)) : 60000;
  timer = setTimeout(() => sync(), wait);
}

async function sync(command, success) {
  if (soloVale || valeActive) return;
  if (privateMode) {
    if (command && !stale && !busy) party?.play(command, success);
    return;
  }
  if (busy || (command && (stale || data.behind))) return;
  busy = true;
  clearTimeout(timer);
  controls();
  let conflict = false;
  try {
    const options = { cache: "no-store", signal: AbortSignal.timeout(20000) };
    if (command) Object.assign(options, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ command, version: command === "join" ? 0 : data.version }),
    });
    const progress = !command && data?.behind > 0 && !!validator;
    if (!command && data && validator)
      options.headers = { "If-None-Match": validator };
    const response = await fetch(progress ? api + "&progress=1" : api, options);
    if (!command && response.status === 304 && data && validator) {
      stale = false;
      clock();
      return;
    }
    conflict = !!command && response.status === 409;
    const value = await response.json();
    if (progress && response.status === 202) {
      if (!Number.isSafeInteger(value.behind) || value.behind < 1 || typeof value.nextTag !== "string")
        throw new Error("Invalid recovery status.");
      // Keep the last complete map and all orders locked until caught up.
      data.behind = value.behind;
      validator = value.nextTag;
      stale = false;
      clock();
      return;
    }
    if (!response.ok) {
      if (!command) throw new Error(value.error || "Realm unavailable.");
      notify(conflict ? "The realm changed. Refreshing now. Check the new state before retrying." :
        value.error || "Order refused.", true);
      return;
    }
    stale = false;
    validator = undefined;
    render(value, command);
    validator = response.headers.get("ETag");
    if (success) notify(command?.length === 12 && !command.includes(" ") && mine.plan !== command ?
      "Installed in healthy cells. Patch damaged cells before changing them." : success);
  } catch {
    stale = true;
    if (!data) {
      document.body.dataset.state = "error";
      $("#clock").textContent = "Unavailable";
      $("#welcome").hidden = false;
      $(".layout").hidden = false;
      $(".atlas").hidden = $(".stack").hidden = true;
      $("#terms").textContent = "The shared world is unavailable. You can still play Lantern Trail below.";
    } else clock();
    notify(command ? "Could not verify that order. Refresh to check its effect before retrying."
      : "Could not reach the realm. Use refresh to try again.", true);
  } finally {
    busy = false;
    controls();
    if (conflict && !document.hidden) sync();
    else poll();
  }
}

$("#site").onchange = e => {
  watching = Number(e.target.value);
  inspect();
  draw();
};
$("#move").onsubmit = e => {
  e.preventDefault();
  const x = $("#x").valueAsNumber, y = $("#y").valueAsNumber;
  pick({ x, y });
  sync(`go ${x} ${y}`, "Course set.");
};
$("#plan").oninput = () => { editing = true; draft(); };
$("#presets").onclick = e => {
  if (!e.target.matches("button")) return;
  $("#plan").value = presets[e.target.textContent];
  editing = true;
  draft();
};
$("#edit").onsubmit = e => {
  e.preventDefault();
  sync($("#plan").value.toUpperCase(), "Program installed.");
};
$("#link").onchange = () => { targeting = true; range(); };
$("#contact").onsubmit = e => {
  e.preventDefault();
  sync("link " + $("#link").value, "Link updated.");
};
$("#nearest").onclick = () => {
  const list = $("#link");
  if (!mine || list.options.length < 2) return;
  list.selectedIndex = 1;
  targeting = true;
  watching = Number(list.value);
  inspect();
  pick(hall(watching), 4);
  range();
  notify(`Viewing #${watching}. Choose Set link or give aid when ready.`);
};
$("#sendAid").onclick = () => sync("aid " + $("#link").value, "Aid delivered.");
$("#join").onclick = () => data.signedIn ? sync("join", "Hall claimed. Build is running.") : accountDialog();
$("#account").onclick = () => data.signedIn ? location.assign("/try/community/") : accountDialog();
$("#close").onclick = () => $("#modal").close();
$("#guide").onclick = () => $("#manual").showModal();
definitions("#opcodes", instructions);

for (let i = 1; i <= 64; i++) $("#world").add(new Option((i <= 16 ? "Realm " : "Frontier ") + i, i));
$("#world").value = realm;
$("#world").onchange = e => { location.href = "./?world=" + e.target.value; };
$("#share").onclick = async () => {
  const url = new URL("./?world=" + realm, location.href).href;
  try {
    await navigator.clipboard.writeText(url);
    notify("Public realm link copied.");
  } catch {
    notify(url);
  }
};
$("#refresh").onclick = () => sync();
document.addEventListener("visibilitychange", () => {
  if (document.hidden) clearTimeout(timer);
  else sync();
});
if (privateMode) {
  for (const id of ["world","privateWorld","share","refresh","copyHall"]) $("#" + id).hidden = true;
  $("#publicRealm").hidden = false;
  // Keep the host and its live connections open during a side trip.
  for (const link of document.querySelectorAll("a[href]")) {
    if (link.id === "publicRealm") continue;
    link.target = "_blank";
    link.rel = "noopener";
  }
  try {
    const {setupParty} = await import("./party.mjs");
    party = setupParty({world:realm, notify, presence:partyRoster, show(next, command) {
      render(next, command);
      controls();
    }, lock(value) {
      busy = value;
      controls();
    }});
  } catch {
    document.body.dataset.state = "error";
    notify("Could not load private play. Reload or choose Public realms.", true);
  }
} else if (soloVale) {
  await openAdventure("solo");
} else {
  $("#privateWorld").href = "./?world=" + realm + "&party=1";
  setInterval(() => { if (!document.hidden) clock(); }, 1000);
  sync();
}
