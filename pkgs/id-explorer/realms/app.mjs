import { accountDialog, signOut } from "./account.mjs";

const $ = selector => document.querySelector(selector);
const world = Number(new URL(location.href).searchParams.get("world"));
const realm = Number.isInteger(world) && world >= 1 && world <= 20 ? world : 1;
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
let timer, clearNotice;
let editing = false, targeting = false;
// The guest assigns permanent seats consecutively, starting at 1.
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
  clearTimeout(clearNotice);
  $("#notice").textContent = message;
  $("#notice").classList.toggle("error", error);
  clearNotice = setTimeout(() => { $("#notice").textContent = ""; }, error ? 15000 : 5000);
}

// Draw the sector atlas once. Reuse it when zooming or updating hall positions.
const map = $("#map");
const ctx = map.getContext("2d");
const pixels = map.width;
const atlas = document.createElement("canvas");
atlas.width = atlas.height = pixels;
function drawAtlas() {
  const brush = atlas.getContext("2d");
  const palettes = [
    ["#123048", "#16415b", "#216684", "#53cbef"],
    ["#332932", "#48343a", "#825345", "#ffbf65"],
    ["#142f34", "#1e403e", "#2a6456", "#65d9a7"],
    ["#182538", "#1e3045", "#2b415a", "#526680"],
  ];
  // Deterministic flecks of crystal, moss and water on the cavern floor.
  let seed = realm;
  const random = n => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return Math.floor(seed / 4294967296 * n);
  };
  brush.fillStyle = "#0b1522";
  brush.fillRect(0, 0, pixels, pixels);
  for (let y = 0; y < pixels; y += 12) {
    for (let x = 0; x < pixels; x += 12) {
      const type = biome(x / 12 * 64, y / 12 * 64);
      const palette = palettes[type];
      brush.fillStyle = palette[0];
      brush.fillRect(x, y, 12, 12);
      brush.fillStyle = palette[1];
      brush.fillRect(x + 1, y + 1, 10, 7);
      brush.fillRect(x + 3, y + 8, 6, 2);
      brush.fillStyle = palette[2];
      brush.fillRect(x + random(8), y + random(10), 3, 1);
      if (random(3)) continue;
      brush.fillStyle = palette[3];
      if (type === 0) {
        brush.fillRect(x + 3, y + 4, 5, 1);
        brush.fillRect(x + 5, y + 6, 4, 1);
      } else if (type === 1) {
        brush.fillRect(x + 5, y + 3, 1, 5);
        brush.fillRect(x + 4, y + 4, 3, 3);
      } else {
        brush.fillRect(x + 4, y + 5, 2, 3);
        brush.fillRect(x + 7, y + 3, 1, 4);
      }
    }
  }
}
drawAtlas();

let zoom = 1, cursor = { x: 2048, y: 2048 }, center = cursor;
const point = p => [p.x, p.y].map((v, i) => Math.round(
  pixels / 2 + delta(v, i ? center.y : center.x) * pixels * zoom / size));

function mark(s) {
  const [x, y] = point(s);
  const color = s === mine ? "#80f1c6" : "#ffce7f";
  ctx.fillStyle = "#070c19";
  ctx.fillRect(x - 14, y - 9, 28, 20);
  ctx.fillRect(x - 6, y - 17, 12, 27);
  ctx.fillStyle = color;
  ctx.fillRect(x - 11, y - 6, 22, 14);
  ctx.fillRect(x - 4, y - 14, 8, 12);
  ctx.fillStyle = "#172235";
  ctx.fillRect(x - 3, y, 6, 8);
  ctx.fillRect(x - 8, y - 3, 3, 4);
  ctx.fillRect(x + 5, y - 3, 3, 4);
  if (s.id === watching) {
    ctx.strokeStyle = color;
    ctx.lineWidth = 2;
    ctx.strokeRect(x - 18, y - 21, 36, 38);
  }
}

function draw() {
  ctx.imageSmoothingEnabled = false;
  const width = pixels * zoom;
  const left = Math.round(pixels / 2 - center.x * width / size);
  const top = Math.round(pixels / 2 - center.y * width / size);
  // Repeat on both axes so courses and terrain match across the seams.
  for (const x of [left - width, left, left + width]) {
    for (const y of [top - width, top, top + width]) {
      ctx.drawImage(atlas, x, y, width, width);
    }
  }
  if (mine) {
    const [x, y] = point(mine);
    const travel = d => (d === -size / 2 ? size / 2 : d) * width / size;
    const dx = travel(delta(mine.tx, mine.x));
    const dy = travel(delta(mine.ty, mine.y));
    ctx.setLineDash([6, 5]);
    ctx.strokeStyle = "#80f1c6";
    ctx.lineWidth = 3;
    ctx.beginPath();
    for (const i of [x - width, x, x + width]) {
      for (const j of [y - width, y, y + width]) {
        ctx.moveTo(i, j);
        ctx.lineTo(i + dx, j + dy);
      }
    }
    ctx.stroke();
    ctx.setLineDash([]);
  }
  for (const s of data.sites) if (s !== mine && s.id !== watching) mark(s);
  if (mine) mark(mine);
  if (watching && watching !== mine?.id) mark(hall(watching));
  const [x, y] = point(cursor);
  ctx.fillStyle = "#fff3cf";
  for (const i of [-1, 1]) {
    ctx.fillRect(x + 22 * i - 4, y - 1, 9, 3);
    ctx.fillRect(x - 1, y + 22 * i - 4, 3, 9);
  }
  $("#coords").textContent = `${cursor.x}, ${cursor.y} · ${terrain[biome(cursor.x, cursor.y)]}`;
  $("#scale").textContent = `${size / zoom}²`;
  $("#in").disabled = zoom === 16;
  $("#out").disabled = zoom === 1;
}

function view(next, pos = cursor) {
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
  $("#site").hidden = $("#report").hidden = !s;
  $("#empty").hidden = !!s;
  if (!s) return;
  $("#site").value = s.id;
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

function draft() {
  const code = $("#plan").value.toUpperCase();
  $("#draft").textContent = code === mine.plan ? "Installed. Select a preset to preview it."
    : !$("#plan").checkValidity() ? "Use 12 instructions from the field guide."
    : "Ready to install. This program will be public.";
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
    : next ? `Next upgrade at depth ${next}. Your crew keeps working while you’re away.`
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
  $("#refresh").disabled = busy;
  $("#account").disabled = busy;
  $("#join").disabled = locked || !data || data.sites.length >= data.capacity;
  for (const button of document.querySelectorAll("#orders button, #move button, #contact button")) button.disabled = locked;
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
  const remaining = Math.max(0, Math.ceil((data.nextAt - Date.now()) / 1000));
  $("#clock").textContent = stale ? "Offline · last view"
    : !data.sites.length ? "Awaiting first hall"
    : data.behind ? `Catching up · ${data.behind} days`
    : `Next day in ${Math.floor(remaining / 60)}:${String(remaining % 60).padStart(2, "0")}`;
}

function render(next, command) {
  const external = mine && !command && data.version !== next.version;
  const changed = !data || data.me !== next.me || external;
  if (external) notify("Your orders changed elsewhere. Showing current orders. Check them before editing.", true);
  data = next;
  mine = hall(data.me);
  if (changed || !hall(watching)) watching = mine?.id || data.sites[0]?.id;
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
  $("#account").textContent = data.signedIn ? "Sign out" : "Sign in";
  $("#account").hidden = false;
  $("#welcome").hidden = !!mine;
  $("#orders").hidden = $("#neighbors").hidden = $("#seek").hidden = $("#move").hidden = $("#route").hidden = !mine;
  $("#join").textContent = data.sites.length >= data.capacity ? "Realm full"
    : data.signedIn ? "Claim a hall" : "Sign in to join";
  const option = s => new Option(`Hall #${s.id}${s === mine ? " · You" : ""}`, s.id);
  $("#site").replaceChildren(...data.sites.map(option));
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
  draw();
  clock();
  document.body.dataset.state = "ready";
}

// A sleeping tab keeps no scheduled fetch. Resume against server time on visibility.
function poll() {
  clearTimeout(timer);
  if (document.hidden || busy) return;
  const wait = stale ? 15000 : data?.behind ? 150 : data?.sites.length
    ? Math.min(60000, Math.max(5000, data.nextAt - Date.now() + 250)) : 60000;
  timer = setTimeout(() => sync(), wait);
}

async function sync(command, success) {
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
$("#link").onchange = () => { targeting = true; range(); };
$("#contact").onsubmit = e => {
  e.preventDefault();
  sync("link " + $("#link").value, "Link updated.");
};
$("#sendAid").onclick = () => sync("aid " + $("#link").value, "Aid delivered.");
$("#join").onclick = () => data.signedIn ? sync("join", "Hall claimed. Build is running.") : accountDialog();
$("#account").onclick = () => data.signedIn ? signOut().catch(e => notify(e.message, true)) : accountDialog();
$("#close").onclick = () => $("#modal").close();
$("#guide").onclick = () => $("#manual").showModal();
definitions("#opcodes", instructions);

for (let i = 1; i <= 20; i++)
  $("#world").add(new Option(i <= 16 ? `Realm ${i} · 128` : `Frontier ${i} · 256`, i));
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
setInterval(() => { if (!document.hidden) clock(); }, 1000);
sync();
