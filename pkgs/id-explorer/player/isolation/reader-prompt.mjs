// Private, authenticated host only. An app cannot choose its display,
// start native admission or obtain the port or its single-use nonce.
import { androidEscalationPrompt } from "./android-prompt.mjs";
import { webEscalationPrompt } from "./escalation-dialog.mjs";

const installed = "https://appassets.androidplatform.net";
const protocol = "id.permissions/v1/";

// One previously paired, private control port. Nothing from this port
// can supply a decision. The native dialog still needs a separate,
// nonce-bound handoff from WebView on the exact admitted page.
function bindAdmission(port, signal, close) {
  signal.addEventListener("abort", () => {
    try { port.postMessage("cancel"); } catch {}
    port.close();
  }, { once: true });
  for (const type of ["message", "messageerror", "close"])
    port.addEventListener(type, close, { signal });
  port.start();
  return ticket => port.postMessage(JSON.stringify(ticket));
}

export function readerPrompt({ kind, surface, attach, admissionPort }, identity, name, lifetime, current) {
  const { app, publisher, buildSha256 } = identity;
  const doc = surface.ownerDocument;
  const win = doc.defaultView;
  const android = kind === "android";
  const slug = /^apps\/([a-z0-9][a-z0-9-]{0,79})$/.exec(name)?.[1];
  const valid = () => !lifetime.aborted && win === win.top && doc.body !== surface &&
    surface.isConnected && surface.ownerDocument === doc && doc.body.contains(surface) &&
    (android ? slug && win.location.href === installed + "/try/player/?app=" + slug + "&offline=1" :
      kind === "web" && win.location.origin !== installed) && current() === true;
  const paired = admissionPort !== undefined;
  if (!valid() || (paired ? !android || attach !== undefined || !admissionPort :
    android && typeof attach !== "function")) throw Error("permission-host-unavailable");

  const retired = new AbortController();
  const session = AbortSignal.any([lifetime, retired.signal]);
  const close = () => retired.abort();
  win.addEventListener("pagehide", close, { once: true, signal: session });
  if (paired) attach = bindAdmission(admissionPort, session, close);
  const web = android ? null : webEscalationPrompt(surface);
  let native, connecting;

  // Attach lazily, after the reader and the signed release have both
  // been admitted. Never substitute a browser dialog on an Android page.
  async function connect(signal) {
    if (native || connecting || session.aborted || signal.aborted || !valid()) return;
    connecting = true;
    const nonce = Array.from(crypto.getRandomValues(new Uint8Array(32)),
      byte => byte.toString(16).padStart(2, "0")).join("");
    const ticket = Object.freeze({ app, publisher, buildSha256, slug, nonce });
    const wait = AbortSignal.any([signal, session, AbortSignal.timeout(5000)]);
    try {
      await new Promise(resolve => {
        const stop = () => { if (!native) close(); resolve(); };
        wait.addEventListener("abort", stop, { once: true });
        win.addEventListener("message", event => {
          if (event.data !== protocol + nonce || !event.isTrusted || event.source !== null) return;
          const ports = event.ports;
          if (native || wait.aborted || ports.length !== 1 || !valid()) {
            for (const port of ports) port.close();
            return;
          }
          try {
            native = androidEscalationPrompt(surface, ports[0]);
            session.addEventListener("abort", native.disconnect, { once: true });
            wait.removeEventListener("abort", stop);
            resolve();
          } catch { ports[0].close(); close(); }
        }, { signal: session });
        // The trusted owner withdraws this exact admission on abort.
        // A delayed callback cannot reopen a cancelled reader.
        Promise.resolve(attach(ticket, session)).catch(close);
      });
    } catch { close(); }
  }

  return async (model, signal) => {
    if (session.aborted || signal.aborted || !valid() || model.app !== app ||
        model.publisher !== publisher || model.buildSha256 !== buildSha256) return null;
    const decision = AbortSignal.any([session, signal]);
    if (android && !native) await connect(decision);
    if (decision.aborted || !valid()) return null;
    const prompt = android ? native?.prompt : web;
    if (!prompt) return null;
    const choices = await prompt(model, decision);
    return !decision.aborted && valid() ? choices : null;
  };
}
