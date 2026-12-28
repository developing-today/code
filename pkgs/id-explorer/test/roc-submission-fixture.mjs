import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { archiveFixture } from "./roc-archive-fixture.mjs";
import { digest } from "../graph/pack.mjs";
import { submitRocEntry } from "../scripts/roc-submission.mjs";
import { Catalog } from "../src/catalog.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { catalogRoot } from "../src/namespace-state.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { admitRocBuild } from "../src/roc-build.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { fixture } from "./roc-build-fixture.mjs";
import { signIn } from "./roc-supervisor-connected.mjs";

const encode = text => new TextEncoder().encode(text);
const sha = bytes => createHash("sha256").update(bytes).digest("hex");

export async function setup(t, { group = false, allowances = true, first = false, extra = {}, filename, keys } = {}) {
  const f = await fixture();
  const { source, service, files, attest, visits, lookups } = f;
  const storage = catalogDb(filename);
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  keys ??= await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const { reader, request } = await signIn(accounts, keys);
  const origin = new URL(request.url).origin;
  const cookie = request.headers.get("cookie");
  const catalog = new Catalog(storage.sql, []);
  if (allowances) catalog.enablePrivateAllowances();
  const publisher = group ? "g-publishers" : reader;
  const actor = { id: reader };
  const admin = { ...actor, admin: true };
  const write = command => storage.transactionSync(() => catalog.write(admin, command));
  if (group) write({ op: "grant", namespace: publisher, member: reader });
  const ledger = await archiveFixture(storage, accounts.namespaces, {
    publisher, actor: reader, key: keys.privateKey, lookups,
  });
  const archives = ledger.open();
  const cache = { get size() { return catalog.one("SELECT count(*) AS n FROM roc_archives").n; } };
  const listing = { namespace: publisher, name: "checklist", shards: 1 };
  const publish = bytes => storage.transactionSync(() => catalog.write(actor, {
    op: "publish", listing, filename: "package", bytes: new Uint8Array(bytes).buffer, sha256: sha(bytes),
  }));
  const before = encode("documentation");
  const draft = first ? catalog.planPublication(actor, { ...listing, kind: "app",
    description: "Make a list", version: "1", platforms: ["Web"], topology: "local",
    primaryGenre: "productivity", ...extra }) : undefined;
  const { id: app } = draft ?? publish(before);
  const previous = () => catalog.published(app, publisher, sha(before));
  const hide = hidden => write({ op: "hide", id: app, hidden });
  const usage = () => catalog.publicationAllowance(actor, { op: "allowance", namespace: publisher }).usage;
  const limits = overrides => storage.transactionSync(() => catalog.publicationAllowance(admin,
    { op: "set_allowance", namespace: publisher,
      limits: { apps: 1, storageBytes: 1 << 20, uploadsPerMinute: 60, ...overrides } }));
  Object.assign(service, { publisher, app, sourceRoot: "checklist" });
  const { bytes, file, ...decision } = files.get(source);
  const policy = service.scope;
  const scope = member => digest(encode(JSON.stringify(["id.roc.upload/v1", policy, app, publisher, member, source])));
  const profile = { ...service,
    authorizeEntry(grant) {
      if (grant.id !== source) return null;
      assert.equal(grant.scope, policy);
      assert.equal(grant.submission, scope(grant.actor));
      assert.deepEqual(grant.file, file);
      return decision;
    },
    authorizedFile(grant) {
      assert.notEqual(grant.id, source);
      assert.equal(grant.scope, policy);
      assert.equal(grant.submission, scope(grant.actor));
      return service.authorizedFile(grant);
    },
  };
  async function warm(bytes) {
    service.scope = scope(reader);
    service.archive = archives.bind({ actor: reader, publisher, app, source, scope: service.scope });
    const packet = await admitRocBuild(source, service, await attest(bytes));
    visits.length = lookups.length = 0;
    return packet;
  }
  const host = { origin, storage, catalog, accounts, profile, draft, archives };
  let authority;
  if (group && first) {
    const { account: owner, namespace } = ledger;
    const { era } = catalogRoot(accounts.namespaces.sql, namespace);
    const state = { member: digest(encode("publisher membership")) };
    const delegates = new NamespaceDelegates(accounts.namespaces, {
      key: who => who.slice(2), ceiling: () => "private", exists: () => false,
      membership: (id, who, action, ns, at) =>
        id === owner && who === reader && ns === namespace && at === era ? state.member : null,
    });
    const commit = async fields => delegates.commit(await signNamespaceAction(keys.privateKey, {
      schema: "id.namespace.action/v1", actor: reader, namespace, owner, era, grant: null,
      at: Date.now(), nonce: crypto.randomUUID(), ...fields,
    }));
    async function issue(overrides = {}, grant = null) {
      const at = Date.now();
      return (await commit({ operation: "grant", grant, at, area: { namespace,
        role: "publish", recipient: reader, start: at, prefix: "apps/checklist", ...overrides } })).id;
    }
    host.group = { namespace, delegates, grant: await issue() };
    authority = { state, issue, revoke: target => commit({ operation: "revoke", target }) };
  }
  const upload = (headers, body = bytes, signal) => new Request(origin + "/owned", {
    method: "POST", headers: { origin, cookie, "content-type": "text/plain",
      "content-length": String(body.length), ...headers }, body, signal,
  });
  const submit = (req = upload()) => submitRocEntry(req, host);
  const logout = () => accounts.handle(new Request(origin + "/try/store/auth", {
    method: "POST", headers: { origin, cookie, "content-type": "application/json" },
    body: JSON.stringify({ op: "logout" }),
  }));
  return { ...f, cache, ledger, host, authority, catalog, draft, profile, upload, submit, actor, publisher, write, publish, previous,
    hide, limits, usage, accounts, warm, logout, decision };
}
