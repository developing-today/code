// Private adapter. A group publisher's invitation, a viewer's trust
// decision and a package promotion are deliberately separate actions.
import { validPersonID } from "../src/linked-ids.mjs";
import { permits, previewArea } from "../src/meadowcap.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";

function check(value) {
  if (!value) throw Error("group-draft-denied");
}

// IDs and trust lookups come from the host, never the uploaded file.
export async function publisherScope(host, actor, name) {
  const { delegates, namespace, grant } = host.group ?? {};
  check(delegates instanceof NamespaceDelegates && delegates.authority === host.accounts.namespaces);
  const original = await delegates.publisherScope({ namespace, grant, actor, path: "apps/" + name });
  // Switching to another valid grant still requires a new submission.
  return Object.freeze({ ...original, current() {
    const group = host.group;
    check(group?.delegates === delegates && group.namespace === namespace && group.grant === grant &&
      delegates.authority === host.accounts.namespaces);
    return original.current();
  } });
}

// Runs synchronously in the same transaction as the final catalog write,
// after any large-object upload. A failed guard rolls back both records.
export function promotion(ctx, packet) {
  const { scope, catalog, draft, eligibility } = ctx;
  const { namespace, owner, era, path, actor, member, grant, lineage } = eligibility;
  const { build, artifact, record } = packet;
  const { buildSha256, app, publisher } = JSON.parse(record);
  const facts = { schema: "id.roc.group-promotion/v1", app, publisher, namespace, owner, era, path,
    actor, member, grant, lineage, scope, build, artifact, buildSha256, listing: structuredClone(ctx.listing) };
  return (selected, listing, sha256) => {
    check(selected === draft && sha256 === buildSha256 &&
      JSON.stringify(listing) === JSON.stringify(facts.listing) && eligibility.current());
    catalog.rows(`CREATE TABLE IF NOT EXISTS roc_group_promotions(
      app TEXT PRIMARY KEY, publisher TEXT NOT NULL, actor TEXT NOT NULL,
      record TEXT NOT NULL, promoted INTEGER NOT NULL)`);
    catalog.rows("INSERT INTO roc_group_promotions VALUES(?,?,?,?,?)",
      app, publisher, actor, JSON.stringify(facts), Date.now());
    return true;
  };
}

// A one-session capability, limited to a specific invitation and build.
// It dies with the private host and cannot be applied to a named release.
export function inviteViewer({ origin, accounts, session, viewer, eligibility, packet, reopen, checkPublisher }) {
  const { namespace, owner, era, actor, path, grant } = eligibility;
  const { build, record } = packet;
  const { app, publisher, expires, buildSha256 } = JSON.parse(record);
  check(validPersonID(viewer) && viewer !== actor && eligibility.current());
  const target = { app, publisher, group: owner, namespace, era, path, viewer, build, expires, buildSha256 };
  const { id } = graphRecord({ schema: "id.roc.preview-invitation/v1", ...target, grant, nonce: crypto.randomUUID() });
  const details = Object.freeze({ ...target, id });
  let decision, revoked = false;
  async function identify(request, who) {
    check(request.method === "POST" && !request.body && !request.signal.aborted &&
      new URL(request.url).origin === origin && request.headers.get("origin") === origin);
    const person = await accounts.sessionInfo(request);
    check(person?.id === who && person.root === who && person.expires > Date.now() &&
      /^[a-f0-9]{64}$/.test(person.sessionHash) && !request.signal.aborted);
    return person;
  }
  function authorized(person) {
    return !revoked && decision?.session === person.sessionHash && permits(decision.area, {
      namespace, operation: "preview", recipient: viewer, path, at: Date.now(),
    });
  }
  async function read(request) {
    const person = await identify(request, viewer);
    check(authorized(person));
    const fresh = await reopen();
    const live = await identify(request, viewer);
    check(live.sessionHash === person.sessionHash && authorized(live) && eligibility.current());
    return fresh;
  }
  return Object.freeze({
    async describe(request) {
      await checkPublisher();
      const person = await identify(request, viewer);
      check(!revoked && expires > Date.now() && eligibility.current());
      return { ...details, trusted: authorized(person) };
    },
    async trust(request, expected) {
      check(expected === id && !decision && !revoked);
      const before = await identify(request, viewer);
      await reopen();
      const person = await identify(request, viewer);
      check(!revoked && !decision && before.sessionHash === person.sessionHash && eligibility.current());
      const area = previewArea({ namespace, prefix: path, recipient: viewer, role: "preview",
        start: Date.now(), end: Math.min(expires, person.expires) });
      decision = Object.freeze({ area, session: person.sessionHash });
      return details;
    },
    async revoke(request, expected) {
      check(expected === id);
      await identify(request, viewer);
      revoked = true;
    },
    async withdraw(request, expected) {
      check(expected === id && (await identify(request, actor)).sessionHash === session.sessionHash);
      revoked = true;
    },
    read,
    async current(request) {
      try { await read(request); return true; } catch { return false; }
    },
  });
}
