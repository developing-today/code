// Each test account owns its device key and cookie. The server learns the
// player's identity from its challenge response, never a test principal.
import assert from "node:assert/strict";
import { backendPlayerClient } from "../../src/backend/player-client.mjs";

const origin = "https://player.test";
export async function playerSession(fetch, keys) {
  keys ??= await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const account = () => "u-" + id;
  let cookie = "";
  const send = (path, init) => fetch(origin + path, { ...init, headers: { origin, cookie, ...init.headers } });
  const post = (path, input, headers) => send(path, { method: "POST", body: JSON.stringify(input),
    headers: { "content-type": "application/json", ...headers } });
  const auth = async input => {
    const response = await post("/auth", input);
    assert.equal(response.status, 200);
    return response;
  };
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const signature = Buffer.from(await crypto.subtle.sign("Ed25519",
    keys.privateKey, Buffer.from(options.challenge))).toString("hex");
  const response = await auth({ op: "finish", ticket, response: { id, signature } });
  assert.equal((await response.json()).id, account());
  cookie = response.headers.get("set-cookie").split(";")[0];
  const raw = (input, headers) => post("/private/backend-player", input, headers);
  const open = () => backendPlayerClient({ account, send, signal: new AbortController().signal });
  async function join(version) {
    const host = await open();
    assert.equal((await host.call("reviewJoin")).version, version);
    assert.deepEqual(await host.call("join", [version]), { status: "join" });
    return host.call;
  }
  return { account, keys, raw, open, join, logout: () => auth({ op: "logout" }) };
}
