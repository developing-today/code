// Input-only playthroughs from the first-party portable preview builder.
// A host clock, presence event or adaptive practice move needs a different
// recording path. Never replace or drop such a step to make a tape pass.
import { routes } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { plays, seeds } from "../legacy-plays.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { checkDemoSlot } from "./builtin-demo-slot.mjs";

const recipes = new Map();
function add(id, keys, seed) {
  if (recipes.has(id) || !keys.length || keys.length > 1024 ||
      keys.some(key => typeof key !== "string" || !key.length)) throw Error("builtin-game");
  if (keys.some(key => key === "." || key === "?" || key.startsWith('{"cap":'))) return;
  recipes.set(id, { seed: String(seed), keys: [...keys] });
}
for (const [id, tape] of routes) {
  if (midway.get(id).caps.length) continue;
  // The portable host maps ~ to a participant command, never a clock event.
  add(id, Array.from(tape, key => key === "~" ? "tick" : key), 0);
}
for (const [id, tape] of Object.entries(plays)) {
  if (!midway.has(id)) add(id, tape, seeds[id] ?? 0);
}

export const gameDemoIds = Object.freeze([...recipes.keys()]);
export function gameDemo(id) {
  const recipe = recipes.get(id);
  if (!recipe) throw Error("builtin-game");
  return { seed: recipe.seed, actions: recipe.keys.map(text => ({ op: "input", participant: 1, text })) };
}

export async function captureGameDemo(entry, release, host) {
  checkDemoSlot(entry, release);
  const { record, signature, bytes } = release;
  return captureDemo({ record, signature, bytes }, host, gameDemo(entry.id));
}
