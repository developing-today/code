// #32571. Use only a private port from the installed top-level host.
// The guest owns neither endpoint. The escalation gate owns suspension,
// deadlines, signature verification, decision retention and final narrowing.
export function androidEscalationPrompt(surface, port) {
  const doc = surface.ownerDocument;
  if (doc.defaultView !== doc.defaultView.top || surface === doc.body || !surface.isConnected)
    throw Error("host surface required");

  let pending, closed = false;
  function send(value) {
    const wire = JSON.stringify(value);
    if (wire.length > 262144) throw Error("prompt size");
    port.postMessage(wire);
  }
  function end(choices) {
    const job = pending;
    if (!job) return;
    pending = null;
    job.signal.removeEventListener("abort", cancel);
    surface.inert = job.inert;
    surface.style.opacity = job.opacity;
    job.resolve(choices);
  }
  function cancel() {
    if (!pending) return;
    try { send({ id: pending.id, cancel: true }); } catch {}
    end(null);
  }
  function disconnect() {
    closed = true;
    cancel();
    port.close();
  }
  port.addEventListener("messageerror", disconnect);
  port.addEventListener("close", () => { closed = true; end(null); });
  port.addEventListener("message", ({ data }) => {
    if (closed) return;
    try {
      if (typeof data !== "string" || data.length > 32768) return disconnect();
      const { id, choices, closed: ended } = JSON.parse(data);
      if (ended === true) return disconnect();
      if (!pending) return;
      if (id !== pending.id) return;
      if (!surface.isConnected || pending.signal.aborted || choices === null) return end(null);
      if (!Array.isArray(choices) || choices.length !== pending.count) return disconnect();
      end(choices);
    } catch { disconnect(); }
  });
  port.start();

  const prompt = (model, signal) => new Promise(resolve => {
    if (closed || pending || signal.aborted || !surface.isConnected) return resolve(null);
    const id = crypto.randomUUID();
    pending = { id, signal, resolve, count: model.requests.length, inert: surface.inert, opacity: surface.style.opacity };
    signal.addEventListener("abort", cancel, { once: true });
    surface.inert = true;
    surface.style.opacity = "0.35";
    try {
      const { app, publisher, buildSha256, allowStanding, priv, requests } = model;
      const key = scope => scope.ref ?? scope.op;
      const zone = scopes => scopes.map(scope => ({ key: key(scope), limit: model.limits[key(scope)] ?? "" }));
      send({ id, app, publisher, buildSha256, allowStanding, launch: zone(priv.askedFor), later: zone(priv.canAskFor),
        requests: requests.map(ask => ({ key: key(ask.scope), maxUses: ask.maxUses, expires: ask.expires,
          reason: ask.reason, context: ask.context, warning: !!ask.warning })) });
    } catch { end(null); }
  });
  return Object.freeze({ prompt, disconnect });
}
