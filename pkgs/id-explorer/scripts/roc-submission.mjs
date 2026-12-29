// Trusted private Linux host only. The sole request payload is a Roc
// entry file for one app. The host chooses every service pin,
// dependency edge and privilege. Neither an HTTP route nor a deploy hook.
import { descriptor, digest } from "../graph/pack.mjs";
import { validPersonID } from "../src/linked-ids.mjs";
import { readBoundedText } from "../src/bounded-body.mjs";
import { verifyDemo } from "../player/isolation/release-demo.mjs";
import { releaseManifest } from "../src/named-release.mjs";
import { admitRocBuild, reopenRocBuild } from "../src/roc-build.mjs";
import { watchRocHistory } from "./roc-history.mjs";
import { firstListing, publishFirstRoc } from "./roc-first-publication.mjs";
import { rocReleaseArchive } from "../src/roc-release-archive.mjs";
import { inviteViewer, promotion, publisherScope } from "./roc-group.mjs";
import { bindRocArchive } from "./roc-archive.mjs";
import { buildOrReuseAuthorized } from "./roc-builder.mjs";
import { stageReview, reviewListing, releasePosition } from "./roc-release-review.mjs";

const utf8 = new TextEncoder();
const graphId = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);

function requireUpload(ok, reason = "submission-denied") {
  if (!ok) throw Error(reason);
}

function eligible(ctx, sha, revision, token) {
  const { catalog, listing, actor, profile: { app, publisher } } = ctx;
  try {
    if (ctx.eligibility) ctx.eligibility.current();
    if (ctx.draft) catalog.checkDraft(actor, ctx.draft, token);
    else {
      if (!catalog.published(app, publisher, sha, revision)) return false;
      catalog.checkPublisher(actor, listing, token);
    }
    return true;
  } catch { return false; }
}

function scopedService(ctx, check, { published, deadline, include } = {}) {
  const { profile, actor, file, source, bytes, scope } = ctx;
  const { app, publisher, archive } = profile;
  const authorized = async request => {
    requireUpload(request.scope === scope && request.app === app && request.publisher === publisher);
    await check();
    return { ...request, scope: profile.scope, submission: scope, actor: actor.id };
  };
  return {
    ...profile, scope,
    async authorizedFile(request) {
      const grant = await authorized(request);
      if (request.id !== source) {
        const approved = await profile.authorizedFile(grant);
        include?.(request.id, approved?.file?.hash);
        await check();
        return approved;
      }
      // Uploaded text cannot declare its own visibility, dependencies,
      // library slot or authority. Preserve the exact verified bytes.
      const decision = await profile.authorizeEntry({ ...grant, file: structuredClone(file) });
      await check();
      requireUpload(decision?.allowed === true && decision.library === null && graphId(decision.evidence) &&
        Number.isSafeInteger(decision.expires) && decision.expires > Date.now(), "entry-denied");
      const expires = Math.min(decision.expires, deadline ?? decision.expires);
      return { ...decision, expires, file, bytes: bytes ?? archive.entry(ctx.key) };
    },
    async status(request) {
      const grant = await authorized(request);
      if (published && (request.build !== published.build || request.result !== published.artifact))
        return "revoked";
      const status = await profile.status(grant);
      await check();
      return status;
    },
    archive: {
      async get(key) {
        await check();
        requireUpload(!ctx.key || key === ctx.key, "publication-unavailable");
        const value = await archive.get(key);
        await check();
        return value;
      },
      async put(key, value, options) {
        requireUpload(!published);
        await check();
        return archive.put(key, value, options);
      },
    },
  };
}

function scopeFor(profile, actor, source) {
  return digest(utf8.encode(JSON.stringify([
    "id.roc.upload/v1", profile.scope, profile.app, profile.publisher, actor, source,
  ])));
}

function retainedContext(reference, { archives, storage, profile }) {
  const { key, actor, file, build, artifact, buildSha256 } = structuredClone(reference);
  const source = descriptor(file);
  profile = { ...profile };
  const { app, publisher } = profile;
  requireUpload(graphId(profile.scope) && graphId(build) && graphId(artifact), "publication-unavailable");
  const scope = scopeFor(profile, actor, source);
  profile.archive = bindRocArchive(archives, storage, { actor, app, publisher, scope, source });
  return { profile, file, source, scope, key, actor: { id: actor }, build, artifact, buildSha256 };
}

// Rehearse one retained authored demo on the trusted publisher host.
// Never hand out an archive, current-package lease or reusable admission.
export async function replaySubmittedRoc(request, host, selection) {
  let watch;
  try {
    watch = await watchRocHistory(request, host, selection);
    const { pin, record, signal, include } = watch;
    const ctx = retainedContext(host.history.reference, host);
    const { profile, source, scope, key, actor, build, artifact, buildSha256 } = ctx;
    requireUpload(actor.id === record.actor && source === record.source && build === record.evidence &&
      artifact === record.artifact && buildSha256 === record.buildSha256);
    const check = async () => {
      await watch.check();
      requireUpload(profile.archive.live(key));
    };
    await check();
    const service = scopedService(ctx, check, { published: { build, artifact }, include });
    const active = async () => requireUpload(await service.status({
      app: record.app, publisher: record.publisher, scope, build, result: artifact,
    }) === "active");
    const { packet, wasm, evidence, entry } = await reopenRocBuild(source, service);
    const manifest = releaseManifest({ ...record, record: packet.record });
    requireUpload(packet.build === build && packet.artifact === artifact && manifest.id === pin.manifest);
    include(wasm.file.hash, evidence.file.hash, entry.file.hash, manifest.file.hash);
    await check();
    const bytes = await host.history.readDemo(pin.demo);
    requireUpload(bytes instanceof Uint8Array && bytes.length <= 256 << 10);
    const copy = new Uint8Array(bytes);
    include(digest(copy));
    await check();
    const { runtime } = host;
    const { summary } = await verifyDemo(packet, {
      ...runtime, releaseSignal: signal,
      async status(...args) {
        await check();
        const status = await runtime.status(...args);
        await active();
        return status;
      },
    }, pin.demo, copy);
    await active();
    return { binding: pin.binding, manifest: pin.manifest, ...summary };
  } catch { throw Error("history-unavailable"); }
  finally { watch?.close(); }
}

// The trusted host can retain this locator with a release. It grants no
// rights. Reopening needs fresh policy, dependencies and an active package,
// without the uploader's cookie, request, source bytes or signing keys.
export async function reopenSubmittedRoc(reference, host, access) {
  const { catalog } = host;
  const ctx = retainedContext(reference, host);
  const { profile, source, key, build, artifact, buildSha256 } = ctx;
  const { app, publisher } = profile;
  const revision = catalog.publicationRevision(app);
  const current = () => catalog.published(app, publisher, buildSha256, revision) && profile.archive.live(key);
  const check = () => requireUpload(current(), "publication-unavailable");
  check();
  const service = scopedService(ctx, check, { published: { build, artifact } });
  const archive = await rocReleaseArchive(source, service, {
    ...access, allowed: (reader, row) => row.buildSha256 === buildSha256 && current() &&
      access.allowed(reader, row) === true,
  });
  check();
  return archive;
}

function publishedArchive({ profile, storage, catalog, archives }, actor, file, packet) {
  const { record, build, artifact } = packet;
  const { buildSha256 } = JSON.parse(record);
  const reference = { key: profile.archive.key(), actor, file, build, artifact, buildSha256 };
  const host = { storage, catalog, archives, profile };
  return { reference: structuredClone(reference), openArchive: access => reopenSubmittedRoc(reference, host, access) };
}

// Return to the trusted publisher host only. A candidate is not an
// executable listing. No request field can name a publisher, app, source
// path, compiler, cache, signing key, capability or publication policy.
export function submitRocEntry(request, host, runner) {
  return intake(request, host, runner, "submission");
}

// The private review host makes draft creation, submission and actual
// package publication separate choices. Prebuilt bytes must already be
// signed by the review or first-party authority and come from the host.
export function reviewRocEntry(request, host, runner) {
  return intake(request, host, runner, "review");
}

export function reviewPrebuiltRoc(request, host) {
  return intake(request, host, undefined, "prebuilt");
}

// Private host entry. No admission ticket, archive or publication handle
// travels with the author preview. Keep the returned adapter server-side.
export function previewRocEntry(request, host, runner) {
  return intake(request, host, runner, "author");
}

// Explicit sharing decision on the authenticated publisher host. Only
// this mode can invite a viewer and it cannot return a promotion handle.
export function shareRocEntry(request, host, runner, viewer) {
  return intake(request, host, runner, "group", viewer);
}

async function intake(request, host, runner, mode, viewer) {
  const { origin, accounts, catalog, storage, draft, bucket, archives } = host;
  const prebuilt = mode === "prebuilt";
  const reviewing = mode === "review" || prebuilt;
  const url = new URL(request.url);
  const size = request.headers.get("content-length");
  requireUpload(url.protocol === "https:" && url.origin === origin &&
    request.headers.get("origin") === origin && request.method === "POST", "submission-request");
  requireUpload(prebuilt ? !request.body : /^text\/plain(?:\s*;\s*charset=utf-8)?$/i.test(request.headers.get("content-type")) &&
    !request.headers.has("content-encoding") && request.body, "submission-request");
  if (!prebuilt) requireUpload(/^[1-9][0-9]{0,6}$/.test(size) && Number(size) <= (6 << 20), "submission-size");
  const profile = { ...host.profile };
  const { app, publisher, sourceRoot } = profile;
  requireUpload(typeof sourceRoot === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(sourceRoot) &&
    (prebuilt || (graphId(profile.scope) && typeof profile.authorizeEntry === "function")), "submission-profile");
  requireUpload(mode !== "submission" || host.review === undefined, "review-required");
  const session = await accounts.sessionInfo(request);
  requireUpload(session && session.id === session.root && /^[a-f0-9]{64}$/.test(session.sessionHash) &&
    session.expires > Date.now() && !request.signal.aborted);
  const actor = { id: session.id };
  if (mode === "author") requireUpload(draft && publisher === actor.id);
  if (mode === "group") requireUpload(draft && publisher !== actor.id && validPersonID(viewer) && viewer !== actor.id);
  if (draft !== undefined) catalog.checkDraft(actor, draft);
  const release = draft ?? catalog.one("SELECT name,sha256 FROM releases WHERE id=? AND namespace=?", app, publisher);
  requireUpload(release);
  const listing = draft ? firstListing(draft, app, publisher) : reviewing ?
    reviewListing(host, release.name) : { namespace: publisher, name: release.name, shards: 1 };
  const revision = catalog.publicationRevision(app);
  const position = reviewing ? releasePosition(catalog, app) : undefined;
  const eligibility = (draft || reviewing) && publisher !== actor.id ?
    await publisherScope(host, actor.id, listing.name) : null;
  const identity = { catalog, listing, profile, actor, draft, eligibility };
  const current = token => !request.signal.aborted && (mode !== "submission" || host.review === undefined) &&
    eligible(identity, release.sha256, revision, token) &&
    (!reviewing || (releasePosition(catalog, app) === position && session.expires > Date.now() &&
      host.profile.app === app && host.profile.publisher === publisher && host.draft === draft));
  async function check(token) {
    const live = await accounts.sessionInfo(request);
    requireUpload(live && live.sessionHash === session.sessionHash && live.id === actor.id &&
      live.root === actor.id && live.expires === session.expires && live.expires > Date.now() && current(token));
  }
  if (prebuilt) {
    catalog.publicationAllowance(actor, { op: "allowance", namespace: publisher });
    const read = async token => {
      await check(token);
      const packet = structuredClone(await host.readPrebuilt(app, publisher));
      await check(token);
      return packet;
    };
    return stageReview(host, identity, { position, revision, current, read, packet: await read(), session });
  }
  storage.transactionSync(() => {
    requireUpload(current());
    // Require the private allowance policy and charge one attempt before
    // reading the body. Retries, including cache hits, consume their own
    // allowance. Final publication retains the standard package checks.
    catalog.publicationAllowance(actor, { op: "allowance", namespace: publisher });
    catalog.reservePublication(publisher, release.name, Number(size), Date.now());
  });
  const bytes = utf8.encode(await readBoundedText(request, Number(size)));
  requireUpload(bytes.length === Number(size), "submission-size");
  await check();
  const file = { kind: "file", label: "apps/" + sourceRoot + "/web/main.roc",
    format: "text", hash: digest(bytes), size: bytes.length, sources: [] };
  const source = descriptor(file);
  const scope = scopeFor(profile, actor.id, source);
  profile.archive = bindRocArchive(archives, storage, { actor: actor.id, app, publisher, scope, source });
  if (eligibility) {
    const { namespace, account, era } = profile.archive.owner;
    requireUpload(namespace === eligibility.namespace && account === eligibility.owner && era === eligibility.era);
  }
  const ctx = { ...identity, bytes, file, source, scope };
  const result = await buildOrReuseAuthorized(source, scopedService(ctx, check, { deadline: session.expires }), runner);
  await check();
  if (mode === "author" || mode === "group") {
    const { build, artifact, record } = result.packet;
    const { expires } = JSON.parse(record);
    const service = scopedService(ctx, check, { published: { build, artifact }, deadline: expires });
    async function reopen() {
      const { bytes, signature, ...fresh } = await admitRocBuild(source, service);
      await check();
      requireUpload(Date.now() < expires && fresh.record === record &&
        fresh.build === build && fresh.artifact === artifact);
      return { bytes, signature, record };
    }
    if (mode === "group") return inviteViewer({
      origin, accounts, session, viewer, eligibility, packet: result.packet, reopen, checkPublisher: check,
    });
    // Every read and status check needs the same live session as the
    // upload. The browser cannot select a build or renew the deadline.
    async function active(next) {
      requireUpload(next.method === "POST" && !next.body && !next.signal.aborted &&
        new URL(next.url).origin === origin && next.headers.get("origin") === origin && Date.now() < expires);
      const live = await accounts.sessionInfo(next);
      requireUpload(live && live.id === actor.id && live.root === actor.id &&
        live.sessionHash === session.sessionHash && live.expires === session.expires);
      const packet = await reopen();
      requireUpload(!next.signal.aborted);
      return packet;
    }
    return Object.freeze({
      app, author: actor.id, build, expires,
      read: active,
      async current(next) {
        try { await active(next); return true; } catch { return false; }
      },
    });
  }
  const reader = publishedArchive({ profile, storage, catalog, archives }, actor.id, file, result.packet);
  const candidate = { ...result, source, ...reader };
  if (draft || reviewing) {
    const { build, artifact } = result.packet;
    const recheck = async token => {
      const service = scopedService(ctx, () => check(token), {
        published: { build, artifact }, deadline: session.expires,
      });
      const packet = await admitRocBuild(source, service);
      await check(token);
      requireUpload(JSON.parse(packet.record).expires > Date.now(), "publication-unavailable");
      return packet;
    };
    if (reviewing) return stageReview(host, ctx, {
      position, revision, current, read: recheck, packet: result.packet, session, reader,
    });
    const beforeCommit = eligibility ? promotion(ctx, result.packet) : undefined;
    candidate.publishFirst = () => publishFirstRoc(ctx, { origin, storage, bucket, recheck, beforeCommit });
  }
  return candidate;
}
