// #32571. Use only a private port from the installed top-level host.
// The guest owns neither endpoint. The escalation gate owns suspension,
// deadlines, signature verification, decision retention and final narrowing.
import { narrower, paymentKey, paymentOp } from "./currency-scope.mjs";

// PermissionSheet.Ask.answer always sends explicit bounds for an approval.
// Never let a truncated reply inherit the full request from the generic
// escalation gate. A malformed row also cannot create a permanent denial.
function nativeChoice(value, ask, standing) {
  if (!value || Object.getPrototypeOf(value) !== Object.prototype) return null;
  const { action, maxUses, expires, caps } = value;
  const count = Object.keys(value).length;
  if (action === "deny" || action === "never") return count === 1 ? value : null;
  if (action !== "once" && action !== "session" && !(standing && action === "standing")) return null;
  if (!Number.isSafeInteger(maxUses) || maxUses < 1 || maxUses > ask.maxUses ||
      (action === "once" && maxUses !== 1) ||
      !Number.isSafeInteger(expires) || expires < 1 || expires > ask.expires) return null;
  if (ask.scope.op === "currency.charge") return count === 4 && narrower(ask.scope, caps) ? value : null;
  return count === 3 ? value : null;
}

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
      const reply = JSON.parse(data);
      const { id, choices, closed: ended } = reply;
      if (ended === true) return disconnect();
      if (!pending) return;
      if (id !== pending.id) return;
      if (!surface.isConnected || pending.signal.aborted || choices === null) return end(null);
      const { requests, standing } = pending;
      if (Object.keys(reply).length !== 2 || !Array.isArray(choices) ||
          choices.length !== requests.length) return disconnect();
      end(choices.map((choice, i) => nativeChoice(choice, requests[i], standing)));
    } catch { disconnect(); }
  });
  port.start();

  const prompt = (model, signal) => new Promise(resolve => {
    if (closed || pending || signal.aborted || !surface.isConnected) return resolve(null);
    const id = crypto.randomUUID();
    pending = { id, signal, resolve, requests: model.requests, standing: model.allowStanding === true,
      inert: surface.inert, opacity: surface.style.opacity };
    signal.addEventListener("abort", cancel, { once: true });
    surface.inert = true;
    surface.style.opacity = "0.35";
    try {
      const { app, publisher, buildSha256, allowStanding, priv, requests } = model;
      const key = scope => paymentOp(scope.op) ? paymentKey(scope) : scope.ref ?? scope.op;
      // Send each signed currency binding exactly once. The app controls
      // neither these terms nor their labels in the native permission UI.
      const zone = scopes => scopes.map(scope => paymentOp(scope.op)
        ? { key: key(scope), payment: scope }
        : { key: key(scope), limit: model.limits[key(scope)] ?? "" });
      send({ id, app, publisher, buildSha256, allowStanding, launch: zone(priv.askedFor), later: zone(priv.canAskFor),
        requests: requests.map(ask => ({ key: key(ask.scope), maxUses: ask.maxUses, expires: ask.expires,
          reason: ask.reason, context: ask.context, warning: !!ask.warning })) });
    } catch { end(null); }
  });
  return Object.freeze({ prompt, disconnect });
}
