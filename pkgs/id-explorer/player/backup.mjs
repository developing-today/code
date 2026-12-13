// No background sync. Check retains only the identity and revision needed
// for the next explicit action, never a private copy in browser storage.
const endpoint = "/try/player/backup";
const changed = "The ID or backup changed. Check again before continuing.";
const tooLarge = "This app’s data exceeds the 768 KiB backup limit.";
const edited = "The app changed while loading. Your edits are still here. Try again.";
class BackupError extends Error {}

async function request(id, write) {
  const response = await fetch(write ? endpoint : endpoint + "?app=" + encodeURIComponent(id), {
    mode:"same-origin", credentials:"same-origin", cache:"no-store", redirect:"error",
    signal:globalThis.AbortSignal?.timeout?.(30000),
    ...(write && {
      method:"POST", headers:{"content-type":"application/json"},
      body:JSON.stringify({app:id, ...write}),
    }),
  });
  if (!response.ok) {
    const message = {
      401:"Sign in to Launchpad, then check again.",
      409:changed, 413:tooLarge,
      429:"Too many backup requests. Try again in a minute.",
    }[response.status];
    throw new BackupError(message || "Backup unavailable. Check again later.");
  }
  const result = await response.json();
  const {owner, revision, updatedAt, data} = result;
  const valid = data === null ? revision === null && updatedAt === null :
    typeof data === "string" && data.length && typeof revision === "string" && revision.length &&
    Number.isSafeInteger(updatedAt) && updatedAt > 0;
  if (!valid || typeof owner !== "string" || !/^u-[a-f0-9]{64}$/.test(owner))
    throw new BackupError("Invalid backup response. Check again.");
  if (write && (owner !== write.owner || data !== write.data)) throw new BackupError(changed);
  return result;
}

export function installBackup({id, capture, replace, available}) {
  const el = name => document.getElementById("backup-" + name);
  const check = el("check"), put = el("put"), load = el("load"), remove = el("delete");
  const status = el("status");
  if (!check) return;
  let checked = null, busy = false;
  function refresh() {
    check.disabled = busy;
    put.disabled = busy || !checked;
    load.disabled = remove.disabled = busy || !checked?.revision;
  }
  function show({owner, revision, updatedAt}, message) {
    checked = {owner, revision};
    const account = owner.slice(0,10) + "…" + owner.slice(-6);
    status.textContent = message + " · " + account + (revision ? " · " + new Date(updatedAt).toLocaleString() : "");
  }
  function ready() {
    if (!available()) throw new BackupError("Finish editing or pause this app, then try again.");
  }
  function snapshot() {
    const data = capture();
    if (typeof data !== "string" || !data.length) throw new BackupError("No data available for this app.");
    return data;
  }
  function bind(button, progress, run) {
    button.onclick = async () => {
      if (busy || button.disabled) return;
      busy = true;
      refresh();
      try {
        ready();
        if (button === put && checked.revision && !confirm("Replace this backup with the data on this device?")) return;
        if (button === load && !confirm("Load this backup and replace this app’s data on this device? Local changes will be lost.")) return;
        if (button === remove && !confirm("Remove this app’s backup from your ID? Data on this device will stay here.")) return;
        status.textContent = progress;
        ready();
        await run();
      } catch (error) {
        checked = null;
        status.textContent = error instanceof BackupError ? error.message : "Could not finish. Check the backup and try again.";
      } finally {
        busy = false;
        refresh();
      }
    };
  }
  bind(check, "Checking backup…", async () => {
    const result = await request(id);
    show(result, result.revision ? "Backup found" : "No backup yet");
  });
  bind(put, "Saving backup…", async () => {
    const data = snapshot();
    if (new TextEncoder().encode(data).length > 768 * 1024) throw new BackupError(tooLarge);
    const result = await request(id, {...checked, data});
    show(result, "Backup saved");
  });
  bind(load, "Loading backup…", async () => {
    const before = snapshot();
    const result = await request(id);
    if (result.owner !== checked.owner || result.revision !== checked.revision) throw new BackupError(changed);
    // The app stays interactive during the fetch and while a new instance
    // validates the copy. The host repeats this guard just before the swap.
    const stillCurrent = () => available() && capture() === before;
    if (!stillCurrent()) throw new BackupError(edited);
    try { await replace(result.data, stillCurrent); }
    catch {
      throw new BackupError(stillCurrent() ? "Could not open this backup. Check app compatibility and device storage." : edited);
    }
    show(result, "Backup loaded");
  });
  bind(remove, "Removing backup…", async () => {
    const result = await request(id, {...checked, data:null});
    show(result, "Backup removed");
  });
  refresh();
}
