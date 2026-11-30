import {
  WebWasmApp,
  encodeKeyEvent,
  parseTickIntervals,
  parseView,
  wantsPlayers,
} from "./runtime.mjs";
import { renderPlainText, renderScreen } from "./renderer.mjs";

const GAMES = [
  {
    id: "chess",
    name: "Chess",
    wasm: "./apps/chess-web.wasm",
    subtitle: "Full chess rules against a deliberately weak 1-ply AI (or 2-player hot-seat).",
    controls:
      "Arrow keys / WASD move cursor. Enter or Space selects a piece and confirms a move. Left/Right chooses promotion piece. R or Enter restarts after game over.",
    seats: ["White (P1)", "Black (P2)"],
  },
  {
    id: "checkers",
    name: "Checkers",
    wasm: "./apps/checkers-web.wasm",
    subtitle: "English draughts with forced captures and multi-jumps vs weak AI (or 2P hot-seat).",
    controls:
      "Arrow keys / WASD move cursor. Enter or Space selects a piece and confirms landing square. R or Enter restarts after game over.",
    seats: ["Red (P1)", "Black (P2)"],
  },
  {
    id: "space-invaders",
    name: "Space Invaders",
    wasm: "./apps/space-invaders-web.wasm",
    subtitle: "4×8 alien formation on a 40×20 field, driven by host `time.tick` events.",
    controls:
      "Left/Right arrows or A/D move ship. Space or Up fires. Enter or R starts next wave / retries.",
  },
  {
    id: "tic-tac-toe",
    name: "Tic-Tac-Toe",
    wasm: "./apps/tic-tac-toe-web.wasm",
    subtitle: "Two-player 3×3 board; ply parity alternates X and O.",
    controls: "Click any square on the board or press digits 0–8.",
  },
];

const tabsEl = document.getElementById("game-tabs");
const titleEl = document.getElementById("game-title");
const subtitleEl = document.getElementById("game-subtitle");
const controlsEl = document.getElementById("game-controls");
const screenHost = document.getElementById("screen-host");
const recordsEl = document.getElementById("records-view");
const wantsEl = document.getElementById("wants-view");
const metaEl = document.getElementById("module-meta");
const statusEl = document.getElementById("status-line");

const seatControlsEl = document.getElementById("seat-controls");
const btnSeat1 = document.getElementById("btn-seat-1");
const btnSeat2 = document.getElementById("btn-seat-2");
const btnLeaveSeat = document.getElementById("btn-leave-seat");

const tickControlsEl = document.getElementById("tick-controls");
const btnTickToggle = document.getElementById("btn-tick-toggle");
const btnTickSpeed = document.getElementById("btn-tick-speed");
const btnTickStep = document.getElementById("btn-tick-step");

const btnRestart = document.getElementById("btn-restart");
const btnSave = document.getElementById("btn-save");
const btnLoad = document.getElementById("btn-load");
const keypadEl = document.getElementById("keypad");

/** @type {WebWasmApp | null} */
let activeApp = null;
let activeGame = GAMES[0];
let activeParticipant = 1;
let joinedSeats = new Set();
let tickTimers = [];
let ticksPaused = false;
let tickSpeed = 1;
let tickIntervalMs = 1000;

function clearTimers() {
  for (const id of tickTimers) clearInterval(id);
  tickTimers = [];
}

function setStatus(message) {
  statusEl.textContent = message;
}

function syncTickTimers() {
  clearTimers();
  if (!activeApp) return;
  const intervals = parseTickIntervals(activeApp.wants());
  if (intervals.length === 0) {
    tickControlsEl.hidden = true;
    return;
  }
  tickControlsEl.hidden = false;
  tickIntervalMs = intervals[0];
  btnTickToggle.textContent = ticksPaused ? "Resume" : "Pause";
  btnTickSpeed.textContent = `Speed: ${tickSpeed}×`;
  if (ticksPaused) return;

  for (const baseMs of intervals) {
    const period = Math.max(50, Math.round(baseMs / tickSpeed));
    const id = setInterval(() => {
      if (!activeApp) return;
      activeApp.sendHostEvent({
        cap: "time.tick",
        interval: baseMs,
        now: Date.now(),
      });
      render();
    }, period);
    tickTimers.push(id);
  }
}

function ensureSeatJoined(pid) {
  if (!activeApp || !wantsPlayers(activeApp.wants())) return;
  if (joinedSeats.has(pid)) return;
  joinedSeats.add(pid);
  const name = pid === 1 ? "p1" : "p2";
  activeApp.sendHostEvent({
    cap: "players",
    event: "joined",
    participant: { id: pid, name },
  });
}

function render() {
  if (!activeApp) return;
  const rawView = activeApp.view();
  const parsed = parseView(rawView);
  if (parsed.kind === "screen") {
    renderScreen(screenHost, parsed);
  } else {
    renderPlainText(screenHost, parsed.text, {
      onInput: (input) => dispatchInput(input),
    });
  }

  const recs = activeApp.records();
  recordsEl.textContent = recs ? JSON.stringify(recs, null, 2) : activeApp.recordsRaw();

  const wants = activeApp.wants();
  wantsEl.textContent = JSON.stringify(wants, null, 2);
}

function dispatchInput(text) {
  if (!activeApp) return;
  ensureSeatJoined(activeParticipant);
  activeApp.update(activeParticipant, text);
  render();
}

async function selectGame(game) {
  clearTimers();
  activeGame = game;
  activeParticipant = 1;
  joinedSeats = new Set();
  ticksPaused = false;
  tickSpeed = 1;

  for (const btn of tabsEl.querySelectorAll(".tab-btn")) {
    btn.classList.toggle("active", btn.dataset.gameId === game.id);
  }
  titleEl.textContent = game.name;
  subtitleEl.textContent = game.subtitle;
  controlsEl.textContent = game.controls;
  setStatus(`Loading ${game.wasm}…`);

  try {
    const seed = BigInt(Date.now() & 0xfffffff);
    activeApp = await WebWasmApp.load(game.wasm, seed);

    const hasPlayers = wantsPlayers(activeApp.wants());
    seatControlsEl.hidden = !hasPlayers;
    if (hasPlayers && game.seats) {
      btnSeat1.textContent = game.seats[0];
      btnSeat2.textContent = game.seats[1];
      btnSeat1.classList.add("active");
      btnSeat2.classList.remove("active");
      ensureSeatJoined(1);
    }

    metaEl.replaceChildren();
    const metaEntries = [
      ["Platform", "roc-web-wasm"],
      ["ABI", `web_* v${activeApp.abiVersion()}`],
      ["Module", game.wasm],
      ["Size", `${(activeApp.byteLength / 1024).toFixed(1)} KiB`],
      ["Imports", "0 (import-free wasm32)"],
    ];
    for (const [k, v] of metaEntries) {
      const dt = document.createElement("dt");
      dt.textContent = k;
      const dd = document.createElement("dd");
      dd.textContent = v;
      metaEl.append(dt, dd);
    }

    syncTickTimers();
    render();
    screenHost.focus();
    setStatus(`Ready — click the screen or use keyboard to play ${game.name}.`);
  } catch (err) {
    activeApp = null;
    screenHost.textContent = `Could not load ${game.wasm}.\nRun: bash pkgs/id/examples/roc-web-wasm/build-apps.sh\n\n${err.message}`;
    setStatus(`Load failed: ${err.message}`);
  }
}

for (const game of GAMES) {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "tab-btn";
  btn.dataset.gameId = game.id;
  btn.textContent = game.name;
  btn.addEventListener("click", () => {
    window.location.hash = game.id;
    selectGame(game);
  });
  tabsEl.append(btn);
}

screenHost.addEventListener("keydown", (event) => {
  const encoded = encodeKeyEvent(event);
  if (encoded === null) return;
  event.preventDefault();
  dispatchInput(encoded);
});

keypadEl.addEventListener("click", (event) => {
  const btn = event.target.closest("button[data-key]");
  if (!btn) return;
  const encoded = encodeKeyEvent({ key: btn.dataset.key });
  if (encoded !== null) dispatchInput(encoded);
  screenHost.focus();
});

btnSeat1.addEventListener("click", () => {
  activeParticipant = 1;
  btnSeat1.classList.add("active");
  btnSeat2.classList.remove("active");
  ensureSeatJoined(1);
  screenHost.focus();
  setStatus(`Switched active input to ${btnSeat1.textContent}.`);
});

btnSeat2.addEventListener("click", () => {
  activeParticipant = 2;
  btnSeat2.classList.add("active");
  btnSeat1.classList.remove("active");
  ensureSeatJoined(2);
  screenHost.focus();
  setStatus(`Switched active input to ${btnSeat2.textContent} (2P hot-seat).`);
});

btnLeaveSeat.addEventListener("click", () => {
  if (!activeApp || !wantsPlayers(activeApp.wants())) return;
  joinedSeats.delete(activeParticipant);
  const name = activeParticipant === 1 ? "p1" : "p2";
  activeApp.sendHostEvent({
    cap: "players",
    event: "left",
    participant: { id: activeParticipant, name },
  });
  render();
  screenHost.focus();
  setStatus(`Participant ${activeParticipant} left seat (AI takes over).`);
});

btnTickToggle.addEventListener("click", () => {
  ticksPaused = !ticksPaused;
  syncTickTimers();
  screenHost.focus();
});

btnTickSpeed.addEventListener("click", () => {
  tickSpeed = tickSpeed === 1 ? 2 : tickSpeed === 2 ? 4 : 1;
  syncTickTimers();
  screenHost.focus();
});

btnTickStep.addEventListener("click", () => {
  if (!activeApp) return;
  activeApp.sendHostEvent({
    cap: "time.tick",
    interval: tickIntervalMs,
    now: Date.now(),
  });
  render();
  screenHost.focus();
});

btnRestart.addEventListener("click", () => {
  if (!activeApp) return;
  joinedSeats = new Set();
  activeApp.reset(BigInt(Date.now() & 0xfffffff));
  if (wantsPlayers(activeApp.wants())) ensureSeatJoined(activeParticipant);
  render();
  screenHost.focus();
  setStatus(`Restarted ${activeGame.name}.`);
});

btnSave.addEventListener("click", () => {
  if (!activeApp) return;
  const snap = activeApp.snapshot();
  localStorage.setItem(`roc-web-wasm:snapshot:${activeGame.id}`, snap);
  setStatus(`Saved ${activeGame.name} snapshot (${snap.length} bytes).`);
});

btnLoad.addEventListener("click", () => {
  if (!activeApp) return;
  const snap = localStorage.getItem(`roc-web-wasm:snapshot:${activeGame.id}`);
  if (!snap) {
    setStatus(`No saved snapshot for ${activeGame.name}.`);
    return;
  }
  activeApp.restore(snap);
  render();
  screenHost.focus();
  setStatus(`Restored ${activeGame.name} snapshot (${snap.length} bytes).`);
});

const initialHash = window.location.hash.replace(/^#/, "");
const initialGame = GAMES.find((g) => g.id === initialHash) ?? GAMES[0];
selectGame(initialGame);
