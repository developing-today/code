// Trusted account page only. Pass this host directly to mountBackendJoin.
// Keep the cookie and the private instance token outside the guest.
import { readBoundedJson } from "../bounded-body.mjs";

export async function backendPlayerClient({ account, signal, send = fetch }) {
  const check = ok => { if (!ok) throw Error("backend-player-unavailable"); };
  const actor = account();
  const current = () => {
    signal.throwIfAborted();
    check(actor && actor === account());
  };
  let token = null;
  async function call(op, args = []) {
    current();
    const response = await send("/private/backend-player", {
      method: "POST", mode: "same-origin", credentials: "same-origin", cache: "no-store",
      redirect: "error", signal, headers: { "content-type": "application/json" },
      body: JSON.stringify([token, op, args]),
    });
    current();
    check(!response.redirected && response.status === 200 &&
      response.headers.get("content-type")?.split(";")[0] === "application/json");
    // A 32 KiB guest view may expand to six bytes per character as JSON.
    const result = await readBoundedJson(response, 200 * 1024);
    current();
    return result;
  }
  const opened = await call("open", [actor]);
  check(opened.account === actor && typeof opened.token === "string" && opened.token.length === 36);
  token = opened.token;
  return Object.freeze({ account, call });
}
