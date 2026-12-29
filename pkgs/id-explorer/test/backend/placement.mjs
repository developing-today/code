// Durable workerd custody, separate host SQLite and an in-memory private
// service binding. The test driver supplies fault injections, never a guest.
import { backendOperator } from "../../src/backend/placement.mjs";
import { catalogDb } from "../catalog-db.mjs";
import { fixture, tag } from "./fixture.mjs";

export async function placement(t, { config, manifest, initial, executor, admitted, instance, metered = false, players = false }) {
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
    const sent = metered && (await request.clone().arrayBuffer()).byteLength;
    const reply = await receive(request);
    if (metered) control.wire = sent + (await reply.clone().arrayBuffer()).byteLength;
    if (control.drop === "after") return new Response(null, { status: 502 });
    if (control.drop === "mismatch") return Response.json({ ...await reply.json(), id: tag(0) });
    if (control.drop === "oversize") return Response.json({ unused: "x".repeat(3000) });
    return reply;
  };
  const driver = await fixture(t, config, `
    ${players ? 'import { playerService } from "./test/backend/player-service.mjs";' : ""}
    import { hostedWorld } from "./src/backend/world.mjs";
    import { counterService } from "./src/backend/counter.mjs";
    import { runMeterStore } from "./src/run-meter-store.mjs";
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
      const tags = policy.slots[0].tags;
      let grants = 0;
      const metering = id => !${metered} ? undefined : ({
        scope: "7".repeat(64),
        version: fault === "version" ? "0".repeat(64) : manifest.version,
        artifact: fault === "artifact" ? "0".repeat(64) : manifest.artifact,
        slot: fault === "slot" ? "other" : id,
        deployment: "c".repeat(64), instance: (id === "a1" ? "d" : "e").repeat(64),
        tags: fault === "variant" ? { ...tags, variantHash: "a".repeat(64) } : tags,
        parent: { traceId: "3".repeat(32), spanId: "4".repeat(16) },
        send(site, sample) {
          if (fault === "offline") throw Error("unavailable");
          if (fault === "dropped") return Promise.reject(Error("dropped"));
          return meter().writer(site)(sample);
        },
      });
      const open = instance => hostedWorld({ storage, pool, executor: bridge, instance, now: () => at,
        metering: metering(instance),
        authority: { admitted: () => manifest,
          region: id => fault === "roster" ? "other" : region(id),
          allowed: grant => grant.action !== deny && grant.region === region(grant.instance) &&
            (grant.action !== "meter" || fault !== "withdraw" || ++grants <= 2),
          caller: () => principal, interval: () => false } });
      // Share the test actor for synchronous roster reads and a controlled
      // clock. The production alarm belongs to the collector alone.
      const meter = () => runMeterStore({ storage, tags, scope: "7".repeat(64), now: () => at,
        allowed: (action, scope, release, site) => action !== deny && scope === "7".repeat(64) &&
          release.variantHash === tags.variantHash &&
          (action !== "span" || site.component === "server" && site.deployment === "c".repeat(64)),
        activeSites: (scope, release, through) => ["a1", "a2"].map(id => open(id).activeSite(
          fault === "partition" ? "8".repeat(64) : scope,
          fault === "release" ? { ...release, cache: "cold" } : release,
          fault === "stale" ? through - 1 : through)).filter(Boolean) });
      if (method === "views" || method === "spans") {
        try { return Response.json(meter()[method]()); } catch { return Response.json("refused"); }
      }
      return Response.json(await open(instance)[method](...params));
    }
  `, players ? `
    player(request) {
      this.service ??= playerService({ storage: this.ctx.storage, binding: this.env.REMOTE,
        policy: ${JSON.stringify(config)}, instance: ${JSON.stringify(instance)}, manifest, decision });
      return this.service(request);
    }
  ` : "", { REMOTE: channel });
  let at = 0;
  const call = (method, params = [], { who = 1, target = instance, ...faults } = {}) =>
    driver.send("placement", [target, method, params,
      { kind: "app", id: tag(who), artifact: manifest.clients[0] }], at, faults);
  return {
    fetch: driver.fetch, control, advance: ms => { at += ms; },
    restart: async () => { receive = receiver(); await driver.restart(); },
    send: (method, ...params) => driver.send(method, params, at),
    install: options => call("install", [manifest.version, null], options),
    views: options => call("views", [], options), spans: options => call("spans", [], options),
    inspect: options => call("inspect", [], options), drain: options => call("drain", [], options),
    change: (action, generation, options) => call("control", [action, generation], options),
    turn: (action, input = {}, options) => call("turn", [action, input], options),
  };
}
