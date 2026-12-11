import { WebWasmApp } from "../../../examples/roc-web-wasm/web/runtime.mjs";

const field = (id) => document.getElementById(id);
const buttons = [...document.querySelectorAll("[data-command]")];
const sessionKey = "id.study.session.v1";
let app;
let storageAvailable = true;

function render() {
  const state = app.records();
  field("summary").textContent = `Day ${state.day} · ${state.cards} cards · ${state.due_today} due`;
  field("day").value = state.day;
  field("prompt").textContent = state.front || "Add your first card to begin";
  field("answer").textContent = state.revealed ? state.answer : "";
  for (const button of buttons) {
    const command = button.dataset.command;
    if (command === "show") button.textContent = state.revealed ? "Hide answer" : "Reveal answer";
    button.disabled = command === "next" ? state.due_today === 0 :
      command === "show" ? !state.front : !state.revealed || state.due_day > state.day;
  }
  field("feedback").textContent = storageAvailable ? state.last_msg : "Browser storage unavailable. Export your deck and progress to keep them.";
  return state;
}

function update(command) {
  app.update(1, command);
  try { localStorage.setItem(sessionKey, app.snapshot()); }
  catch { storageAvailable = false; }
  return render();
}

try {
  const response = await fetch(new URL("./study-web.wasm", import.meta.url));
  if (!response.ok) throw new Error("Study module unavailable");
  app = await WebWasmApp.instantiate(await response.arrayBuffer(), 0n);
  try {
    const saved = localStorage.getItem(sessionKey);
    if (saved) app.restore(saved);
  } catch { storageAvailable = false; }
  render();
  for (const button of buttons) button.onclick = () => update(button.dataset.command);
  field("create").onsubmit = (event) => {
    event.preventDefault();
    const front = field("front");
    if (front.value.includes("|")) {
      field("feedback").textContent = "Use deck import for a prompt containing a vertical bar.";
      front.focus();
      return;
    }
    const state = update(`add ${front.value} | ${field("back").value}`);
    if (state.last_msg.startsWith("ADDED")) { event.target.reset(); front.focus(); }
  };
  field("set-day").onsubmit = (event) => { event.preventDefault(); update("day " + field("day").value); };
  const exchange = field("exchange");
  for (const kind of ["deck", "progress"]) {
    field("export-" + kind).onclick = () => {
      exchange.value = app.records()[kind + "_export"];
      exchange.focus();
      exchange.select();
      field("feedback").textContent = kind === "deck" ? "Deck ready to copy." : "Personal progress ready to copy.";
    };
    field("import-" + kind).onclick = () => {
      update((kind === "deck" ? "import " : "restore ") + exchange.value.trim());
    };
  }
} catch (error) {
  field("summary").textContent = "Study Cards could not start.";
  field("feedback").textContent = error.message;
  for (const button of document.querySelectorAll("button")) button.disabled = true;
}
