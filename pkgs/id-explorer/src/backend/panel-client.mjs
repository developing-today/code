// For the trusted top-level account page only. The private viewer receives
// an opaque byte array. The form, publisher and guest receive no viewer.
export async function backendPanelClient({ account, approvedLicense, inspect,
  backend, artifact = null, version = null, signal, send = fetch }) {
  const actor = account();
  const check = ok => { if (!ok) throw Error("backend-panel-unavailable"); };
  function current() {
    signal.throwIfAborted();
    check(actor && account() === actor);
  }
  let token = null;
  async function call(op, args) {
    current();
    if (op === "upload") {
      const [bytes] = args;
      check(bytes instanceof Uint8Array && bytes.length <= 512 * 1024);
      let raw = "";
      for (let i = 0; i < bytes.length; i += 8192) raw += String.fromCharCode(...bytes.subarray(i, i + 8192));
      args = [btoa(raw)];
    }
    const response = await send("/private/backend-admission", {
      method: "POST", mode: "same-origin", credentials: "same-origin", redirect: "error",
      cache: "no-store", headers: { "content-type": "application/json" },
      body: JSON.stringify([token, op, args]), signal,
    });
    current();
    check(response.ok);
    if (op === "inspect") {
      check(response.headers.get("content-type") === "application/octet-stream");
      const bytes = new Uint8Array(await response.arrayBuffer());
      current();
      await inspect(bytes, signal);
      current();
      return true;
    }
    const reply = await response.json();
    current();
    return reply;
  }
  const opened = await call("open", [backend, artifact, version]);
  check(opened.account === actor && typeof opened.token === "string");
  token = opened.token;
  return Object.freeze({ account, approvedLicense, call });
}
