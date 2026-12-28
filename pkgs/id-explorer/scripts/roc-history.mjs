// Trusted publisher host only. A superseded review is evidence, never a
// live package, a new publication, or a general-purpose archive reader.
import { releaseBindingEvidence, releaseNames, releaseQuery } from "../src/named-release.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { TakedownPolicy } from "../src/takedown-policy.mjs";
import { authenticate, requireReview, rowFor } from "./roc-review-ledger.mjs";

export async function watchRocHistory(request, host, { id, demo }) {
  const { accounts, catalog, history, runtime, profile } = host;
  const { status, authorizeEntry, authorizedFile } = profile;
  const session = await authenticate(host, request);
  const row = rowFor(host, id);
  const record = JSON.parse(row.record);
  const { app, actor, publisher, manifest, buildSha256 } = record;
  requireReview(row.state === "superseded" && row.published_seq > 0 &&
    record.route === "service-roc" && record.ordinary && record.demos.includes(demo) &&
    actor === publisher && actor === session.id);
  const { home, namespace, version, binding, ceiling } = history;
  const name = "apps/" + record.listing.name;
  const query = releaseQuery({ namespace, name, version, pin: { binding, target: manifest } });
  requireReview(query.version !== null);
  const pin = Object.freeze({ id, actor, app, namespace, name, version, binding, manifest, demo });
  const allowed = () => history.authorize(pin) === true;
  const names = releaseNames(new NamespaceDelegates(accounts.namespaces, {}), {
    home, ceiling, eligible: allowed,
  });
  const delivery = new TakedownPolicy(accounts.namespaces).watchDelivery({
    namespace, name, binding, target: manifest,
  });
  delivery.include(record.source, record.evidence, record.artifact, demo);
  const revision = catalog.publicationRevision(app);
  const current = catalog.one("SELECT sha256 FROM releases WHERE id=?", app)?.sha256;
  // Suspending a superseded digest does not change the replacement's
  // publication revision. Pin both decisions for the whole replay.
  const decision = () => catalog.one(
    "SELECT decision,suspended FROM package_decisions WHERE sha256=?", buildSha256);
  const baseline = decision()?.decision;
  const stop = new AbortController();
  const signal = AbortSignal.any([request.signal, stop.signal, runtime.releaseSignal, runtime.signal].filter(Boolean));
  function live() {
    const old = decision();
    requireReview(!signal.aborted && host.runtime === runtime && host.history === history &&
      host.profile === profile && profile.status === status && profile.authorizeEntry === authorizeEntry &&
      profile.authorizedFile === authorizedFile && host.catalog === catalog && host.accounts === accounts &&
      !old?.suspended && old?.decision === baseline &&
      catalog.published(app, publisher, current, revision) && rowFor(host, id).state === "superseded" &&
      names.current({ ...query, binding, target: manifest }) && delivery.current() &&
      record.libraries.every(pin => runtime.pins?.get(pin.id) === pin.sha256));
  }
  async function check() {
    const caller = await authenticate(host, request);
    requireReview(caller.id === actor && caller.sessionHash === session.sessionHash);
    live();
  }
  live();
  const evidence = await releaseBindingEvidence(query, { ...names, auditAllowed: allowed });
  requireReview(evidence.status === "verified" && evidence.owner === actor && evidence.actor === actor &&
    evidence.binding === binding && evidence.object === manifest);
  await check();
  const unwatch = catalog.watchPublication(app, () => {
    try { live(); } catch { stop.abort("revoked"); }
  });
  return { record, pin, check, signal, include: delivery.include, close() { unwatch(); stop.abort(); } };
}
