// Browser presenter driving `lending-web.wasm` via `WebWasmApp` on the
// 14-export wasm32 `web_*` ABI (`../roc-web-wasm/ABI.md`, `web_abi_version() -> 1`;
// distinct from the 16-export Plaza `plaza_*` ABI in `../roc-world/ABI.md`).
import { WebWasmApp } from "../roc-web-wasm/web/runtime.mjs";

const $ = id => document.getElementById(id);
const make = (tag, text, cls = "") => {
  const el = document.createElement(tag);
  el.className = cls;
  el.textContent = text;
  return el;
};

function snapshot(rows) {
  const doc = document.implementation.createHTMLDocument("Toolroom availability");
  const meta = doc.createElement("meta");
  meta.name = "viewport";
  meta.content = "width=device-width, initial-scale=1";
  doc.head.append(meta, make("style", "body{font:18px/1.5 system-ui;color:#19372c;max-width:650px;margin:8vw auto;padding:20px}article{border-top:1px solid #9ead9e;padding:18px 0}code{font-size:14px}h2{margin:4px 0}p{margin:0 0 20px}"));
  doc.body.append(make("h1","Toolroom"), make("p","Availability snapshot · " + new Date().toISOString()));
  for (const row of rows) {
    const item = doc.createElement("article");
    item.append(make("code", row.code), make("h2", row.name), make("strong", row.available ? "Available" : "On loan"));
    doc.body.append(item);
  }
  return "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">" + doc.head.innerHTML +
    "</head><body>" + doc.body.innerHTML + "</body></html>";
}

function downloadFile(text, fileName, type) {
  const file = new Blob([text], {type});
  const link = make("a","");
  link.href = URL.createObjectURL(file);
  link.download = fileName;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}

async function start() {
  const bytes = Uint8Array.from(atob($("module").textContent), c => c.charCodeAt(0));
  let guest = await WebWasmApp.instantiate(bytes);
  let deskVersion = 0;
  let pending = null;
  const browserKey = "id.toolroom.private-desk.v1";
  let seenCopy = null;
  let remembering = false;
  let browserEpoch = 0;
  const browserStatus = message => { $("browser-copy-status").textContent = message; };
  function setRemembering(value) {
    remembering = value;
    $("remember-desk").checked = value;
  }
  try {
    seenCopy = localStorage.getItem(browserKey);
    if (seenCopy !== null) {
      if (seenCopy.length > 2048 || new TextEncoder().encode(seenCopy).length > 2048) throw Error("Invalid browser copy");
      const saved = await WebWasmApp.instantiate(bytes);
      saved.restore(seenCopy);
      if (saved.records().ok !== true) throw Error("Invalid browser copy");
      guest = saved;
      setRemembering(true);
      browserStatus("Private browser copy restored.");
    }
  } catch {
    browserStatus("No browser copy was restored. You can still use private desk files.");
  }
  function withBrowserCopyLock(action) {
    // Browsers without Web Locks retain the observed-stale check.
    return navigator.locks?.request
      ? navigator.locks.request(browserKey, {mode:"exclusive"}, action)
      : Promise.resolve().then(action);
  }
  function pauseBrowserCopy(message) {
    browserEpoch++;
    setRemembering(false);
    browserStatus(message);
  }
  async function saveBrowserCopy(epoch) {
    try {
      await withBrowserCopyLock(() => {
        if (epoch !== browserEpoch) return;
        if (localStorage.getItem(browserKey) !== seenCopy) {
          pauseBrowserCopy("Browser copy changed in another tab. Reload before saving again.");
          return;
        }
        const data = guest.snapshot();
        if (!data) throw Error("Invalid snapshot");
        localStorage.setItem(browserKey, data);
        seenCopy = data;
        setRemembering(true);
        $("forget-desk").disabled = false;
        browserStatus("Private browser copy saved.");
      });
    } catch {
      if (epoch === browserEpoch) pauseBrowserCopy("Could not save a browser copy. Use a private desk file instead.");
    }
  }
  async function deleteBrowserCopy() {
    const previouslyRemembered = remembering;
    const epoch = ++browserEpoch;
    setRemembering(false);
    try {
      await withBrowserCopyLock(() => {
        if (epoch !== browserEpoch) return;
        if (localStorage.getItem(browserKey) !== seenCopy) {
          browserStatus("Browser copy changed in another tab. Reload before deleting it.");
          return;
        }
        localStorage.removeItem(browserKey);
        seenCopy = null;
        $("forget-desk").disabled = true;
        browserStatus("Browser copy deleted. Current loans were kept.");
      });
    } catch {
      if (epoch !== browserEpoch) return;
      setRemembering(previouslyRemembered);
      browserStatus("Could not delete the browser copy.");
    }
  }
  $("remember-desk").onchange = event => {
    if (event.currentTarget.checked) {
      if (seenCopy !== null && !remembering) {
        pauseBrowserCopy("An existing browser copy was not replaced. Reload or delete that copy first.");
      } else {
        setRemembering(true);
        void saveBrowserCopy(++browserEpoch);
      }
    } else void deleteBrowserCopy();
  };
  $("forget-desk").onclick = () => void deleteBrowserCopy();
  function commitDeskChange() {
    deskVersion++;
    if (remembering) void saveBrowserCopy(browserEpoch);
  }
  function clearReview() {
    pending = null;
    $("desk-review").hidden = true;
    $("desk-changes").replaceChildren();
    $("add-desk-note").textContent = "";
    $("add-desk").disabled = true;
  }
  function showReview(candidate, version) {
    const before = new Map(guest.records().equipment.map(row => [row.code, row.borrower_code]));
    const merge = new Map([...before].filter(([, borrower]) => borrower));
    let additions = 0;
    let conflict = false;
    for (const row of candidate.records().equipment) {
      const previous = before.get(row.code);
      const next = row.borrower_code;
      if (previous === next) continue;
      if (previous && next) conflict = true;
      if (!previous && next) {
        merge.set(row.code, next);
        additions++;
      }
      const change = previous && next ? "Different borrower" : next ? "Loan added" : "Loan removed";
      $("desk-changes").append(make("li", row.name + ": " + change));
    }
    if (!$("desk-changes").childElementCount) {
      $("desk-changes").append(make("li", "No loan changes."));
    }
    const additionsAllowed = !conflict && additions > 0;
    const addOnly = additionsAllowed ? JSON.stringify({
      format: "id.lending-desk.loans.v1",
      loans: [...merge].map(([equipment, borrower]) => ({equipment, borrower})),
    }) : null;
    $("add-desk").disabled = !additionsAllowed;
    $("add-desk-note").textContent = conflict
      ? "Add-only import is blocked by a borrower conflict."
      : additions ? "Add-only import keeps all existing loans."
      : "There are no new loans to add.";
    pending = {candidate, version, addOnly};
    $("desk-review").hidden = false;
    $("status").textContent = "Review changes before replacing this desk.";
    // Enter should keep existing loans unless the user deliberately selects Replace.
    $("cancel-desk").focus({preventScroll:true});
  }
  function render() {
    const {equipment, active_loan_count: count} = guest.records();
    const summary = (equipment.length - count) + " of " + equipment.length + " available";
    if ($("summary").textContent !== summary) $("summary").textContent = summary;
    const member = $("person").value;
    const filter = $("availability").value;
    const terms = $("equipment-query").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const visible = equipment.filter(row => {
      const statusMatches = filter === "all" || (filter === "mine"
        ? row.borrower_code === member
        : row.available === (filter === "available"));
      const searchable = (row.code + " " + row.name).toLowerCase();
      return statusMatches && terms.every(term => searchable.includes(term));
    });
    const visibleCount = "Showing " + visible.length + " of " + equipment.length + " items.";
    if ($("filter-count").textContent !== visibleCount) $("filter-count").textContent = visibleCount;
    $("list").replaceChildren();
    if (!visible.length) {
      const empty = make("p", "No equipment matches this filter.");
      $("list").append(empty);
    }
    for (const row of visible) {
      const card = make("article", "");
      const heading = make("header", "");
      heading.append(make("code", row.code), make("span", row.available ? "Available" : "On loan", row.available ? "badge" : "badge out"));
      const mine = row.borrower_code === member;
      const action = make("button", row.available ? "Check out" : mine ? "Return" : "With another member");
      action.disabled = !row.available && !mine;
      action.setAttribute("aria-label", action.textContent + " " + row.name);
      action.onclick = () => {
        if (!row.available && !confirm("Return " + row.name + "?")) return;
        guest.update(1, [row.available ? "checkout" : "return", row.code, member].join(" "));
        const result = guest.records();
        if (result.ok) commitDeskChange();
        $("status").textContent = result.ok ? row.name + (row.available ? " checked out." : " returned.") : "Could not update the loan.";
        render();
        ($(row.code)?.querySelector("button") ?? $("availability")).focus({preventScroll:true});
      };
      card.id = row.code;
      const title = make("h2", row.name);
      title.tabIndex = -1;
      card.append(heading, title, action);
      $("list").append(card);
    }
  }
  $("availability").onchange = render;
  $("equipment-query").oninput = render;
  $("equipment-query").onkeydown = event => {
    if (event.key !== "Enter" || event.isComposing || event.repeat) return;
    event.preventDefault();
    const code = event.currentTarget.value.trim().toLowerCase();
    if (!code) return;
    const {equipment} = guest.records();
    const exact = equipment.find(row => row.code.toLowerCase() === code);
    if (!exact) {
      $("status").textContent = "No exact equipment code found.";
      return;
    }
    const title = $(exact.code)?.querySelector("h2");
    if (!title) {
      $("status").textContent = exact.name + " is hidden by the current availability filter.";
      return;
    }
    $("status").textContent = "Found " + exact.name + ". No loan changed.";
    title.focus();
  };
  $("person").onchange = () => { $("status").textContent = ""; render(); };
  $("save").onclick = () => {
    let publicRows;
    guest.update(1, "glance");
    try { publicRows = guest.records().equipment; }
    finally { guest.update(1, "desk"); }
    downloadFile(snapshot(publicRows), "Availability.html", "text/html;charset=utf-8");
    $("status").textContent = "Availability snapshot prepared.";
  };
  $("save-desk").onclick = () => {
    const data = guest.snapshot();
    if (!data) {
      $("status").textContent = "Could not save this desk.";
      return;
    }
    downloadFile(data, "Toolroom-private-desk.json", "application/json");
    $("status").textContent = "Private desk file prepared.";
  };
  $("cancel-desk").onclick = () => {
    clearReview();
    $("status").textContent = "Replacement canceled. Current loans were kept.";
    $("load-desk").focus({preventScroll:true});
  };
  $("apply-desk").onclick = () => {
    if (!pending) return;
    const {candidate, version} = pending;
    clearReview();
    if (deskVersion !== version) {
      $("status").textContent = "Desk changed during review. Choose the file again.";
      $("load-desk").focus({preventScroll:true});
      return;
    }
    guest = candidate;
    commitDeskChange();
    render();
    $("status").textContent = "Private desk restored.";
    $("load-desk").focus({preventScroll:true});
  };
  $("add-desk").onclick = async () => {
    const review = pending;
    if (!review?.addOnly) return;
    $("add-desk").disabled = true;
    try {
      const addition = await WebWasmApp.instantiate(bytes);
      addition.restore(review.addOnly);
      if (pending !== review) return;
      if (deskVersion !== review.version) {
        clearReview();
        $("status").textContent = "Desk changed during review. Choose the file again.";
        $("load-desk").focus({preventScroll:true});
        return;
      }
      if (addition.records().ok !== true) throw Error("Invalid combined loans");
      guest = addition;
      commitDeskChange();
      clearReview();
      render();
      $("status").textContent = "New loans added. Current loans were kept.";
      $("load-desk").focus({preventScroll:true});
    } catch {
      if (pending !== review) return;
      clearReview();
      $("status").textContent = "Could not add loans. Current loans were kept.";
      $("load-desk").focus({preventScroll:true});
    }
  };
  $("load-desk").onchange = async event => {
    const input = event.currentTarget;
    const file = input.files[0];
    if (!file) return;
    clearReview();
    const version = deskVersion;
    input.disabled = true;
    try {
      if (file.size === 0 || file.size > 2048) throw Error("Invalid size");
      const data = new TextDecoder("utf-8", {fatal:true}).decode(await file.arrayBuffer());
      if (!data) throw Error("Empty desk file");
      const candidate = await WebWasmApp.instantiate(bytes);
      candidate.restore(data);
      if (candidate.records().ok !== true) throw Error("Invalid desk file");
      if (deskVersion !== version) {
        $("status").textContent = "Desk changed while loading. Choose the file again to replace it.";
        return;
      }
      showReview(candidate, version);
    } catch {
      $("status").textContent = "Could not load that desk file. Current loans were kept.";
    } finally {
      input.value = "";
      input.disabled = false;
    }
  };
  render();
  $("save").disabled = false;
  $("save-desk").disabled = false;
  $("load-desk").disabled = false;
  $("remember-desk").disabled = false;
  $("forget-desk").disabled = seenCopy === null;
}
start().catch(() => { $("summary").textContent = "Open this file in a browser with WebAssembly enabled."; });
