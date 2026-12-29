// #32555. The private publisher host owns this object. A viewer gets only
// the other end of a read-only release port. No guest can admit an app,
// choose a signing key, rotate a binding or redeem a host challenge.
import { appGenesis } from "./app-admission.mjs";
import { graphId } from "./evidence.mjs";
import { identifier } from "./stage.mjs";
import { activeAccount, catalogRoot } from "../namespace-state.mjs";
import { decode } from "../namespace-delegates.mjs";
import { admitNamedRelease, releaseQuery } from "../named-release.mjs";
import { openReaderHarness } from "./app-harness.mjs";
import { serveAdmittedRelease } from "../release-service.mjs";
import { releaseCurrency, releaseCurrencyEffects } from "./release-currency.mjs";
import { performAppAction } from "./app-actions.mjs";

function check(ok) {
  if (!ok) throw Error("App session unavailable");
}

function current(accounts, request, session) {
  if (request.signal.aborted || !(session?.expires > Date.now())) return false;
  const active = accounts.links.identity(session.sessionHash);
  return active?.id === session.id && active.root === session.root;
}

// The named verifier authenticates the exact receipt before current().
// Require the same immutable row at this account authority. Historical
// name resolution alone cannot grant authority to sign as today's owner.
function ownerPublication(publication, accounts, publisher) {
  const { sql } = accounts.namespaces;
  let publicationRow;
  function current(projection) {
    if (!publication.current(projection)) return false;
    publicationRow ??= decode(sql("SELECT * FROM namespace_actions WHERE id=?", projection.binding)[0]);
    const { id, event } = publicationRow;
    const root = catalogRoot(sql, event.namespace);
    return id === projection.binding && event.target === projection.target &&
      event.namespace === projection.namespace && event.path === projection.name &&
      event.owner === publisher && event.actor === publisher && event.grant === null &&
      root?.owner === publisher && root.era === event.era && root.freeze !== "full" &&
      activeAccount(sql, publisher);
  }
  return {
    host: { ...publication, current },
    matches(scope) {
      const { event, receipt } = publicationRow;
      return scope.namespace === event.namespace && scope.signer === receipt.event.key &&
        Array.isArray(scope.path) && scope.path.every(identifier) && scope.path.join("/") === event.path;
    },
  };
}

function approvedPublisher(accounts, request, session, admission) {
  check(current(accounts, request, session));
  return (actor, listing) => actor === session.id && current(accounts, request, session) &&
    (admission.currentPublisher === undefined || admission.currentPublisher(actor, listing) === true);
}

async function changeBinding(admission, binding, authorized, action, previous, rationale) {
  check(authorized() && ["appeal", "revoke"].includes(action) && identifier(rationale) && graphId(previous));
  const { app, key, publisher } = binding;
  const head = admission.registry.head(app);
  check(head?.id === previous && head.key === key && head.publisher === publisher &&
    head.status !== "revoked" && (action !== "appeal" || head.action === "suspend"));
  const record = Object.freeze({ action, app, previous, rationale, at: Date.now() });
  const signature = await admission.signPublisher(record);
  return admission.registry.commit({ record, signature }, authorized);
}

// A publisher can return after logout, a host restart or suspension. This
// path never opens a release or creates an identity. Resolve the caller's
// namespace again and require the exact, independently known head.
export async function controlPublisherApp({ listing, action, previous, rationale }, {
  request, accounts, admission,
}) {
  try {
    const session = await accounts.sessionInfo(request);
    const approved = approvedPublisher(accounts, request, session, admission);
    const authorized = () => approved(session.id, listing);
    check(authorized() && identifier(listing));
    const { namespace, signer } = await admission.namespaceOf(session.id, listing);
    const app = appGenesis(namespace, admission.world, listing).id;
    const binding = admission.registry.head(app);
    check(binding && binding.publisher === signer && binding.namespace === namespace);
    return await changeBinding(admission, binding, authorized, action, previous, rationale);
  } catch { throw Error("App session unavailable"); }
}

export async function admitPublisherApp(query, {
  request, accounts, publication, admission, readers, currency, actions, harness,
}) {
  let broker;
  try {
    const name = releaseQuery(query);
    const session = await accounts.sessionInfo(request);
    const approved = approvedPublisher(accounts, request, session, admission);
    const source = ownerPublication(publication, accounts, session.id);
    broker = await admitNamedRelease(name, source.host, {
      ...admission, currentPublisher: approved,
      async namespaceOf(actor, listing) {
        check(approved(actor, listing));
        const scope = structuredClone(await admission.namespaceOf(actor, listing));
        check(source.matches(scope));
        return scope;
      },
      async signPublisher(record) {
        check(current(accounts, request, session));
        return admission.signPublisher(record);
      },
    });
    const { binding, release } = broker;
    const { custody } = admission;
    const { app, namespace, world, path } = binding;
    const authorized = () => approved(release.publisher, release.app);
    check(authorized() && release.current());

    const control = (action, previous, rationale) =>
      changeBinding(admission, binding, authorized, action, previous, rationale);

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

    function attach(port, viewer, signal) {
      check(release.current());
      const lifetime = AbortSignal.any([viewer.signal, ...[readers.signal, signal].filter(Boolean)]);
      return serveAdmittedRelease(port, viewer, { ...readers, accounts, signal: lifetime }, release);
    }
    function serve(port, viewer, signal) {
      const service = attach(port, viewer, signal);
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
    async function openPlayer(viewer, signal) {
      const reader = await accounts.sessionInfo(viewer);
      check(current(accounts, viewer, reader));
      return openReaderHarness(name, { reader: reader.id, readers, broker, registry: admission.registry,
        current: () => current(accounts, viewer, reader), attach: port => attach(port, viewer, signal),
        harness, currency });
    }
    return Object.freeze({ app, binding: binding.id, signal: release.signal,
      disconnect: release.disconnect, serve, rotate, control, ...(harness && { openPlayer }) });
  } catch {
    broker?.release.disconnect();
    throw Error("App session unavailable");
  }
}
