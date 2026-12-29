// The same stored-evidence path used by the private host. Customer data,
// public graph publication and outbound network clients are all absent.
import assert from "node:assert/strict";
import { leagueResponse } from "../src/league.mjs";
import { runServices } from "../src/run-evidence.mjs";
import { routeRuns, serveRuns } from "../src/runs.mjs";
import { privateScoreHost } from "../src/score-host.mjs";
import { catalogDb } from "./catalog-db.mjs";

export function scoreRoutes(t, fixture) {
  const owner = { id: "u-" + "a".repeat(64) };
  const store = catalogDb(), sessions = new Map(), keys = new Map();
  t.after(() => { store.close(); for (const { storage } of sessions.values()) storage.close(); });
  const authority = { get: id => keys.get(id), put: (id, value) => keys.set(id, value),
    transaction: work => work(authority) };
  const issuer = fixture.env.RUN_ISSUER;
  const env = {
    ...runServices(authority, { put: () => assert.fail("replication") }, issuer),
    RUN_VALIDATORS: fixture.env.RUN_VALIDATORS,
    PRIVATE_SCORE_HOST: privateScoreHost({ storage: store, issuer, competition: fixture.open().competition,
      inputSetup: () => "keyboard/v1" }),
    STORE: {
      idFromName: name => name,
      get(id) {
        if (!sessions.has(id)) sessions.set(id, { id, storage: catalogDb() });
        return { fetch: (url, init) => serveRuns(sessions.get(id), env, new Request(url, init)) };
      },
    },
  };
  async function post(path, payload) {
    const response = await routeRuns(new Request(issuer + "/try/runs/" + path, {
      method: "POST", headers: { origin: issuer, "content-type": "application/json" }, body: JSON.stringify(payload),
    }), env, owner);
    assert.equal(response.status, 200);
    return response.json();
  }
  return {
    async submit({ header, frames }) {
      await post("start", { ...header, eligible: true, retracted: false, ledger: "forged" });
      await post(header.runId + "/frames", { frames: frames.slice(0, 2) });
      return post(header.runId + "/frames", { frames: frames.slice(2) });
    },
    verify: id => post(id + "/verify", { eligible: true, retracted: false, ledger: "forged" }),
    async league(id) {
      const url = issuer + "/try/league/api?scope=trio-drop" + (id ? "&board=" + id : "");
      const response = await leagueResponse(new Request(url), store, owner, () => true, env);
      assert.equal(response.status, 200);
      return response.json();
    },
  };
}
