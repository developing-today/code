// Browser presenter driving `flock.wasm` via `WebWasmApp` on the 14-export
// wasm32 `web_*` ABI (`../roc-web-wasm/ABI.md`, `web_abi_version() -> 1`;
// distinct from the 16-export Plaza `plaza_*` ABI in `../roc-world/ABI.md`).
import { WebWasmApp } from "../roc-web-wasm/web/runtime.mjs";
import { Flock, History, parseRow } from "./flock.mjs";

const $ = id => document.getElementById(id);
const ctx = $("sky").getContext("2d", { alpha: false });
const buttons = [...document.querySelectorAll("[data-mode]")];
const hints = {
  migrate: "Ride rotating winds and cycle between gathering and spreading out.",
  scatter: "Push away from nearby birds and follow the wind.",
  regroup: "Pull toward the flock and match its heading.",
  glide: "Hold current velocities without wind or steering.",
};

let moduleBytes, guest, flock, history, rule, pending, mode;
let feedback = false, supported = false;
let running = false, ready = false, lastTime, animation;
const interval = 1000 / 30;

function draw() {
  const size = ctx.canvas.width;
  const scale = size / flock.side;
  ctx.fillStyle = "#081729";
  ctx.fillRect(0, 0, size, size);
  ctx.fillStyle = "#123044";
  for (let i = 1; i < 8; i++) {
    ctx.fillRect(i * size / 8, 0, 1, size);
    ctx.fillRect(0, i * size / 8, size, 1);
  }
  // Stamp past positions so a wrapped trajectory never spans the whole view.
  const head = flock.positions.length > 20000 ? 2 : 3;
  ctx.fillStyle = "#3987ac";
  for (let age = Math.min(history.length - 1, 7); age > 0; age--) {
    const p = history.previous(age);
    ctx.globalAlpha = (8 - age) / 10;
    const stride = head === 2 ? 10 : 2;
    for (let i = 0; i < p.length; i += stride) {
      ctx.fillRect(Math.floor(p[i] * scale), Math.floor(p[i + 1] * scale), head, head);
    }
  }
  ctx.globalAlpha = 1;
  ctx.fillStyle = "#90f5d9";
  const p = flock.positions;
  for (let i = 0; i < p.length; i += 2) {
    ctx.fillRect(Math.floor(p[i] * scale), Math.floor(p[i + 1] * scale), head, head);
  }

  $("frame").textContent = "Tick " + history.tick.toLocaleString("en-US");
  $("wind").textContent = "Wind  X " + rule.windX + "   Y " + rule.windY;
  $("save").disabled = history.tick === 0;
  $("save").textContent = history.tick ? "Save " + history.length + (history.length === 1 ? " tick" : " ticks") : "Save flight";
  for (const key of ["cohesion", "alignment", "separation"]) {
    $(key).value = rule[key];
    $(key).nextElementSibling.textContent = rule[key];
  }
}

function showMode() {
  for (const button of buttons) {
    button.setAttribute("aria-pressed", String(button.dataset.mode === (pending || mode)));
  }
  $("badge").textContent = (running ? "Flying" : "Paused") + " · " + mode;
  $("hint").textContent = pending ? "Queued " + pending + " for tick " + (Math.max(1, history.tick) + 1) + "." : hints[mode];
  $("play").textContent = running ? "Pause" : "Fly";
  $("step").disabled = !ready || running;
}

function showFeedback() {
  const button = $("feedback");
  button.disabled = !supported;
  button.setAttribute("aria-pressed", String(feedback));
  button.firstChild.nodeValue = supported ? (feedback ? "Feedback on " : "Feedback off ") : "Unavailable ";
}

function select(command) {
  if (!ready) return;
  pending = command;
  showMode();
}

function run(value) {
  cancelAnimationFrame(animation);
  running = value && ready;
  if (running) {
    lastTime = performance.now();
    animation = requestAnimationFrame(fly);
  }
  showMode();
}

function fail(error) {
  ready = running = false;
  cancelAnimationFrame(animation);
  for (const node of document.querySelectorAll("button, select")) node.disabled = true;
  $("status").textContent = "Flight stopped. " + error.message + ($("guest") ? " Reopen the original file." : " Build the Roc module and reload over HTTP.");
  $("badge").textContent = "Stopped";
}

async function reset(resume) {
  ready = running = false;
  cancelAnimationFrame(animation);
  for (const node of document.querySelectorAll("button, select")) node.disabled = true;
  try {
    guest = await WebWasmApp.instantiate(moduleBytes, 0n);
    rule = parseRow(guest.view(), 0);
    supported = guest.records()?.feedback === 1;
    feedback = false;
    mode = "migrate";
    pending = null;
    flock = new Flock(Number($("birds").value));
    history = new History(flock);
    ready = true;
    $("status").textContent = "";
    for (const node of document.querySelectorAll("button, select")) node.disabled = false;
    showFeedback();
    draw();
    run(resume);
  } catch (error) {
    fail(error);
  }
}

function tick() {
  // As in flock-lab/src/pilot.rs, the guest supplies tick zero at startup.
  if (history.tick) {
    if (history.tick > 0xffffffff) throw new Error("Reset before guest tick rollover.");
    // A preset takes this command slot. Never queue an old observation.
    const command = pending || (feedback ? flock.observation(history.tick - 1) : "step");
    guest.update(1, command);
    rule = parseRow(guest.view(), history.tick);
    if (pending) {
      mode = pending;
      pending = null;
      showMode();
    }
  }
  flock.step(rule);
  history.add(flock.positions);
}

function fly(now) {
  const elapsed = Math.floor((now - lastTime) / interval);
  if (elapsed > 0) {
    lastTime += elapsed * interval;
    try {
      for (let i = 0; i < Math.min(elapsed, 4); i++) tick();
      draw();
    } catch (error) {
      fail(error);
      return;
    }
  }
  animation = requestAnimationFrame(fly);
}

for (const button of buttons) button.onclick = () => select(button.dataset.mode);
$("feedback").onclick = () => {
  feedback = !feedback;
  showFeedback();
};
$("play").onclick = () => run(!running);
$("sky").onclick = () => $("play").click();
$("step").onclick = () => {
  try {
    tick();
    draw();
  } catch (error) {
    fail(error);
  }
};
$("reset").onclick = $("birds").onchange = () => reset(running);
$("save").onclick = () => {
  const link = document.createElement("a");
  link.download = "flight-" + history.tick + ".flock";
  link.href = URL.createObjectURL(history.recording());
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
};
document.addEventListener("keydown", event => {
  if (!ready || event.altKey || event.ctrlKey || event.metaKey || event.target.matches("select")) return;
  const key = event.key.toLowerCase();
  const command = { m: "migrate", s: "scatter", c: "regroup", g: "glide" }[key];
  if (command) select(command);
  else if (key === "f" && !event.repeat) $("feedback").click();
  else if (key === "arrowright") $("step").click();
  else if (key === "r" && !event.repeat) $("reset").click();
  else if (key === " " && !event.target.matches("button")) {
    if (!event.repeat) $("play").click();
  } else return;
  event.preventDefault();
});
document.addEventListener("visibilitychange", () => {
  if (ready && document.hidden) run(false);
});

try {
  const embedded = $("guest");
  if (embedded) {
    moduleBytes = Uint8Array.from(atob(embedded.textContent), c => c.charCodeAt(0));
  } else {
    const response = await fetch("../flock-roc/web/flock.wasm");
    if (!response.ok) throw new Error("flock.wasm returned HTTP " + response.status + ".");
    moduleBytes = await response.arrayBuffer();
  }
  if (moduleBytes.byteLength > 16 * 1024 * 1024) throw new Error("Roc module exceeds 16 MiB.");
  await reset(!document.hidden && !matchMedia("(prefers-reduced-motion: reduce)").matches);
} catch (error) {
  fail(error);
}
