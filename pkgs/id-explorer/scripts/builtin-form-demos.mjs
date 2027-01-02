import { checkDemoSlot } from "./builtin-demo-slot.mjs";
// Private publisher. Reuse the first-party examples behind the actual
// forms. There are no submitted field values or scraped guest commands.
import { commands } from "../player/commands.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { jobCommands, readJob, tools } from "../player/touch/tools.mjs";

function inputs(id, text) {
  if (id === "issue-board" && text.startsWith("create ")) {
    return [JSON.stringify({ kind: "Create", id: 1, title: text.slice("create ".length) })];
  }
  if (id === "sketch" || id === "mind-map") return commands(id, text);
  return [text];
}

const LOCAL_PRESET_FORM_APPS = new Set([
  "issue-board",
  "sticky-didit",
  "irc",
  "lounge",
  "vault",
  "workspace-pages",
  "forums",
  "microblog",
  "photo-feed",
  "guildhall-frontier",
]);

export function formDemo(id) {
  if (typeof id !== "string" || !Object.hasOwn(tools, id)) throw Error("builtin-form");
  const jobs = tools[id].map(readJob);
  // Adding a mind-map node needs the running guest's current layout.
  // Demonstrate linking and renaming existing nodes without inventing it.
  const actions = [];
  // The normal timer uses the host clock. Keep this authored run offline.
  if (id === "timers") actions.push({ op: "input", participant: 1, text: "manual 1766560000000" });
  for (const job of jobs) {
    for (const text of jobCommands(job)) {
      if (id === "mind-map" && text.startsWith("add ")) continue;
      const events = inputs(id, text);
      if (!events.length) throw Error("builtin-form");
      for (const event of events) actions.push({ op: "input", participant: 1, text: event });
    }
  }
  if (!actions.length) throw Error("builtin-form");
  // These guests select their local preset before the first wants check.
  // Never grant the demo a live channel.
  const seed = LOCAL_PRESET_FORM_APPS.has(id) ? "18446744073709551615" : "13";
  return { seed, actions };
}

// The trusted publisher selects the catalog slot and the independently
// admitted build. captureDemo rechecks the actual bytes on every pass.
// Its returned graph ID, never this recipe, belongs in the manifest.
export async function captureFormDemo(entry, release, host) {
  checkDemoSlot(entry, release);
  const { record, signature, bytes } = release;
  return captureDemo({ record, signature, bytes }, host, formDemo(entry.id));
}
