// Signed playthroughs from the first-party portable preview builder.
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
// Clock plans are authored for the fixed seed and moves below. The isolated
// player checks every tick against the live guest subscription. No recipe
// can ask the system clock or execute a guest-provided command.
const timed = new Map([
  ["centipede-trail", 250], ["berzerk-rooms", 250], ["lemming-rescue", 250],
  ["cave-copter", 250], ["bomber-arena", 250], ["particle-playground", 150],
  ["domino-topple", 200], ["fish-tank-sim", 250], ["bridge-builder", 250],
  ["marble-roll", 120], ["maze-race", 300], ["river-crossing", 500],
  ["tower-defense-grid", 500], ["orbit-arcade", 500],
  ["honey-run", n => n < 10 ? 460 : 400], ["pinwheel-pier", 430],
  ["rain-diver", 510], ["crank-castle", 1200], ["night-ferryman", 500],
  ["dockyard-dash", n => n < 5 ? 600 : n < 12 ? 480 : 360],
  ["switchback", n => 300 - 2 * n], ["lantern-karts", 300],
  ["drift-salvage", 350], ["bellhop-peak", n => 320 - 20 * Math.floor(n / 4)],
  ["cart-runner", 120], ["defender-scroll", 80],
]);
const offline = new Set(["territory", "glass-orchard", "loomdeep", "sonar-hunt", "tide-lines"]);
const localSeed = "18446744073709551615";
const recorded = new Set([
  "asteroids", "bricks", "light-trails", "pacifism", "paddle-ball", "space-invaders",
]);

function preview(id, tape) {
  let elapsed = 0, ticks = 0;
  const actions = [];
  for (const key of tape) {
    let interval;
    if (key === "." && timed.has(id)) {
      const plan = timed.get(id);
      interval = typeof plan === "number" ? plan : plan(ticks);
    } else if (key.startsWith('{"cap":') && recorded.has(id)) {
      const event = JSON.parse(key);
      if (event.cap !== "time.tick" || event.now !== elapsed + event.interval)
        throw Error("builtin-game-clock");
      interval = event.interval;
    } else {
      if (key === "." || key === "?" || key.startsWith('{"cap":')) throw Error("builtin-game-input");
      actions.push({ op: "input", participant: seated.has(id) ? 1 + actions.length % 2 : 1, text: key });
      continue;
    }
    if (!Number.isSafeInteger(interval) || interval < 1) throw Error("builtin-game-clock");
    elapsed += interval;
    actions.push({ op: "tick", interval, now: elapsed });
    // Keep this listing excerpt inside the existing guest fuel budget.
    if (++ticks === 16) break;
  }
  return actions;
}

function add(id, keys, seed) {
  if (recipes.has(id) || !keys.length || keys.length > 1024 ||
      keys.some(key => typeof key !== "string" || !key.length)) throw Error("builtin-game");

  recipes.set(id, { seed: String(seed), keys: [...keys] });
}
for (const [id, tape] of routes) {
  if (!offline.has(id) && midway.get(id).caps.includes("time.tick")) subscribed.add(id);
  // The portable host maps ~ to a participant command, never a clock event.
  add(id, Array.from(tape, key => key === "~" ? "tick" : key), offline.has(id) ? localSeed : 0);
}
for (const [id, tape] of Object.entries(plays)) {
  if (seated.has(id)) add(id, seated.get(id), localSeed);
  else if (id === "territory") add(id, tape.slice(1), localSeed);
  else if (!midway.has(id)) add(id, tape, seeds[id] ?? 0);
}

export const gameDemoIds = Object.freeze([...recipes.keys()]);
export function gameDemo(id) {
  const recipe = recipes.get(id);
  if (!recipe) throw Error("builtin-game");
  // The signed Reef Rush preview ends at the first kelp bed. The full
  // four-bed playthrough is retained separately in the game oracle.
  const keys = id === "reef-rush" ? recipe.keys.slice(0, 22) : recipe.keys;
  const actions = preview(id, keys);
  const clock = subscribed.has(id) || timed.has(id) || recorded.has(id);
  return { seed: recipe.seed, actions, ...(clock && { clock: "recorded" }) };
}

export async function captureGameDemo(entry, release, host) {
  checkDemoSlot(entry, release);
  const { record, signature, bytes } = release;
  return captureDemo({ record, signature, bytes }, host, gameDemo(entry.id));
}
