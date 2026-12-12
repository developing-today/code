import { WebWasmApp } from "./runtime.mjs";
import { calculate, maxFileBytes, parseFile, validate } from "./model.mjs";

const byId = id => document.getElementById(id);
const bill = byId("bill-split");
const recipe = byId("recipe-scaler");
const titles = new Map([
  [bill, "Your split"],
  [recipe, "Scaled ingredients"],
  [byId("unit-price"), "Better value"],
  [byId("savings-goal"), "Your weekly plan"],
]);
const ingredients = byId("ingredients");
const notice = byId("notice");
const result = byId("result");
const copy = byId("copy");
let current = bill;
let revision = 0;
const key = () => "id.everyday.v1." + current.id;

function addItem(amount = "", label = "") {
  const row = byId("ingredient").content.firstElementChild.cloneNode(true);
  const [quantity, name] = row.querySelectorAll("input");
  quantity.value = amount;
  name.value = label;
  row.querySelector("button").onclick = () => {
    row.remove();
    updateRows();
    invalidate();
    byId("add").focus();
  };
  ingredients.append(row);
  updateRows();
  return quantity;
}

function updateRows() {
  for (const button of ingredients.querySelectorAll("button")) button.disabled = ingredients.childElementCount <= 1;
  byId("add").disabled = ingredients.childElementCount >= 32;
}

function inputData() {
  const data = { version: 1, app: current.id, ...Object.fromEntries(new FormData(current)) };
  if (current === recipe) {
    data.items = Array.from(ingredients.children, row => {
      const [quantity, name] = row.querySelectorAll("input");
      return { amount: quantity.value, label: name.value };
    });
  }
  return validate(data);
}

function invalidate() {
  revision++;
  notice.textContent = "";
  result.textContent = "Choose " + current.querySelector(".primary").textContent + " to update.";
  copy.disabled = true;
}

const modules = new Map();
async function run() {
  const ticket = ++revision;
  copy.disabled = true;
  result.textContent = "Calculating…";
  try {
    const data = inputData();
    // Keep compiled code, never reuse a previous recipe's model.
    if (!modules.has(data.app)) {
      if (typeof EMBEDDED_APPS !== "undefined") {
        const bytes = atob(EMBEDDED_APPS[data.app]);
        modules.set(data.app, Uint8Array.from(bytes, c => c.charCodeAt(0)));
      } else {
        const response = await fetch("./" + data.app + ".wasm");
        if (!response.ok) throw new Error("App unavailable. Check your connection and retry.");
        modules.set(data.app, await response.arrayBuffer());
      }
    }
    const module = await WebWasmApp.instantiate(modules.get(data.app));
    if (ticket !== revision) return;
    const lines = calculate(module, data);
    result.replaceChildren(...lines.map(line => {
      const div = document.createElement("div");
      div.textContent = line;
      return div;
    }));
    copy.disabled = false;
  } catch (error) {
    if (ticket !== revision) return;
    if (error instanceof WebAssembly.CompileError || error instanceof WebAssembly.RuntimeError || error instanceof TypeError) {
      modules.delete(current.id);
      result.textContent = "Couldn’t run the app. Check your connection or sign in again, then retry.";
    } else result.textContent = error.message;
  }
}

function refreshSaved() {
  let saved = false;
  try {
    saved = localStorage.getItem(key()) !== null;
  } catch { /* Downloads remain available if storage is disabled. */ }
  byId("load").disabled = byId("forget").disabled = !saved;
  byId("save").textContent = saved ? "Replace saved" : "Save here";
}

function select(app) {
  const target = byId(app);
  current = titles.has(target) ? target : bill;
  for (const form of titles.keys()) form.hidden = form !== current;
  byId("result-title").textContent = titles.get(current);
  for (const link of document.querySelectorAll("nav a")) {
    if (link.hash === "#" + current.id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  refreshSaved();
  invalidate();
  run();
}

function openInputs(data, message) {
  const form = byId(data.app);
  for (const field of form.querySelectorAll("[name]")) field.value = data[field.name];
  if (data.app === recipe.id) {
    ingredients.replaceChildren();
    for (const item of data.items) addItem(item.amount, item.label);
  }
  history.replaceState(null, "", "#" + data.app);
  select(data.app);
  notice.textContent = message;
  form.querySelector("input").focus();
}

for (const form of titles.keys()) {
  form.addEventListener("input", invalidate);
  form.onsubmit = event => {
    event.preventDefault();
    run();
  };
}
byId("add").onclick = () => {
  invalidate();
  addItem().focus();
};
copy.onclick = async () => {
  try {
    await navigator.clipboard.writeText(result.innerText);
    notice.textContent = "Result copied.";
  } catch {
    notice.textContent = "Select the result text and copy it manually.";
  }
};

function action(id, fn) {
  byId(id).onclick = () => {
    try {
      fn();
      refreshSaved();
    } catch (error) {
      notice.textContent = error instanceof DOMException
        ? "Browser storage is unavailable. Download a file instead." : error.message;
    }
  };
}
action("save", () => {
  const text = JSON.stringify(inputData());
  if (localStorage.getItem(key()) !== null && !confirm("Replace this app’s saved version?")) return;
  localStorage.setItem(key(), text);
  notice.textContent = "Saved in this browser.";
});
action("load", () => openInputs(parseFile(localStorage.getItem(key())), "Opened the saved version."));
action("forget", () => {
  if (!confirm("Forget the saved version? Your open inputs will stay here.")) return;
  localStorage.removeItem(key());
  notice.textContent = "Saved version removed.";
});
action("download", () => {
  const blob = new Blob([JSON.stringify(inputData(), null, 2)], { type: "application/json" });
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = current.id + ".json";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
  notice.textContent = "Use Open file to load the downloaded inputs.";
});
byId("open").onclick = () => byId("file").click();
byId("file").onchange = async event => {
  const file = event.target.files[0];
  event.target.value = "";
  if (!file) return;
  try {
    if (file.size > maxFileBytes) throw new Error("Choose a file smaller than 16 KB.");
    const ticket = revision;
    const data = parseFile(await file.text());
    if (ticket !== revision) throw new Error("Your inputs changed. Choose the file again.");
    openInputs(data, "Opened " + file.name + " on this device.");
  } catch (error) { notice.textContent = error.message; }
};
addItem("1.5", "cups flour");
addItem("2", "eggs");
window.addEventListener("hashchange", () => select(location.hash.slice(1)));
window.addEventListener("storage", refreshSaved);
select(location.hash.slice(1));
