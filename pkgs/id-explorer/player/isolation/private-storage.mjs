// Private, trusted store page. The service decides which controls the
// signed-in account can use. There is no generic signing or file RPC.
import { showStorageUsage } from "./storage-view.mjs";

const mounted = new WeakMap();
const check = ok => { if (!ok) throw Error("storage-unavailable"); };

export function mountPrivateStorage(region, { signal, current, account, expectedActor }) {
  const doc = region.ownerDocument, page = doc.defaultView;
  check(page === page.top && page.location.protocol === "https:" && doc.body.contains(region) &&
    region !== doc.body && signal instanceof AbortSignal && !signal.aborted && current() === true);
  mounted.get(region)?.();
  const lifetime = new AbortController();
  let panel, view = null;
  function close() {
    lifetime.abort();
    panel?.close();
    signal.removeEventListener("abort", close);
    if (mounted.get(region) === close) mounted.delete(region);
  }
  mounted.set(region, close);
  signal.addEventListener("abort", close, { once: true });
  const live = () => !lifetime.signal.aborted && mounted.get(region) === close &&
    doc.body.contains(region) && current() === true;
  const call = method => async (input, attempt) => {
    check(live());
    const signal = attempt ? AbortSignal.any([lifetime.signal, attempt]) : lifetime.signal;
    const response = await page.fetch("/private/storage", {
      method: "POST", mode: "same-origin", credentials: "same-origin", cache: "no-store",
      redirect: "error", referrerPolicy: "origin", signal,
      headers: { "content-type": "application/json" }, body: JSON.stringify({ method, view, input }),
    });
    check(response.ok && !response.redirected);
    const data = await response.json();
    check(!signal.aborted && live());
    return data;
  };
  async function start() {
    const info = await call("open")(null);
    check(typeof info.view === "string" && typeof info.operator === "boolean");
    // The selected report account may differ from an operator's identity.
    // A host that already knows its principal must match the actual cookie.
    if (expectedActor !== undefined) check(expectedActor === info.id);
    view = info.view;
    const client = { account: call("account"), namespace: call("namespace") };
    if (info.operator) Object.assign(client, { head: call("head"), configure: call("configure") });
    panel = showStorageUsage(region, { client, account: account ?? info.id, operator: info.operator,
      current: live, signal: lifetime.signal });
    await panel.ready;
  }
  return Object.freeze({ ready: start().catch(error => { close(); throw error; }), close });
}
