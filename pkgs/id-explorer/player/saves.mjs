// Explicitly opt in guests with a self-contained JSON model. A game or
// document with an empty snapshot or external services needs its own adapter.
export const portable = new Set([
  "checklist", "obsidian", "sheets", "jira", "mind-map", "sticky-didit",
  "phpbb", "irc", "calc-basic", "sketch", "cloud-cobbler", "basalt-borough",
]);
const format = "id.player-save/v1";
const utf8 = new TextEncoder();
export const maxBytes = 512 * 1024;

export class SaveError extends Error {}

function bounded(text) {
  if (typeof text !== "string" || text.length > maxBytes || utf8.encode(text).length > maxBytes)
    throw new SaveError("A save must fit in 512 KB.");
}

function checkSnapshot(snapshot) {
  bounded(snapshot);
  // Check the size and depth before handing a file to a guest parser.
  let root;
  try { root = JSON.parse(snapshot); } catch {}
  if (!root || typeof root !== "object" || Array.isArray(root))
    throw new SaveError("This app could not read the saved data.");
  const stack = [[root, 1]];
  while (stack.length) {
    const [item, depth] = stack.pop();
    if (depth > 32) throw new SaveError("The saved data is too deeply nested.");
    for (const child of Object.values(item)) {
      if (child && typeof child === "object") stack.push([child, depth + 1]);
    }
  }
}

// Covers accidental corruption. This digest says nothing about who made the file.
async function digest({app, version, snapshot}) {
  const bytes = utf8.encode(JSON.stringify([format, app, version, snapshot]));
  const result = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(result), n => n.toString(16).padStart(2, "0")).join("");
}

export async function encodeSave(meta, snapshot) {
  if (!portable.has(meta.id)) throw new SaveError("This app cannot save here.");
  checkSnapshot(snapshot);
  const data = {format, app:meta.id, version:meta.version, snapshot};
  const text = JSON.stringify({...data, sha256:await digest(data)});
  bounded(text);
  return text;
}

export async function decodeSave(meta, text) {
  bounded(text);
  let data;
  try { data = JSON.parse(text); } catch {}
  if (data?.format !== format || !portable.has(data.app))
    throw new SaveError("Choose a Launchpad save file.");
  if (data.app !== meta.id)
    throw new SaveError("This save belongs to " + data.app + ". Open that app to use it.");
  if (data.version !== meta.version)
    throw new SaveError("This save needs a different version of the app.");
  bounded(data.snapshot);
  if (data.sha256 !== await digest(data)) throw new SaveError("This save is damaged or incomplete.");
  checkSnapshot(data.snapshot);
  return data.snapshot;
}

// A guest can silently reset to its initial model on bad input. Only offer
// a save or replace a session after a fresh instance reproduces it exactly.
export async function stageCopy(snapshot, instantiate) {
  const candidate = await instantiate();
  candidate.restore(snapshot);
  if (candidate.snapshot() !== snapshot || !candidate.view())
    throw new SaveError("The app could not reopen this exact copy.");
  return candidate;
}

export function installSaves(meta, {current, instantiate, replace}) {
  if (!portable.has(meta.id)) return;
  const el = id => document.getElementById(id);
  const key = format + "/" + meta.id;
  const message = el("copy-status");
  const file = el("copy-file");
  const actions = el("copy-actions");
  const slot = () => localStorage.getItem(key);
  function refresh() {
    let exists = false;
    try { exists = slot() !== null; } catch { /* File transfer still works. */ }
    el("copy-load").disabled = el("copy-clear").disabled = !exists;
    el("copy-save").textContent = exists ? "Replace saved" : "Save here";
    el("copies").querySelector("summary").textContent = exists ? "Save & move · Copy available" : "Save & move";
  }
  function action(button, run) {
    el(button).onclick = async () => {
      actions.disabled = true;
      message.textContent = "";
      try {
        await run();
      } catch (err) {
        if (err.name === "AbortError") return;
        message.textContent = err instanceof SaveError ? err.message :
          button === "copy-share" ? "Sharing is unavailable. Download a file instead." :
          err.name === "QuotaExceededError" || err.name === "SecurityError" ?
            "Browser storage is unavailable. Use a file instead." :
            "Unable to use this copy. Your current session is unchanged.";
      } finally {
        actions.disabled = false;
        refresh();
      }
    };
  }
  async function capture() {
    const snapshot = current().snapshot();
    const text = await encodeSave(meta,snapshot);
    await stageCopy(snapshot,instantiate);
    return text;
  }
  async function open(text) {
    const snapshot = await decodeSave(meta,text);
    const candidate = await stageCopy(snapshot,instantiate);
    if (!confirm("Replace this open local session? Any unsaved edits will be lost.")) {
      message.textContent = "Open cancelled. The current session is unchanged.";
      return;
    }
    replace(candidate);
    message.textContent = "Opened in this tab. The saved copy is unchanged.";
  }
  action("copy-save", async () => {
    const text = await capture();
    if (slot() !== null && !confirm("Replace the saved copy for this app in this browser?")) return;
    localStorage.setItem(key, text);
    message.textContent = "Saved in this browser.";
  });
  action("copy-load", () => open(slot()));
  action("copy-clear", () => {
    if (!confirm("Remove the saved copy? The open session will stay here.")) return;
    localStorage.removeItem(key);
    message.textContent = "Saved copy removed.";
  });
  async function makeFile() {
    return new File([await capture()], meta.id + ".id-save.json", {type:"application/json"});
  }
  action("copy-download", async () => {
    const output = await makeFile();
    const a = document.createElement("a");
    a.href = URL.createObjectURL(output);
    a.download = output.name;
    a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),30000);
    message.textContent = "Open this file in " + meta.title + " on the other device.";
  });
  if (navigator.share && navigator.canShare) {
    el("copy-share").hidden = false;
    action("copy-share", async () => {
      const files = [await makeFile()];
      if (!navigator.canShare({files})) throw new SaveError("Use Download file to share this copy.");
      await navigator.share({files});
    });
  }
  el("copy-open").onclick = () => file.click();
  file.onchange = async () => {
    const selected = file.files?.[0];
    file.value = "";
    if (!selected) return;
    message.textContent = "";
    actions.disabled = true;
    try {
      if (selected.size > maxBytes) throw new SaveError("Choose a file up to 512 KB.");
      await open(new TextDecoder("utf-8",{fatal:true}).decode(await selected.arrayBuffer()));
    } catch (err) {
      message.textContent = err instanceof SaveError ? err.message : "Could not open this file. The session is unchanged.";
    } finally { actions.disabled = false; }
  };
  window.addEventListener("storage", refresh);
  refresh();
  el("copies").hidden = false;
}
