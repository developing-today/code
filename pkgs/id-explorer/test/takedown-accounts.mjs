import { PublisherAccounts } from "../src/identity.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { signIn, origin } from "./launchpad-fixture.mjs";

// Keep the account sessions, signed decisions and namespace authority
// together in the same private SQLite catalog used by the host under test.
export function takedownAccounts(db) {
  // Adapt numbered SQLite parameters in the account SQL to node:sqlite.
  const execute = db.sql.exec;
  db.sql.exec = (query, ...params) => {
    const bound = [];
    const positional = query.replace(/\?(\d+)/g, (_, index) => { bound.push(params[index - 1]); return "?"; });
    return execute(positional, ...(bound.length ? bound : params));
  };
  const accounts = new PublisherAccounts(db);
  async function login(keys) {
    const pair = keys ?? await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const { actor, cookie } = await signIn({
      dispatchFetch: (url, init) => accounts.handle(new Request(url, init)),
    }, pair);
    const primary = await accounts.namespaces.primary(actor);
    const request = () => new Request(origin + "/private", { method: "POST", headers: { origin, cookie } });
    const sign = (operation, data) => signControl(pair.privateKey, {
      schema: "id.namespace.control/v1", actor, namespace: primary.genesis.id, era: primary.proof.id,
      at: Date.now(), nonce: crypto.randomUUID(), operation, data,
    });
    return { actor, request, sign, pair };
  }
  return { accounts, login };
}
