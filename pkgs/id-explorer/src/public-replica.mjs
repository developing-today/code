// Private host only. Copy a single explicitly selected public object.
// The source transport is read-only. The receiving host owns its write
// session, availability check, signer, scope and separate export decision.
import { loadPack, publishPack } from "../graph/remote.mjs";
import { checkedGraphFile, observeGraphFile, reviewObservations } from "./graph-provenance.mjs";

function check(ok) {
  if (!ok) throw Error("public-replica-refused");
}

export async function copyPublicFile({ root, object, hash }, host) {
  const { scope, policy, store, signer, authorize, source, destination } = host;
  const subject = Object.freeze({ scope, object, hash });
  const requireAccess = action => check(authorize(subject, action) === true);
  check(scope === signer.scope && scope === store.scope);
  function select(state) {
    const file = state.objects.get(object);
    check(state.objects.size === 1 && state.blobs.size === 1 && file?.hash === hash &&
      file.sources.length === 0);
    return checkedGraphFile(object, { file, bytes: state.blobs.get(hash) }, policy.maxBytes);
  }
  async function retain(packet) {
    requireAccess("evidence");
    const id = await store.retain(packet, subject, policy);
    requireAccess("evidence");
    return id;
  }
  requireAccess("pull");
  const state = await loadPack(root, true, source.read);
  requireAccess("pull");
  const item = select(state);
  // A participating sender exposes only records it has cleared for this
  // receiver. Absence of an upstream trail never implies original authorship.
  requireAccess("evidence");
  const previous = [];
  if (source.receipts) {
    const trail = await source.receipts(subject);
    check(Array.isArray(trail) && trail.length <= 32);
    for (const packet of trail) previous[0] = await retain(packet);
  }
  let upstream = "unsigned";
  if (previous.length) {
    const review = await reviewObservations(subject, previous, store, policy);
    requireAccess("evidence");
    const last = review.observations?.[0];
    check(["verified", "missing", "unavailable"].includes(review.status) &&
      last?.status === "verified" && last.operation === "serve" && last.actor === source.actor);
    upstream = review.status;
    if (upstream === "verified" && review.observations.some(o =>
      o.previous.length === 0 && o.operation !== "upload")) upstream = "incomplete";
  }
  requireAccess("pull");
  const pull = await retain(await observeGraphFile(item, "pull", previous, signer, policy));
  // A verified receipt never grants the right to publish. Recheck that
  // right immediately before the sole local write.
  requireAccess("publish");
  const saved = await publishPack(state, true, (path, options) => {
    requireAccess("publish");
    return destination.write(path, options);
  });
  check(saved === root);
  requireAccess("hold");
  const reopened = select(await loadPack(root, true, destination.read));
  requireAccess("hold");
  const hold = await retain(await observeGraphFile(reopened, "hold", [pull], signer, policy));
  requireAccess("hold");
  return Object.freeze({ root, object, hash, upstream, hold });
}
