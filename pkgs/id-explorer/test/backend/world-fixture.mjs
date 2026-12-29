import { cost, fixture, policy, tag } from "./fixture.mjs";

export function worldPolicy() {
  const config = policy();
  const sized = n => cost(n, 65536 * n, 2048 * n, 100 * n);
  config.capacity = sized(100);
  for (const row of config.budgets) Object.assign(row, { hard: sized(85), base: sized(30) });
  for (const row of config.slots) row.ceiling = sized(80);
  return config;
}

export const player = (id, app = 91) => ({ kind: "app", id: tag(id), artifact: tag(app) });
export const version = (n, extra = {}) => ({
  version: tag(n), artifact: tag(n + 40), publisher: tag(33), backend: "garden", abi: "id.backend/v1",
  codec: "counter", service: "counter", maxSteps: 3, stepMs: 100, maxStateBytes: 128, idle: "pure",
  budget: cost(8, 65536, 2048, 100), clients: [tag(91), tag(92)], callers: [tag(93)],
  effects: [], schedule: null, ...extra,
});
export const request = (sequence, payload = "5") => ({ sequence, payload });

export const grant = () => ({
  id: tag(200), actor: tag(54), abi: "id.backend.call/v1", operation: "input", maxBytes: 32, expires: 4000,
  source: { backend: "grove", shard: "east", instance: "b1", version: tag(8), generation: 1 },
  target: { backend: "garden", shard: "east", instance: "a1", version: tag(1), generation: 1 },
});
export const caller = () => ({ actor: { kind: "backend", id: tag(54), artifact: tag(93) }, link: grant() });

export async function worlds(t, manifests = [version(1)], config = worldPolicy()) {
  const { send, restart } = await fixture(t, config,
    `import { hostedWorld } from "./src/backend/world.mjs";
     import { counterService } from "./src/backend/counter.mjs";`,
    `if (action === "world") {
       const [instance, actor, method, params, rows, link, { retryLeaseMs, replyMs }] = args;
       let active = true, relocated = false, time = at;
       const region = id => policy.slots.find(slot => slot.instance === id)?.region;
       const service = counterService();
       const world = hostedWorld({ storage, pool, instance, retryLeaseMs, now: () => time,
         authority: {
           caller: () => actor,
           link: () => link,
           region: id => relocated && id === link?.source.instance ? "moved" : region(id),
           allowed: grant => active && deny !== grant.action && grant.region === region(grant.instance),
           admitted: (backend, version) => rows.find(row => row.version === version),
           interval: () => deny !== "interval",
         },
         executor: { ...service, run: (m, input) => {
           if (fault === "revoked") active = false;
           if (fault === "withdraw-link") link.expires = at;
           if (fault === "move-source") relocated = true;
           if (fault === "crash") throw Error("guest-refused");
           const result = service.run(m, input);
           time += replyMs;
           if (fault === "overspend") result.receipt.fuel = 1000;
           return result;
         } },
       });
       return Response.json(await world[method](...params));
     }`);
  const call = (method, params, at,
    { instance = "a1", actor = player(1), link, retryLeaseMs, replyMs = 0, ...options } = {}) =>
    send("world", [instance, actor, method, params, manifests, link, { retryLeaseMs, replyMs }], at, options);
  return { send, restart, call,
    install: (n = 1, expected = null, at = 0, options) => call("install", [tag(n), expected], at, options),
    turn: (action, input = {}, at = 0, options) => call("turn", [action, input], at, options),
    inspect: (at = 0, options) => call("inspect", [], at, options),
    control: (action, generation, at, options) => call("control", [action, generation], at, options),
  };
}
