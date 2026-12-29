// Private publisher adapter. A signed package, a review, a name binding
// and a grant to execute code remain four independent decisions.
import { createHash } from "node:crypto";
import { descriptor, digest } from "../graph/pack.mjs";
import { verifyDemo } from "../player/isolation/release-demo.mjs";
import { admit, defaultBudget } from "../player/isolation/sandbox.mjs";
import { releaseManifest } from "../src/named-release.mjs";
import { stableId } from "../src/namespace-registry.mjs";
import { manifest } from "../src/store.mjs";
import { publishFirstRoc } from "./roc-first-publication.mjs";
import { promotion } from "./roc-group.mjs";
import { authenticate, authorized, register, releasePosition, requireReview, rowFor,
  servicesAllowed, transition } from "./roc-review-ledger.mjs";

export { releasePosition };

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const graph = id => typeof id === "string" && stableId.test(id);

export function reviewListing(host, name) {
  const listing = manifest(host.review.listing);
  requireReview(listing.namespace === host.profile.publisher && listing.name === name &&
    listing.kind === "app" && !listing.launch);
  return listing;
}

function describe(host, ctx, packet, position, revision) {
  const { record, artifact } = packet;
  const { app, publisher, buildSha256, route, priv, libraries, approval } = JSON.parse(record);
  const { services, demos, boot = null } = host.review;
  requireReview(Object.keys(host.review).every(key => ["services", "demos", "boot", "listing"].includes(key)) &&
    Array.isArray(services) && services.length <= 32 &&
    services.every(graph) && new Set(services).size === services.length);
  const source = ctx.source ?? null;
  const release = releaseManifest({ record, artifact, source, demos, boot, services });
  const { current, ...group } = ctx.eligibility ?? {};
  const ordinary = route === "service-roc" && !services.length && !priv.askedFor.length &&
    !priv.canAskFor.length && priv.noAdditional && ctx.listing.topology === "local" &&
    !ctx.listing.required.length && !ctx.listing.optional.length;
  return structuredClone({
    schema: "id.roc.release-review/v1", app, publisher, actor: ctx.actor.id, group: current ? group : null,
    position, revision, listing: ctx.listing, manifest: release.id, buildSha256, artifact, source,
    route, evidence: route === "service-roc" ? packet.build : approval, libraries, priv, services, demos, boot, ordinary,
  });
}

async function validate(host, ctx, packet, signal) {
  const { record, bytes, artifact } = packet;
  const { app, publisher, buildSha256 } = await admit(packet, host.runtime, signal);
  const claim = JSON.parse(record);
  requireReview(app === ctx.profile.app && publisher === ctx.profile.publisher &&
    bytes instanceof Uint8Array && bytes.length > 0 && bytes.length <= defaultBudget.moduleBytes &&
    createHash("sha256").update(bytes).digest("hex") === buildSha256 &&
    descriptor({ kind: "file", format: "bytes", label: "id.roc.result/v1",
      hash: digest(bytes), size: bytes.length, sources: [] }) === artifact);
  requireReview(host.profile.priv === undefined || same(claim.priv, host.profile.priv));
  if (ctx.source) {
    requireReview(claim.route === "service-roc" && "content/raw-blake3-256." + claim.build === packet.build);
  } else requireReview(["reviewed", "first-party"].includes(claim.route));
  return claim.expires;
}

export async function stageReview(host, ctx, { position, revision, current, read, packet, session, reader }) {
  const { origin, catalog, storage, runtime } = host;
  const { actor, listing, draft } = ctx;
  const signal = runtime.releaseSignal ?? new AbortController().signal;
  let expires = await validate(host, ctx, packet, signal);
  const record = describe(host, ctx, packet, position, revision);
  const { app, ordinary, manifest: target } = record;
  const baseline = structuredClone(host.review);
  const privileges = structuredClone(host.profile.priv);
  const previous = ctx.eligibility && draft ? promotion(ctx, packet) : null;
  function live(token) {
    requireReview(!signal.aborted && current(token) && host.runtime === runtime && Date.now() < expires &&
      host.catalog === catalog && host.storage === storage &&
      same(host.review, baseline) && (!draft || !host.review.listing) && same(privileges, host.profile.priv) &&
      record.libraries.every(pin => runtime.pins?.get(pin.id) === pin.sha256));
  }
  const id = storage.transactionSync(() => {
    live();
    return register(host, record);
  });
  async function identity(request, expected) {
    requireReview(expected === id);
    const caller = await authenticate(host, request);
    requireReview(caller.id === actor.id && caller.sessionHash === session.sessionHash);
  }
  function state(expected) {
    const row = rowFor(host, id);
    requireReview(row.state === expected && same(JSON.parse(row.record), record));
    if (expected === "approved") requireReview((ordinary || authorized(host, row.decided_by, record, "decide")) &&
      servicesAllowed(host, id, record));
  }
  async function refresh(request, expected, token) {
    await identity(request, id);
    state(expected);
    // Replay already passed for these immutable demo IDs. A missing
    // or substituted demo must still prevent promotion after review.
    if (expected === "approved") {
      for (const demo of record.demos) {
        const bytes = await host.readDemo(demo);
        requireReview(bytes instanceof Uint8Array && bytes.length > 0 && bytes.length <= 256 << 10 &&
          descriptor({ kind: "file", format: "record", label: "id.roc.demo/v1", sources: [],
            hash: digest(bytes), size: bytes.length }) === demo);
      }
    }
    const next = await read(token);
    expires = await validate(host, ctx, next, signal);
    requireReview(same(describe(host, ctx, next, position, revision), record));
    await identity(request, id);
    live(token);
    state(expected);
    return next;
  }
  async function submit(request, expected) {
    await identity(request, expected);
    storage.transactionSync(() => {
      state("draft");
      transition(host, id, "draft", "submitted", "Checking admission and replaying the release demos.", actor.id);
    });
    try {
      const candidate = await refresh(request, "submitted");
      // Each demo exercises run, restore and deterministic replay in
      // isolated workers with no ambient network or viewer grants.
      for (const demo of record.demos) {
        const bytes = await host.readDemo(demo);
        await verifyDemo(candidate, runtime, demo, bytes);
        requireReview(!request.signal.aborted);
      }
      await refresh(request, "submitted");
      const next = ordinary ? "approved" : "review-required";
      const reason = ordinary ? "Isolated source build and release checks passed." :
        "An independent reviewer must check the artifact, effects and services.";
      storage.transactionSync(() => {
        live();
        transition(host, id, "submitted", next, reason, actor.id);
      });
      return { id, state: next };
    } catch {
      storage.transactionSync(() => {
        if (rowFor(host, id).state === "submitted") transition(host, id, "submitted", "rejected",
          "The build, release demos or publisher authorization could not be verified.", actor.id);
      });
      throw Error("review-unavailable");
    }
  }
  async function publish(request, expected) {
    await identity(request, expected);
    const result = await publishFirstRoc(ctx, {
      origin, storage, bucket: host.bucket,
      recheck: token => refresh(request, "approved", token),
      beforeCommit(selected, metadata, sha256, token) {
        live(token);
        state("approved");
        requireReview(!request.signal.aborted && selected === draft && sha256 === record.buildSha256 &&
          same(metadata, listing) && (!previous || previous(selected, metadata, sha256)));
        return true;
      },
      onPublished(selected) {
        requireReview(selected === app);
        for (const old of catalog.rows("SELECT id FROM roc_reviews WHERE app=? AND state='published'", app))
          transition(host, old.id, "published", "superseded", "A new release was published.", actor.id);
        transition(host, id, "approved", "published", "Package published.", actor.id, releasePosition(catalog, app));
      },
    });
    // Only the trusted host receives the archive reader. No name has
    // been signed and no hosted service is activated by this write.
    return { ...result, manifest: target, ...reader };
  }
  return Object.freeze({ id, manifest: target, submit, publish });
}
