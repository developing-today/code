// #32555. Trusted graph publication boundary, separate from an untrusted
// package listing. Only .release is the normal sandbox interface.
import { connectedRelease } from "../connected-release.mjs";
import { graphRecord } from "../namespace-registry.mjs";
import { admit } from "../../player/isolation/sandbox.mjs";
import { graphId } from "./evidence.mjs";
import { commitment, hex, verifies } from "./signing.mjs";
import { publicKey } from "./stage.mjs";
import { boundApp } from "./app-policy.mjs";

function check(ok) {
  if (!ok) throw Error("App admission denied");
}

// A new build leaves this identity alone. A different publisher's root,
// different installation or different world cannot reuse its capabilities.
export function appGenesis(namespace, world, listing) {
  check(graphId(namespace) && graphId(world) && typeof listing === "string" &&
    /^[a-zA-Z0-9._-]{1,128}$/.test(listing));
  return graphRecord({ schema: "id.app-identity/v1", namespace, world, listing });
}

export async function admitAppRelease(catalog, release, host, trusted) {
  const { registry, custody, namespaceOf, signPublisher, signExternal, world, selfHostedKey } = trusted;
  const { releaseSignal: signal } = host;
  check(signal instanceof AbortSignal && !signal.aborted && release.bytes instanceof Uint8Array &&
    release.bytes.byteLength > 0 && release.bytes.byteLength <= 24 << 20);
  const { bytes, record, signature } = structuredClone(release);
  const verified = await admit({ record, signature }, host, signal);
  const { app: listing, publisher, buildSha256: build, expires } = verified;
  check(hex(await crypto.subtle.digest("SHA-256", bytes)) === build);
  const revision = catalog.publicationRevision(listing);
  const identity = { app: listing, publisher, buildSha256: build };
  const { namespace, signer, path } = structuredClone(await namespaceOf(publisher, listing));
  const genesis = appGenesis(namespace, world, listing), app = genesis.id;
  const published = () => !signal.aborted && Date.now() < expires &&
    catalog.published(listing, publisher, build, revision);
  const mayBind = () => published() && (trusted.currentPublisher === undefined ||
    trusted.currentPublisher(publisher, listing) === true);
  check(publicKey(signer) && mayBind());
  if (!registry.head(app)) {
    const info = { action: "bind", app, namespace, publisher: signer, world, path, version: 1,
      previous: null, at: Date.now(), ...(selfHostedKey === undefined ?
        { custody: "hosted" } : { custody: "self-hosted", key: selfHostedKey }) };
    await custody.publish(info, request => {
      check(mayBind());
      return signPublisher(request);
    }, request => signExternal(app, selfHostedKey, "app-possession", request), mayBind);
  }
  const binding = registry.resolve(app);
  check(binding?.namespace === namespace && binding.publisher === signer && binding.world === world &&
    commitment("path", binding.path) === commitment("path", path) &&
    (binding.custody === "hosted" ? selfHostedKey === undefined : selfHostedKey === binding.key));
  const { key, id } = binding;
  let closed = false;
  const current = () => !closed && published() && registry.resolve(app)?.id === id;
  async function live() {
    check(current() && await host.status(listing, build, signal, record) === "active" && current());
  }
  await live();
  // Pin the binding and the exact admission proof at worker creation and
  // before accepting results. Rotation requires a new connected handle.
  const lens = {
    watchPublication: (...args) => catalog.watchPublication(...args),
    publicationRevision: () => revision,
    published: () => current(),
  };
  const launchDelegate = Object.freeze({
    binding, current, record: subject => issue("app-record", subject),
    witnessed: (at, prior, signer) => registry.asOfTime(app, at, prior)?.key === signer,
  });
  const runtime = connectedRelease(lens, identity, { ...host, launchDelegate, async status(a, b, s, proof) {
    if (!current() || proof !== record) return "revoked";
    const result = await host.status(a, b, s, proof);
    return current() ? result : "revoked";
  } });
  async function signApp(id, actor, domain, payload) {
    check(id === app && key === actor &&
      ["proposal", "intent", "currency-call", "app-record", "app-attestation"].includes(domain));
    const body = structuredClone(payload);
    await live();
    const signature = binding.custody === "hosted" ?
      await custody.signApp(app, key, domain, structuredClone(body)) :
      await signExternal(app, key, domain, structuredClone(body));
    check(await verifies(key, signature, domain, body));
    await live();
    return signature;
  }
  async function issue(domain, subject) {
    check(graphId(subject));
    const body = Object.freeze({ app, key, binding: id, build, subject, at: Date.now() });
    const signature = await signApp(app, key, domain, body);
    return Object.freeze({ domain, body, signature });
  }
  // One-shot challenges are local to the authenticated host session. Only
  // the trusted broker can request one or redeem it. No secret data enters
  // the app log, its attestation or the guest.
  function challenge(purpose, resource) {
    check(current() && ["ops", "secrets"].includes(purpose) && graphId(resource));
    const until = Math.min(Date.now() + 30000, expires);
    const statement = Object.freeze({ purpose, resource, app, binding: id,
      until, nonce: hex(crypto.getRandomValues(new Uint8Array(32))) });
    const subject = commitment("app-challenge", statement);
    let used = false;
    return Object.freeze({
      subject, statement,
      async accept(proof) {
        check(!used);
        used = true;
        const evidence = structuredClone(proof);
        const { domain, body, signature } = evidence;
        check(domain === "app-attestation" && body.subject === subject && body.binding === id &&
          body.app === app && body.key === key && body.build === build &&
          await verifies(key, signature, domain, body));
        await live();
        check(Date.now() < until);
        return Object.freeze({ app, key, binding: id, purpose, resource });
      },
    });
  }
  return Object.freeze({
    genesis, binding, release: Object.freeze({ ...runtime, disconnect() { closed = true; runtime.disconnect(); } }),
    currency: Object.freeze({ app() { check(current()); return boundApp(registry, app); }, signApp }),
    record: target => issue("app-record", target),
    attest: target => issue("app-attestation", target),
    challenge,
  });
}
