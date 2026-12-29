import { digest } from "../graph/pack.mjs";
import { admitNamedRelease } from "../src/named-release.mjs";
import { sign as signApp } from "../src/payments/signing.mjs";
import { encode, hex, key, owner, setup } from "./release-fixture.mjs";
import { appGenesis } from "../src/payments/app-admission.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { AppCustody } from "../src/payments/app-custody.mjs";

export async function identityFixture(t, fixture) {
  fixture ??= await setup(t, "reviewed", true);
  const { actor, app, db, host, keyHex, query } = fixture;
  const operator = await key();
  const world = digest(encode("world")), path = query.name.split("/");
  const id = appGenesis(query.namespace, world, app).id;
  const authority = {
    operator: hex(await crypto.subtle.exportKey("raw", operator.publicKey)),
    publisher: (ns, target) => ns === query.namespace && target === id ? keyHex : null,
  };
  const registry = new AppBindings(db, authority), writer = new AppBindings(db, authority);
  const wrappingKey = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false,
    ["wrapKey", "unwrapKey"]);
  const custody = new AppCustody(db, registry, { wrappingKey, authorize: binding => binding.app === id });
  const trusted = {
    registry, custody, world,
    namespaceOf: (publisher, listing) => publisher === owner && listing === app ?
      { namespace: query.namespace, signer: keyHex, path } : null,
    signPublisher: record => signApp(actor.privateKey, "app-binding", record),
  };
  async function admit(options, request, controls) {
    const result = await admitNamedRelease({ ...query, ...request }, { ...host, ...controls },
      { ...trusted, ...options });
    t.after(result.release.disconnect);
    return result;
  }
  async function transition(action) {
    const record = { action, app: id, previous: registry.head(id).id, rationale: "review", at: Date.now() };
    const signer = action === "revoke" ? actor : operator;
    return writer.commit({ record, signature: await signApp(signer.privateKey, "app-binding", record) });
  }
  return { ...fixture, id, registry, custody, trusted, admit, transition };
}
