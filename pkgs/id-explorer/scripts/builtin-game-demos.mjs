// Input-only playthroughs from the first-party portable preview builder.
// A presence event, wall clock or adaptive move needs a different path.
// Only publisher inputs and explicitly authorized subscriptions are used.
import { routes } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { plays, seeds } from "../legacy-plays.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { checkDemoSlot } from "./builtin-demo-slot.mjs";

const recipes = new Map();
const subscribed = new Set(["trio-drop", "lunar-lander", "snake-arena"]);
const seated = new Map([
  ["checkers", ["a3b4", "d6c5", "b4d6"]],
  ["chess", ["[Up]", "[Up]", "e2e4", "e7e5"]],
]);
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
  if (seated.has(id)) add(id, seated.get(id), "18446744073709551615");
  else if (!midway.has(id)) add(id, tape, seeds[id] ?? 0);
}

export const gameDemoIds = Object.freeze([...recipes.keys()]);
export function gameDemo(id) {
  const recipe = recipes.get(id);
  if (!recipe) throw Error("builtin-game");
  // The signed Reef Rush preview ends at the first kelp bed. The full
  // four-bed playthrough is retained separately in the game oracle.
  const keys = id === "reef-rush" ? recipe.keys.slice(0, 22) : recipe.keys;
  const actions = keys.map((text, i) => ({
    op: "input", participant: seated.has(id) ? 1 + i % 2 : 1, text,
  }));
  return { seed: recipe.seed, actions, ...(subscribed.has(id) && { clock: "recorded" }) };
}

export async function captureGameDemo(entry, release, host) {
  checkDemoSlot(entry, release);
  const { record, signature, bytes } = release;
  return captureDemo({ record, signature, bytes }, host, gameDemo(entry.id));
}
