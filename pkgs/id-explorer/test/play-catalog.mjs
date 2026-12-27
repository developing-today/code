// Usage: node test/play-catalog.mjs STAGED_TRY_DIRECTORY [APP_ID...]
// Play every staged app the way a visitor would, before publication:
// - start it from the clock, as the player does, and press its own buttons,
//   the commands it names on screen, and some noise. It must never crash;
// - save as play goes on and load each save into a second copy. It must come
//   back as it was: a game that refuses its own save is lost on reload;
// - weigh its largest function. A browser needs gigabytes of memory to compile
//   a function with too many locals and blocks, and a phone closes the tab.
// Every run presses the same keys, so a failure can be repeated by app id.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { WebWasmApp, parseTickIntervals } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { commandPad } from "../player/commands.mjs";

// Chrome used 5 GB on a function of 358 million and stayed under 450 MB at 6.
export const WEIGHT_LIMIT = 12_000_000;
const CLOCK = 1_766_560_000_000n;
const noise = ["w", "a", "s", "d", " ", "Enter", "\u001b[A", "\u001b[B", "\u001b[C", "\u001b[D", "1", "2", "3", "4", "5", "0",
  "x", "q", "e", "r", "f", "g", "h", "t", "z", "reset", "restart", "undo", "redo", "new", "new 7", "next", "retry", "help", "hint",
  "example", "play", "pass", "draw", "roll", "end", "launch", "fire", "step", "wait", ".", "run", "tick", "tick 5", "check", "solve",
  "deal", "back", "trace", "graph", "legend", "records", "stats", "history", "presets", "compare", "pin a", "seed 5", "level 2",
  "stage 2", "export json", "export csv", "-1", "99999999999999999999", "{}", '{"kind":"x"}', "é漢"];
const fillers = ["1", "2", "3", "0", "5", "12", "a", "b", "n", "s", "e", "w", "up", "left", "A1", "cat", "KH", "42.5"];

/** The heaviest function: how many (local, block) pairs a baseline compiler tracks. */
export function functionWeight(bytes) {
  let at = 8, heaviest = { weight: 0, size: 0 };
  const int = () => { let value = 0, shift = 0, byte; do { byte = bytes[at++]; value += (byte & 127) * 2 ** shift; shift += 7; } while (byte > 127); return value; };
  while (at < bytes.length) {
    const section = bytes[at++], length = int(), end = at + length;
    if (section === 10) for (let count = int(); count > 0; count--) {
      const size = int(), stop = at + size;
      let locals = 0, blocks = 0;
      for (let groups = int(); groups > 0; groups--) { locals += int(); at++; }
      while (at < stop) {
        const op = bytes[at++];
        if (op >= 0x02 && op <= 0x04) { blocks++; if ((bytes[at] & 0xc0) === 0x40) at++; else int(); }
        else if (op === 0x0e) for (let targets = int(); targets >= 0; targets--) int();
        else if (op === 0x0c || op === 0x0d || op === 0x10 || op >= 0x20 && op <= 0x24 || op === 0x41 || op === 0x42) int();
        else if (op === 0x11 || op >= 0x28 && op <= 0x3e) { int(); int(); }
        else if (op === 0x3f || op === 0x40) at++;
        else if (op === 0x43) at += 4;
        else if (op === 0x44) at += 8;
        else if (op === 0x1c) at += int();
        else if (op === 0xfc) {
          const sub = int();
          if (sub === 8) { int(); at++; } else if (sub === 10) at += 2; else if (sub === 11) at++;
          else if (sub === 12 || sub === 14) { int(); int(); } else if (sub === 9 || sub === 13 || sub >= 15) int();
        }
      }
      if (locals * blocks > heaviest.weight) heaviest = { weight: locals * blocks, size };
      at = stop;
    }
    at = end;
  }
  return heaviest;
}

/** Commands an app names in its own words: quoted text, button actions and lists such as "roll | hold". */
export function namedCommands(view, pick) {
  const found = new Set();
  let text = view;
  try {
    const doc = JSON.parse(view);
    for (const action of doc?.actions ?? []) found.add(String(action.action ?? action.id));
    text = JSON.stringify(doc.root ?? doc.rows ?? doc).replaceAll("\\n", "\n");
  } catch { /* A plain text view. */ }
  for (const [, quoted] of text.matchAll(/["'`“]([a-z][a-z0-9 .<>+\-/|#]{0,40})["'`”]/gi)) found.add(quoted);
  for (const line of text.split("\n")) if (/[|,/]/.test(line) && line.length < 400)
    for (const part of line.split(/\s*[|,;:()[\]]\s*|\s{2,}| or | - /)) if (part.length < 44 && /^[a-z?0-9+]/i.test(part)) found.add(part.trim());
  return [...found].slice(0, 80).map(command => command.replace(/<[^>]*>|\[[^\]]*\]/g, () => pick(fillers)));
}

/** Play one module. Throws with the last keys pressed when it crashes or loses a save. */
export async function playModule(id, bytes, { runs = 3, steps = 120 } = {}) {
  const module = await WebAssembly.compile(bytes);
  const buttons = [...midway.get(id)?.keys ?? [], ...commandPad(id)?.keys ?? []].map(([key]) => key);
  const saves = { checked: 0 };
  for (let run = 1; run <= runs; run++) {
    const seed = CLOCK + BigInt(run * 7919);
    let state = run * 7919;
    const below = n => { state = Math.imul(state, 1103515245) + 12345 >>> 0; return Math.floor(state / 2 ** 32 * n); };
    const pick = list => list[below(list.length)];
    const app = await WebWasmApp.fromModule(module, seed), copy = await WebWasmApp.fromModule(module, 1n);
    const pressed = [];
    try {
      let named = namedCommands(app.view(), pick);
      if (app.wants().subscribe.includes("players"))
        app.sendHostEvent({ cap: "players", event: "joined", participant: { id: 1, name: "p1" } });
      for (let step = 1; step <= steps; step++) {
        const [interval] = parseTickIntervals(app.wants());
        if (interval && below(4) === 0) {
          pressed.push("(clock)");
          app.sendHostEvent({ cap: "time.tick", interval, now: Number(CLOCK) + step * interval });
        } else {
          const roll = below(100);
          const key = roll < 55 && named.length ? pick(named) : roll < 80 && buttons.length ? pick(buttons) : pick(noise);
          pressed.push(key);
          app.update(below(8) ? 1 : 2, key);
        }
        const view = app.view();
        JSON.parse(app.recordsRaw() || "{}");
        if (step % 7 === 0) named = namedCommands(view, pick);
        if (step % 20 === 0) {
          const saved = app.snapshot();
          if (!saved || saved === "{}") continue;
          copy.restore(saved);
          saves.checked++;
          const back = copy.snapshot();
          if (back !== saved) throw new Error(`a save did not load again: ${saved.slice(0, 80)} came back as ${back.slice(0, 80)}`);
          copy.view();
        }
      }
    } catch (error) {
      throw new Error(`${error.message} (seed ${seed}, after ${pressed.slice(-6).map(key => JSON.stringify(key)).join(" ")})`, { cause: error });
    }
  }
  return saves;
}

export async function playCatalog(root, only = []) {
  const catalog = JSON.parse(await readFile(join(root, "player", "catalog.json"), "utf8"));
  const failures = [];
  let played = 0, saves = 0, heaviest = { weight: 0 };
  for (const { id } of catalog) {
    if (only.length && !only.includes(id)) continue;
    const bytes = await readFile(join(root, "player", "apps", id + "-web.wasm"));
    const { weight, size } = functionWeight(bytes);
    if (weight > heaviest.weight) heaviest = { id, weight };
    if (weight > WEIGHT_LIMIT) failures.push(`${id}: one function of ${size} bytes is too heavy for a browser to compile ` +
      `(weight ${weight}, limit ${WEIGHT_LIMIT}). Keep its largest steps apart with RocApart.run.`);
    else try { saves += (await playModule(id, bytes)).checked; played++; }
    catch (error) { failures.push(`${id}: ${error.message}`); }
  }
  if (failures.length) throw new Error("Playing the catalog failed:\n" + failures.join("\n"));
  return { played, saves, heaviest: `${heaviest.id} ${heaviest.weight}` };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , root, ...only] = process.argv;
  if (!root || root.startsWith("-")) throw Error("Usage: node test/play-catalog.mjs STAGED_TRY_DIRECTORY [APP_ID...]");
  console.log("Played the staged catalog", await playCatalog(root, only));
}
