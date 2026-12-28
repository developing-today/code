// Durable workerd custody, separate host SQLite and an in-memory private
// service binding. The test driver supplies fault injections, never a guest.
import { backendOperator } from "../../src/backend/placement.mjs";
import { catalogDb } from "../catalog-db.mjs";
import { fixture, tag } from "./fixture.mjs";

export async function placement(t, { config, manifest, initial, executor, admitted, instance }) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const grant = tag(321);
  const slot = config.slots.find(s => s.instance === instance);
  const control = { sender: grant, enabled: true, launches: 0, requests: 0, region: slot.region };
  function receiver() {
    return backendOperator({ storage, region: control.region, authenticate: () => control.sender, admitted,
      allowed: (action, ticket) => (action === "drain" || control.enabled) && ticket.grant === grant &&
        ticket.backend === manifest.backend && ticket.shard === slot.shard && ticket.instance === instance &&
        ticket.version === manifest.version,
      executor: { async run(m, input) {
        ++control.launches;
        control.started?.();
        if (control.wait) await control.wait;
        return executor.run(m, input);
      } } });
  }
  let receive = receiver();
  const channel = async request => {
    ++control.requests;
    const replay = request.clone();
    control.replay = () => receive(replay);
    if (control.drop === "redirect") return Response.redirect("https://refused.invalid", 307);
    if (control.drop === "before") return new Response(null, { status: 503 });
    if (control.drop === "running") {
      const started = new Promise(resolve => { control.started = resolve; });
      control.flight = receive(request);
      await Promise.race([started, control.flight]);
      return new Response(null, { status: 503 });
    }
    const reply = await receive(request);
    if (control.drop === "after") return new Response(null, { status: 502 });
    if (control.drop === "mismatch") return Response.json({ ...await reply.json(), id: tag(0) });
    if (control.drop === "oversize") return Response.json({ unused: "x".repeat(3000) });
    return reply;
  };
  const driver = await fixture(t, config, `
    import { hostedWorld } from "./src/backend/world.mjs";
    import { counterService } from "./src/backend/counter.mjs";
    import { placedExecutor } from "./src/backend/placement.mjs";
    const manifest = ${JSON.stringify(manifest)};
    const initial = ${JSON.stringify(initial)};
    const decision = ${JSON.stringify(grant)};
  `, `
    if (action === "placement") {
      const [instance, method, params, principal] = args;
      const local = manifest.service === "counter" ? counterService() :
        { initial: () => initial, run() { throw Error("local-refused"); } };
      const region = id => policy.slots.find(slot => slot.instance === id)?.region;
      const bridge = placedExecutor({ storage, pool, local, edgeRegion: fault === "edge-region" ? "other" : region(instance),
        route: (action, scope) => action !== deny && scope.instance === instance &&
          scope.backend === manifest.backend && scope.version === manifest.version ?
          { grant: fault === "changed" ? "0".repeat(64) : decision, binding: this.env.REMOTE,
            region: fault === action + "-region" ? "other" : region(instance) } : null });
      if (method === "drain") return Response.json(await bridge.drain(instance));
      const world = hostedWorld({ storage, pool, executor: bridge, instance, now: () => at,
        authority: { admitted: () => manifest,
          region: id => fault === "roster" ? "other" : region(id),
          allowed: grant => grant.action !== deny && grant.region === region(grant.instance),
          caller: () => principal, interval: () => false } });
      return Response.json(await world[method](...params));
    }
  `, "", { REMOTE: channel });
  let at = 0;
  const call = (method, params = [], { who = 1, target = instance, ...faults } = {}) =>
    driver.send("placement", [target, method, params,
      { kind: "app", id: tag(who), artifact: manifest.clients[0] }], at, faults);
  return {
    control, advance: ms => { at += ms; }, restart: async () => { receive = receiver(); await driver.restart(); },
    send: (method, ...params) => driver.send(method, params, at),
    install: options => call("install", [manifest.version, null], options),
    inspect: options => call("inspect", [], options), drain: options => call("drain", [], options),
    change: (action, generation, options) => call("control", [action, generation], options),
    turn: (action, input = {}, options) => call("turn", [action, input], options),
  };
}
