// #32555. The private publisher host owns this object. A viewer gets only
// the other end of a read-only release port. No guest can admit an app,
// choose a signing key, rotate a binding or redeem a host challenge.
import { identifier } from "./payments/stage.mjs";
import { admitNamedRelease } from "./named-release.mjs";
import { serveAdmittedRelease } from "./release-service.mjs";
import { releaseCurrency, releaseCurrencyEffects } from "./payments/release-currency.mjs";
import { performAppAction } from "./payments/app-actions.mjs";

function check(ok) {
  if (!ok) throw Error("App session unavailable");
}

function current(accounts, request, session) {
  if (request.signal.aborted || !(session?.expires > Date.now())) return false;
  const active = accounts.links.identity(session.sessionHash);
  return active?.id === session.id && active.root === session.root;
}

export async function admitPublisherApp(query, {
  request, accounts, publication, admission, readers, currency, actions,
}) {
  let broker;
  try {
    const session = await accounts.sessionInfo(request);
    check(current(accounts, request, session));
    const publisher = session.id;
    const approved = (actor, listing) => actor === publisher && current(accounts, request, session) &&
      (admission.currentPublisher === undefined || admission.currentPublisher(actor, listing) === true);
    broker = await admitNamedRelease(query, publication, {
      ...admission, currentPublisher: approved,
      async namespaceOf(actor, listing) {
        check(approved(actor, listing));
        return admission.namespaceOf(actor, listing);
      },
      async signPublisher(record) {
        check(current(accounts, request, session));
        return admission.signPublisher(record);
      },
    });
    const { binding, release } = broker;
    const { registry, custody } = admission;
    const { app, namespace, world, path } = binding;
    const authorized = () => approved(release.publisher, release.app);
    check(authorized() && release.current());

    // Authentication gates the publisher's mutations, independently of
    // viewer sessions. Suspension ends play but must still allow an appeal
    // or a terminal revocation of this key by its publisher.
    async function control(action, previous, rationale) {
      check(authorized() && ["appeal", "revoke"].includes(action) && identifier(rationale));
      const head = registry.head(app);
      check(head?.id === previous && head.key === binding.key && head.publisher === binding.publisher);
      const record = Object.freeze({ action, app, previous, rationale, at: Date.now() });
      const signature = await admission.signPublisher(record);
      return registry.commit({ record, signature }, authorized);
    }
    async function rotate(nextKey) {
      check(authorized() && release.current());
      const external = binding.custody === "self-hosted";
      check(external ? nextKey !== undefined && nextKey !== binding.key : nextKey === undefined);
      return custody.publish({
        action: "rotate", version: binding.version + 1, previous: binding.id, at: Date.now(),
        namespace, app, publisher: binding.publisher, world, path, custody: binding.custody,
        ...(external ? { key: nextKey } : {}),
      }, record => admission.signPublisher(record),
      record => admission.signExternal(app, nextKey, "app-possession", record),
      () => authorized() && release.current());
    }

    function serve(port, viewer, signal) {
      check(release.current());
      const lifetime = AbortSignal.any([viewer.signal, ...[readers.signal, signal].filter(Boolean)]);
      const service = serveAdmittedRelease(port, viewer, { ...readers, accounts, signal: lifetime }, release);
      return Object.freeze({
        signal: service.signal, disconnect: service.disconnect,
        currency: () => releaseCurrency(service, broker, currency),
        currencyEffects: () => releaseCurrencyEffects(service, broker, currency),
        async act(purpose, resource) {
          const reader = await accounts.sessionInfo(viewer);
          check(current(accounts, viewer, reader));
          return performAppAction(service, broker, actions, purpose, resource,
            id => id === reader.id && current(accounts, viewer, reader));
        },
      });
    }
    return Object.freeze({ app, binding: binding.id, signal: release.signal,
      disconnect: release.disconnect, serve, rotate, control });
  } catch {
    broker?.release.disconnect();
    throw Error("App session unavailable");
  }
}
