import { conditionWallet } from "../player/isolation/condition-wallet.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { fixture } from "./connected-listing-fixture.mjs";
import { identityFixture } from "./release-identity-fixture.mjs";
import { publisherApp } from "./payments-private-app-fixture.mjs";
import { owner } from "./release-fixture.mjs";

export const step = { op: "touch", participant: 1, text: "start" };
export const tick = { op: "tick", interval: 50, now: 400 };

export async function harnessFixture(t, options = {}) {
  const wants = options.wants ?? { subscribe: ["time.tick:50"] };
  // The recorded one-step demo has no user authority. Only a subsequent
  // real interaction can introduce the privileged operation.
  const bytes = buildSyntheticRocWasmBytes({}, { wants: "{}", wantsAfterSteps: 2,
    afterUpdateWants: JSON.stringify(wants), afterPermissionWants: JSON.stringify(options.after) });
  const priv = options.priv ?? { askedFor: [{ op: "time.tick", maxUses: 2 }], canAskFor: [], noAdditional: true };
  const f = await identityFixture(t, await fixture(t, "reviewed", true, {
    bytes, privileges: () => ({ priv }),
  }));
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const prompts = [], signed = [], decisions = [], preferences = new Map(), denials = new Map();
  const prompt = model => { prompts.push(model); return options.launch ? options.launch(model) :
    { selected: ["time.tick"], uses: { "time.tick": 1 }, duration: "default" }; };
  const provider = "user-service";
  async function wallet(user = owner, change = {}) {
    const stop = new AbortController();
    t.after(() => stop.abort());
    const result = await conditionWallet({
      user, keys, signal: stop.signal, prompt, append: item => { signed.push(item); return true; },
      store: {
        read: actor => preferences.get(actor),
        commit(actor, revision, value) {
          if (revision !== (preferences.get(actor)?.revision ?? 0)) return false;
          preferences.set(actor, structuredClone(value));
          return true;
        },
      },
      denialStore: {
        read: key => denials.get(key) ?? null,
        append(key, item) { denials.set(key, structuredClone(item)); return item.id; },
      },
      standing: { storage: f.db, provider, active: actor => actor === user },
      ...change,
    });
    return { wallet: result, close: () => stop.abort() };
  }
  function harness(state, controls = {}) {
    return async reader => {
      decisions.push(reader);
      return { wallet: state.wallet, runtime: { ...f.runtime, grants: new Set(["time.tick"]), ...controls } };
    };
  }
  async function publish(state, controls, extra) {
    const app = await publisherApp(t, f, { harness: harness(state, controls), ...extra });
    async function open() {
      const player = await app.openPlayer(f.request);
      t.after(player.disconnect);
      return player;
    }
    return { app, open };
  }
  const objects = () => f.db.sql.exec("SELECT id,data FROM wallet_launch_objects WHERE user=? AND provider=? ORDER BY rowid",
    owner, provider).toArray().map(row => ({ id: row.id, ...JSON.parse(row.data) }));
  return { ...f, keys, wallet, publish, prompts, signed, decisions, objects };
}
