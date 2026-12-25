import { isSendFileResponse } from "./file-op-responses";
import { fetchWorldRequest, WorldRequestTimeoutError } from "./world-http";

type Action = { kind: "tag"; key: string; value: string } | { kind: "send"; dest: string };
type Receipt = { ok: boolean; message: string };

function failure(status: number): Receipt {
  switch (status) {
    case 400:
      return { ok: false, message: "Check the submitted details." };
    case 401:
    case 403:
      return { ok: false, message: "Permission denied." };
    case 404:
      return { ok: false, message: "File no longer available." };
    case 409:
      return { ok: false, message: "A different file already uses this name at the destination." };
    case 429:
      return { ok: false, message: "Rate limited. Try again later." };
    case 503:
      return { ok: false, message: "Service unavailable." };
    default:
      return { ok: false, message: `Could not confirm the operation (HTTP ${status}).` };
  }
}

/** A 200 alone does not prove that the selected file was delivered to this peer. */
export async function submitFileAction(name: string, action: Action): Promise<Receipt> {
  const tagging = action.kind === "tag";
  try {
    const response = await fetchWorldRequest(fetch, tagging ? "/api/tags" : "/api/files/send", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(
        tagging ? { subject: name, key: action.key, value: action.value || undefined } : { name, dest: action.dest },
      ),
    });
    if (!response.ok) return failure(response.status);
    const result: unknown = await response.json().catch(() => null);
    if (tagging) {
      if (typeof result === "object" && result !== null && "ok" in result && result.ok === true) {
        return { ok: true, message: "Tag added" };
      }
    } else if (
      isSendFileResponse(result) &&
      result.name === name &&
      result.dest_name === name &&
      result.dest.toLowerCase() === action.dest.toLowerCase()
    ) {
      const outcome = result.already_present ? "Already present" : "Sent";
      return { ok: true, message: `${outcome} · ${result.hash}` };
    }
    return { ok: false, message: "No matching receipt. Check before retrying." };
  } catch (error) {
    return {
      ok: false,
      message:
        error instanceof WorldRequestTimeoutError
          ? "Request timed out. Check before retrying."
          : "Connection lost. Check before retrying.",
    };
  }
}

/** File actions belong to this page. Only its rows are replaced on partial refresh. */
export function bindFileBatch(refreshTags: () => void) {
  const list = document.getElementById("file-list-content");
  const bar = document.getElementById("bulk-action-bar");
  const count = document.getElementById("bulk-count");
  const status = document.getElementById("bulk-status");
  const receipts = document.querySelector<HTMLDetailsElement>("#bulk-receipts");
  const rows = receipts?.querySelector("ol");
  const stop = document.querySelector<HTMLButtonElement>("#bulk-stop");
  const key = document.querySelector<HTMLInputElement>("#bulk-tag-key");
  const value = document.querySelector<HTMLInputElement>("#bulk-tag-value");
  const dest = document.querySelector<HTMLInputElement>("#bulk-send-dest");
  if (!list || !bar || !count || !status || !receipts || !rows || !stop || !key || !value || !dest) return;

  const selected = new Set<string>();
  let busy = false;
  let stopped = false;
  const updateBar = () => {
    bar.hidden = !busy && selected.size === 0;
    count.textContent = `${selected.size} selected`;
  };
  const refresh = () => {
    const visible = new Set<string>();
    for (const box of list.querySelectorAll<HTMLInputElement>(".file-select[data-name]")) {
      const name = box.dataset.name;
      if (!name) continue;
      const row = box.closest<HTMLElement>(".file-item");
      if (row && !row.hidden && row.style.display !== "none") visible.add(name);
      box.checked = visible.has(name) && selected.has(name);
      box.disabled = busy;
    }
    // Never send a hidden selection left over from a previous page/filter.
    for (const name of selected) if (!visible.has(name)) selected.delete(name);
    updateBar();
  };
  // SSR checkboxes are interactive while the browser waits for identity
  // registration. Adopt native choices once, before the socket refresh
  // can replace those rows. Later refreshes trust only the selection set.
  for (const box of list.querySelectorAll<HTMLInputElement>(".file-select:checked")) {
    if (box.dataset.name) selected.add(box.dataset.name);
  }
  refresh();
  list.addEventListener("change", (event) => {
    const box = event.target;
    if (busy || !(box instanceof HTMLInputElement) || !box.matches(".file-select") || !box.dataset.name) return;
    if (box.checked) selected.add(box.dataset.name);
    else selected.delete(box.dataset.name);
    updateBar();
  });
  document.getElementById("show-auto")?.addEventListener("change", refresh);
  stop.addEventListener("click", () => {
    stopped = true;
    stop.disabled = true;
    status.textContent = "Stopping after the current file…";
  });

  const run = async (kind: Action["kind"]) => {
    if (busy || !list.isConnected || !selected.size) return;
    const action: Action =
      kind === "tag"
        ? { kind, key: key.value.trim(), value: value.value.trim() }
        : { kind, dest: dest.value.trim().toLowerCase() };
    if (action.kind === "tag" && !action.key) {
      status.textContent = "Enter a tag key.";
      key.focus();
      return;
    }
    if (action.kind === "send" && !/^[0-9a-f]{64}$/.test(action.dest)) {
      status.textContent = "Enter the destination’s 64-character hexadecimal node ID.";
      dest.focus();
      return;
    }
    const names = [...selected];
    const controls = bar.querySelectorAll<HTMLInputElement | HTMLButtonElement>("input,button");
    busy = true;
    stopped = false;
    for (const control of controls) control.disabled = true;
    refresh();
    receipts.hidden = true;
    rows.replaceChildren();
    stop.hidden = names.length < 2;
    stop.disabled = false;
    let confirmed = 0;
    let attempted = 0;
    const operation = kind === "tag" ? "Tagging" : "Sending";
    // Serialize writes. A stop or a page change prevents *new* submissions,
    // without implying a server has rolled back an already dispatched file.
    for (const name of names) {
      if (stopped || !list.isConnected) break;
      // Search, pagination, archive visibility or a live refresh may have
      // removed a queued selection while a previous request was in flight.
      if (!selected.has(name)) continue;
      status.textContent = `${operation} ${++attempted} of ${names.length} · ${name}`;
      const receipt = await submitFileAction(name, action);
      if (receipt.ok) {
        confirmed++;
        selected.delete(name);
      }
      const row = document.createElement("li");
      row.textContent = `${name} — ${receipt.message}`;
      row.dataset.outcome = receipt.ok ? "confirmed" : "unconfirmed";
      rows.append(row);
    }
    if (!list.isConnected) return;
    busy = false;
    stop.hidden = true;
    for (const control of controls) control.disabled = false;
    refresh();
    const completed = kind === "tag" ? "Tagged" : "Delivered";
    const summary = [`${completed} ${confirmed} of ${names.length}.`];
    if (attempted > confirmed) summary.push(`${attempted - confirmed} unconfirmed.`);
    if (attempted < names.length) summary.push(`${names.length - attempted} not attempted.`);
    if (selected.size) summary.push("Review the remaining selection before retrying.");
    status.textContent = summary.join(" ");
    receipts.hidden = false;
    receipts.open = confirmed !== names.length;
    if (kind === "tag" && confirmed > 0) {
      if (confirmed === names.length) {
        key.value = "";
        value.value = "";
      }
      // Socket updates can be throttled, disconnected or arrive mid-batch.
      refreshTags();
    }
  };

  return {
    refresh,
    run,
    clear() {
      if (busy) return;
      selected.clear();
      refresh();
      status.textContent = "";
      receipts.hidden = true;
    },
  };
}
