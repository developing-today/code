import { WebWasmApp } from "../runtime.mjs";
import { validMine } from "./mine-engine.mjs";

const keys = [0, 1, 2].map(i => "id.loomdeep.hollow.v1." + i);
const format = "id.loomdeep.hollow/v1";
const limit = 128 * 1024;
const unavailable = "Device storage is unavailable or full. Download a save before leaving.";
const stale = "Another tab changed this slot. Download your copy before reopening it.";
const invalid = "This Bell Hollow save is damaged or incompatible. Pick another slot or import a backup.";

// FNV-1a detects accidental corruption, including a changed tile that is
// still a legal material. Local saves never attest to a score or identity.
function checksum(town, mode, mine) {
  const data = JSON.stringify([town, mode, mine]);
  let hash = 2166136261;
  for (let i = 0; i < data.length; i++) hash = Math.imul(hash ^ data.charCodeAt(i), 16777619);
  return (hash >>> 0).toString(16).padStart(8, "0");
}

function fits(text) {
  return typeof text === "string" && text.length <= limit && new TextEncoder().encode(text).length <= limit;
}

function townText(town) {
  return typeof town === "string" && town.length <= 1024 && town.startsWith("BH1|");
}

function check(app, mine, mode) {
  if (![0, 1, 2].includes(mode)) throw new Error(invalid);
  if (mine === null) return;
  if (!mine || mine.mode !== mode || mine.ended !== "" || !validMine(mine, app.records()))
    throw new Error(invalid);
}

function exportText(app, mine, mode) {
  check(app, mine, mode);
  const town = app.snapshot();
  if (!townText(town)) throw new Error(invalid);
  const text = JSON.stringify({ format, town, mode, mine, checksum: checksum(town, mode, mine) });
  if (!fits(text)) throw new Error("A Bell Hollow save must fit in 128 KB.");
  return text;
}

function key(i) {
  if (!Number.isInteger(i) || i < 0 || i >= keys.length) throw new RangeError("Choose save slot 1, 2 or 3.");
  return keys[i];
}

export function createSaves(storage, module) {
  let selected = -1;
  let expected;
  const seen = new Map();

  function fresh() {
    const ex = new WebAssembly.Instance(module).exports;
    const app = new WebWasmApp(ex, ex.web_init(1n));
    return { app, mine: null, mode: 0 };
  }

  function parse(text) {
    if (!fits(text)) throw new Error("A Bell Hollow save must fit in 128 KB.");
    try {
      const file = JSON.parse(text);
      if (file?.format !== format || Object.keys(file).length !== 5) throw new Error();
      const { town, mode, mine } = file;
      if (!townText(town) || file.checksum !== checksum(town, mode, mine)) throw new Error();
      // Roc falls back to a new town on invalid input. Require exact
      // round-trip equality before offering to replace a working game.
      const { app } = fresh();
      app.restore(town);
      if (app.snapshot() !== town) throw new Error();
      check(app, mine, mode);
      return { app, mine, mode };
    } catch {
      throw new Error(invalid);
    }
  }

  // null means an empty slot, undefined means blocked storage. A tab
  // opened without read access must never overwrite a previously hidden save.
  function read(i) {
    const name = key(i);
    try { return storage?.getItem(name); }
    catch { return undefined; }
  }

  function list() {
    return keys.map((_, i) => {
      const text = read(i);
      seen.set(i, text);
      if (text == null) return { status: "empty" };
      try {
        const { app, mode, mine } = parse(text);
        const { layer, trips } = app.records();
        return { status: "ok", layer, trips, mode, mining: !!mine };
      } catch {
        return { status: "invalid" };
      }
    });
  }

  function open(i) {
    const text = read(i);
    seen.set(i, text);
    const state = text == null ? fresh() : parse(text);
    selected = i;
    expected = text;
    return state;
  }

  function write(i, old, text) {
    const current = read(i);
    if (current === undefined || old === undefined) throw new Error(unavailable);
    if (current !== old) throw new Error(stale);
    if (text === current) return;
    try {
      // Keep the town and its active cargo in one atomic storage entry.
      if (text === null) storage.removeItem(key(i));
      else storage.setItem(key(i), text);
    } catch {
      throw new Error(unavailable);
    }
    seen.set(i, text);
  }

  function save(app, mine, mode) {
    const text = exportText(app, mine, mode);
    write(selected, expected, text);
    expected = text;
  }

  function reset(i) {
    const state = fresh();
    const old = i === selected ? expected : seen.has(i) ? seen.get(i) : read(i);
    if (storage) write(i, old, null);
    else key(i);
    selected = i;
    expected = storage ? null : undefined;
    return state;
  }

  return { list, open, save, exportText, parse, reset };
}
