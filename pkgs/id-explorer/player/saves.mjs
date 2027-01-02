// Explicitly opt in guests with a self-contained JSON model. A game or
// document with an empty snapshot or external services needs its own adapter.
const LEGACY_APP_IDS = new Map([
  ["obsidian", "vault"],
  ["jira", "issue-board"],
  ["phpbb", "forums"],
]);
export const portable = new Set([
  "checklist", "vault", "sheets", "issue-board", "mind-map", "sticky-didit",
  "forums", "irc", "calc-basic", "sketch", "cloud-cobbler", "basalt-borough",
]);
const format = "id.player-save/v1";
const utf8 = new TextEncoder();
export const maxBytes = 512 * 1024;

const fields = new Set(["state", "player", "seats", "opponent", "seed", "order"]);
export function validProgress(app, text) {
  if (typeof text !== "string" || text.length > maxBytes || utf8.encode(text).length > maxBytes) return false;
  let data;
  try { data = JSON.parse(text); } catch { return false; }
  // The guest validates its own snapshot on restore. Midway games also
  // produce non-JSON replay strings and pipe-delimited world snapshots.
  if (typeof data?.state !== "string" || !data.state || data.state === "{}" ||
      Object.keys(data).some(key => !fields.has(key))) return false;
  const { player, seats, opponent, seed, order } = data;
  const limit = app === "territory" ? 8 : 4;
  const seat = n => Number.isInteger(n) && n >= 1 && n <= limit;
  return (player === undefined || seat(player)) &&
    (seats === undefined || (Array.isArray(seats) && seats.length <= limit &&
      seats.every(seat) && new Set(seats).size === seats.length)) &&
    (opponent === undefined || ["shared", "easy", "tactical", "club", "master"].includes(opponent)) &&
    (seed === undefined || (typeof seed === "string" && /^\d{1,16}$/.test(seed))) &&
    (order === undefined || (Array.isArray(order) && order.length === 4 &&
      order.every(n => Number.isInteger(n) && n >= 0 && n < 4) && new Set(order).size === 4));
}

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
  const canonicalApp = LEGACY_APP_IDS.get(data?.app) ?? data?.app;
  if (data?.format !== format || !portable.has(canonicalApp))
    throw new SaveError("Choose a Launchpad save file.");
  if (canonicalApp !== meta.id)
    throw new SaveError("This save belongs to " + canonicalApp + ". Open that app to use it.");
  if (data.version !== meta.version)
    throw new SaveError("This save needs a different version of the app.");
  bounded(data.snapshot);
  if (data.sha256 !== await digest(data)) throw new SaveError("This save is damaged or incomplete.");
  checkSnapshot(data.snapshot);
  return data.snapshot;
}

// Do not rebuild recovered files from the open guest. After an upgrade the
// only available copy may be unreadable by the current version.
export function recoverSaved(meta, text) {
  if (text === null) throw new SaveError("There is no saved copy here.");
  bounded(text);
  if (new TextDecoder("utf-8",{ignoreBOM:true}).decode(utf8.encode(text)) !== text)
    throw new SaveError("This copy cannot be downloaded as UTF-8 without changing it.");
  return new File([text], meta.id + ".saved.id-save.json", {type:"application/json"});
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

// Before #21857 Checklist wrote CHK1 without the display locale. Compare
// against the guest's canonical bytes so dropped operations, normalized
// counters, unknown fields and even duplicate keys still fail closed.
export async function stageChecklistActivity(snapshot, instantiate) {
  const candidate = await instantiate();
  candidate.restore(snapshot);
  const next = candidate.snapshot();
  const legacy = next.startsWith('{"v":"CHK1",') && !next.includes(',"challenge":') &&
    next.replace(',"locale":"en-US","steps":', ',"steps":') === snapshot;
  if ((next !== snapshot && !legacy) || !candidate.view())
    throw new SaveError("The app could not reopen this exact copy.");
  return candidate;
}

// CHIP-8 v1 predates cartridge metadata. The guest already restores v1,
// but writes v2 afterwards. Project only the exact defaults it adds back
// out, retaining every historic byte (including 64-bit numeric tokens).
export async function stageChip8Activity(snapshot, instantiate) {
  bounded(snapshot);
  const candidate = await instantiate();
  candidate.restore(snapshot);
  const next = candidate.snapshot();
  const nope = () => new SaveError("The app could not reopen this exact copy.");
  if (!candidate.view()) throw nope();
  if (next === snapshot) return candidate;
  const oldPrefix = '{"v_ver":1,';
  const newPrefix = '{"v_ver":2,';
  if (!snapshot.startsWith(oldPrefix) || !next.startsWith(newPrefix)) throw nope();
  const rng = /,"rng":(0|[1-9]\d{0,19}),"demo":[0-3],/.exec(next)?.[1];
  if (rng === undefined) throw nope();
  const extension = ',"cart_id":"","cart_digest":"","cart_profile":"chip8","cart_rom":"","cart_seed":' +
    rng + ',"running":false,"tickrate":10';
  const start = next.indexOf(extension);
  if (start < 0 || !/^(?:\}|,"chal_phase":)/.test(next.slice(start + extension.length))) throw nope();
  const without = oldPrefix + next.slice(newPrefix.length, start) + next.slice(start + extension.length);
  if (without !== snapshot) throw nope();
  return candidate;
}

// Old Resistor Code saves used just the canonical decode command or a
// seven-field challenge. The current guest validates both formats but adds
// status/tier fields on serialization. Allow only those exact additions.
export async function stageResistorActivity(snapshot, instantiate) {
  bounded(snapshot);
  const candidate = await instantiate();
  candidate.restore(snapshot);
  const next = candidate.snapshot();
  const nope = () => new SaveError("The app could not reopen this exact copy.");
  if (!candidate.view()) throw nope();
  if (next === snapshot) return { candidate, legacyCommand: "" };

  const decode = "(?:bands[456]|smd|eia96) [a-zA-Z0-9. -]+";
  const legacyDecode = new RegExp("^" + decode + "$").test(snapshot);
  const legacyRound = new RegExp("^(challenge-state(?: (?:0|[1-9][0-9]*)){6} ([01]))( " + decode + ")?$").exec(snapshot);
  if (/[\r\n]/.test(snapshot) || (!legacyDecode && !legacyRound)) throw nope();
  const expected = legacyDecode ? snapshot :
    legacyRound[1] + " 0 " + legacyRound[2] + " 0" + (legacyRound[3] ?? "");
  const marker = expected + "\n#status 1 ";
  const status = next.slice(marker.length);
  if (!next.startsWith(marker) || !status || /[\r\n]/.test(status)) throw nope();
  // Reverse encoding once stored the same text as a forward decode. Do not
  // fabricate the original mode, value formatting or tolerance selection.
  return { candidate, legacyCommand: legacyDecode ? snapshot : "" };
}

// Subnet Calculator's v0.1.0 workspace predates Panel.keep_status. Let
// only that exact legacy body acquire the status emitted by the current
// guest; a reset, different command, schema drift or lost field still fails.
export async function stageSubnetActivity(snapshot, instantiate) {
  const candidate = await instantiate();
  candidate.restore(snapshot);
  const next = candidate.snapshot();
  if (!candidate.view()) throw new SaveError("The app could not reopen this exact copy.");
  if (next === snapshot) return { candidate, legacyCommand: "" };
  const marker = "\n#status ";
  let old;
  try { old = JSON.parse(snapshot); } catch {}
  const keys = ["app_id", "command", "pinned", "rev", "schema", "v"];
  if (!old || Object.keys(old).sort().join(",") !== keys.join(",") ||
      old.schema !== "id.workspace/v1" || old.v !== 1 || old.app_id !== "subnet-cidr" ||
      typeof old.command !== "string" || old.command.length > 16384 ||
      typeof old.pinned !== "boolean" || !Number.isSafeInteger(old.rev) || old.rev < 0 ||
      !next.startsWith(snapshot + marker) ||
      !/^[01] [^\r\n]*$/.test(next.slice(snapshot.length + marker.length)))
    throw new SaveError("The app could not reopen this exact copy.");
  // The old guest accepted a bare address or the ipv4 alias. The
  // Network form is written as a "cidr " template; map only these exact
  // spellings after the restored guest has already validated the bytes.
  const network = /^(?:(?:ipv4|cidr) )?(\d{1,3}(?:\.\d{1,3}){3}(?:\/\d{1,2})?)$/i.exec(old.command);
  return { candidate, legacyCommand: network ? "cidr " + network[1] : old.command };
}

const moved = "The saved copy changed in another tab. Check the latest copy and try again.";

// Rehearse the original as well as the new session before offering replacement.
// A version number alone cannot guarantee that a guest can still read its data.
export async function checkPrevious(meta, previous, instantiate) {
  if (previous === null) return;
  try {
    await stageCopy(await decodeSave(meta, previous), instantiate);
  } catch {
    throw new SaveError("This version cannot reopen the saved copy. Download saved copy before removing it, or download this session separately.");
  }
}

function download(output) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(output);
  a.download = output.name;
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),30000);
}

// User-initiated local file handoff. Does not upload or persist bytes.
export function downloadLocalText(text, filename, mimeType) {
  download(new File([text], filename, { type: mimeType }));
}

// Keep the disposable guest's PDF handoff separate from normal UI records.
export function readLocalPdf(record) {
  if (record?.app_id !== "docs-viewer" || record.format !== "id.local-pdf/v1" ||
      typeof record.pdf !== "string" || record.pdf.length > maxBytes ||
      !record.pdf.startsWith("%PDF-1.4\n")) return null;
  const bytes = utf8.encode(record.pdf);
  if (record.pdf_bytes !== bytes.length || bytes.length > maxBytes) return null;
  const xref = /\nstartxref\n([0-9]+)\n%%EOF\n?$/.exec(record.pdf);
  if (!xref) return null;
  const offset = Number(xref[1]);
  if (!Number.isSafeInteger(offset) || offset < 0 || offset + 5 >= bytes.length ||
      new TextDecoder().decode(bytes.subarray(offset, offset + 5)) !== "xref\n") return null;
  return record.pdf;
}

// The guest emits complete, already escaped vCard lines. Reject anything
// outside the export response shape instead of guessing at status strings.
export function contactsVCard(lines) {
  if (!lines.length || lines.some(line => typeof line !== "string" || /[\r\n\0]/.test(line))) return null;
  let cursor = 0;
  while (cursor < lines.length) {
    if (lines[cursor++] !== "BEGIN:VCARD" || lines[cursor++] !== "VERSION:4.0" ||
        !lines[cursor++]?.startsWith("FN:")) return null;
    while (/^(?:NICKNAME|EMAIL|TEL|NOTE|X-ID-KEY|X-ID-VERIFIED):/.test(lines[cursor] ?? "")) cursor++;
    if (lines[cursor++] !== "END:VCARD") return null;
  }
  return lines.join("\r\n") + "\r\n";
}

export function installSaves(meta, {current, instantiate, replace, storage=()=>localStorage, saved}) {
  if (!portable.has(meta.id)) return;
  const el = id => document.getElementById(id);
  const key = format + "/" + meta.id;
  const message = el("copy-status");
  const file = el("copy-file");
  const actions = el("copy-actions");
  const slot = () => storage().getItem(key);
  function refresh() {
    let exists = false;
    try { exists = slot() !== null; } catch { /* File transfer still works. */ }
    el("copy-load").disabled = el("copy-clear").disabled = el("copy-backup").disabled = !exists;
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
  async function open(text, stored = false) {
    const snapshot = await decodeSave(meta,text);
    const candidate = await stageCopy(snapshot,instantiate);
    if (stored && slot() !== text) throw new SaveError(moved);
    if (!confirm("Replace this open local session? Any unsaved edits will be lost.")) {
      message.textContent = "Open cancelled. The current session is unchanged.";
      return;
    }
    if (stored && slot() !== text) throw new SaveError(moved);
    replace(candidate);
    message.textContent = "Opened in this tab. The saved copy is unchanged.";
  }
  action("copy-save", async () => {
    const previous = slot();
    await checkPrevious(meta, previous, instantiate);
    const text = await capture();
    if (slot() !== previous) throw new SaveError(moved);
    if (previous !== null && !confirm("Replace the saved copy for this app in this browser?")) return;
    if (slot() !== previous) throw new SaveError(moved);
    storage().setItem(key, text);
    saved?.();
    message.textContent = "Saved in this browser.";
  });
  action("copy-load", () => open(slot(), true));
  action("copy-backup", () => {
    download(recoverSaved(meta, slot()));
    message.textContent = "Requested the saved file as stored. Check your download before removing the copy. The file may need an older version.";
  });
  action("copy-clear", () => {
    const previous = slot();
    if (!confirm("Remove the saved copy? Download it first if you still need it. The open session will stay here.")) return;
    if (slot() !== previous) throw new SaveError(moved);
    storage().removeItem(key);
    message.textContent = "Saved copy removed.";
  });
  async function makeFile() {
    return new File([await capture()], meta.id + ".id-save.json", {type:"application/json"});
  }
  action("copy-download", async () => {
    download(await makeFile());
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
  window.addEventListener("id-saves-restored",e=>{ if (e.detail?.kind==="app") refresh(); });
  refresh();
  el("copies").hidden = false;
}
