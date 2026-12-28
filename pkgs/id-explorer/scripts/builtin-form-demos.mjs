// Private publisher. Reuse the first-party examples behind the actual
// forms. There are no submitted field values or scraped guest commands.
import { commands } from "../player/commands.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { jobCommands, readJob, tools } from "../player/touch/tools.mjs";

function inputs(id, text) {
  if (id === "jira") return [JSON.stringify({ kind: "Create", id: 1, title: text.replace(/^create /, "") })];
  if (id === "sketch" || id === "mind-map") return commands(id, text);
  return [text];
}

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
  // These two guests select their local preset before the first wants
  // check. Never grant the demo a live channel.
  const seed = id === "jira" || id === "sticky-didit" ? "18446744073709551615" : "13";
  return { seed, actions };
}

// The trusted publisher selects the catalog slot and the independently
// admitted build. captureDemo rechecks the actual bytes on every pass.
// Its returned graph ID, never this recipe, belongs in the manifest.
export async function captureFormDemo(entry, release, host) {
  const { id, service, wasmSha256 } = entry;
  const { record, signature, bytes } = release;
  if (service !== false || typeof record !== "string" || record.length > 65536)
    throw Error("builtin-form-release");
  const pin = JSON.parse(record);
  if (pin.route !== "first-party" || !pin.sourceId || pin.buildSha256 !== wasmSha256)
    throw Error("builtin-form-release");
  return captureDemo({ record, signature, bytes }, host, formDemo(id));
}
