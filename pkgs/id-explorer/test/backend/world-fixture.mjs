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

export async function worlds(t, manifests = [version(1)]) {
  const { send, restart } = await fixture(t, worldPolicy(),
    `import { hostedWorld } from "./src/backend/world.mjs";
     import { counterService } from "./src/backend/counter.mjs";`,
    `if (action === "world") {
       const [instance, actor, method, params, rows] = args;
       let active = true;
       const service = counterService();
       const world = hostedWorld({ storage, pool, instance, now: () => at,
         authority: {
           caller: () => actor,
           allowed: grant => active && deny !== grant.action,
           admitted: (backend, version) => rows.find(row => row.version === version),
           interval: () => deny !== "interval",
         },
         executor: { ...service, run: (m, input) => {
           if (fault === "revoked") active = false;
           if (fault === "crash") throw Error("guest-refused");
           const result = service.run(m, input);
           if (fault === "overspend") result.receipt.fuel = 1000;
           return result;
         } },
       });
       return Response.json(await world[method](...params));
     }`);
  const call = (method, params, at, { instance = "a1", actor = player(1), ...options } = {}) =>
    send("world", [instance, actor, method, params, manifests], at, options);
  return { send, restart, call,
    install: (n = 1, expected = null, at = 0, options) => call("install", [tag(n), expected], at, options),
    turn: (action, input = {}, at = 0, options) => call("turn", [action, input], at, options),
    inspect: (at = 0, options) => call("inspect", [], at, options),
    control: (action, generation, at, options) => call("control", [action, generation], at, options),
  };
}
