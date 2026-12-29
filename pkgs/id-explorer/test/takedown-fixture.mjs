// Isolated, test-only Durable Object. Every actor signs in through the
// regular device endpoint. All trust projections below are synthetic.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { digest } from "../graph/pack.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { takedownTransport } from "../src/account-takedown-transport.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
export const proof = n => digest(Uint8Array.of(n));
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
export const object = { scope: "object", id: proof(5), namespace: null };
export const note = (actor, type, targets = [object], overrides = {}) => ({
  type, targets, reason: "private statement from " + actor.id,
  evidence: type === "T2" ? [{ kind: "first-publish", id: proof(2) }] : [],
  ...overrides,
});
export const submit = (actor, data, overrides) => signControl(actor.keys.privateKey, {
  schema: "id.namespace.control/v1", actor: actor.actor, namespace: actor.id, era: actor.era,
  at: Date.now(), nonce: crypto.randomUUID(), operation: "request-takedown", data, ...overrides,
});

// In-memory mailbox RPC, only in the disposable account fixture. The
// first address misses so both lookups have to use the trusted catalog.
function reviewMailbox(owner) {
  owner.evidenceCalls = [];
  return {
    idFromName: name => name,
    get: address => ({
      async evidence(ref, actor, part) {
        owner.evidenceCalls.push({ address, ref, actor, part });
        if (address !== "dmca@developing-today.com" || owner.mailMode === "missing") return null;
        if (owner.mailMode === "withdraw") owner.noMail = true;
        if (part === "summary") return Response.json({
          bytes: 2, parts: 1, extraction: "complete", ambiguous: false,
          ...(owner.mailMode === "extra" && { sender: "private" }),
        });
        if (part !== null && part !== 0) throw Error("No such document");
        let i = 0;
        const bytes = part === null ? [41, 42] : [82];
        return new Response(new ReadableStream({
          pull(controller) {
            if (i === 1 && owner.mailMode === "interrupt") owner.revoked = ref;
            controller.enqueue(Uint8Array.of(bytes[i++]));
            if (i === bytes.length) controller.close();
          },
          cancel() { owner.mailCancelled = true; },
        }, { highWaterMark: 0 }), { headers: {
          "content-type": owner.mailMode === "active" ? "text/html" : "application/octet-stream",
          "content-disposition": "inline", "x-sender": "private",
        } });
      },
    }),
  };
}

export async function fixture(t, { circles = false, accountHost = false, sharedReview = false,
  mail = false, mailReview = false, outlet, channel } = {}) {
  const admin = await pair();
  const operator = "u-" + Buffer.from(await crypto.subtle.exportKey("raw", admin.publicKey)).toString("hex");
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { mailNotifications, mailSource } from "./src/mail/account.mjs";
      import { PublisherAccounts } from "./src/identity.mjs";
      import { CircleActivity } from "./src/circle-activity.mjs";
      import { circleResponse } from "./src/circles.mjs";
      import { peopleResponse } from "./src/people.mjs";
      import { AdministrationFixture } from "./test/account-administration-host.mjs";
      import { createTakedownHost } from "./src/account-takedown-host.mjs";
      import { TakedownIntake } from "./src/takedown-intake.mjs";
      import { formPaths, submitTakedownForm, takedownForm } from "./src/takedown-form.mjs";
      import { TakedownPolicy } from "./src/takedown-policy.mjs";
      import { descriptor, digest, unpack } from "./graph/pack.mjs";
      import { loadBatch } from "./graph/batch.mjs";
      const proof = n => digest(Uint8Array.of(n));
      ${reviewMailbox.toString()}
      const wall = Date.now;
      let offset = 0;
      Date.now = () => wall() + offset;
      export class CatalogFixture {
        constructor(state, env) {
          this.accounts = new PublisherAccounts(state.storage);
          this.storage = state.storage;
          const retained = ${!!mail} ? mailSource(this.accounts) : null;
          const activity = {
            ceiling: () => this.restricted ? "internal" : "private",
            canReadActivity: (actor, ref) => ref !== this.revoked,
            canFollow: (actor, kind, subject) => subject !== proof(98) && subject !== this.unfollowable,
            reviewSource: ref => retained?.(ref) ?? (this.source?.ref === ref ? this.source : null),
          };
          if (${!!circles && !accountHost}) this.circles = new CircleActivity(this.accounts, activity);
          const trust = {
            // Only this fixture issues device-key accounts exclusively.
            key: id => id.slice(2),
            operator: id => id === "${operator}" && !this.demoted,
            ceiling: () => this.restricted ? "internal" : "private",
            copyrightOperator: id => id === "${operator}" && !this.noRights,
            copyrightClaim: (actor, target, claim, ownership) => {
              if (ownership !== proof(70) || (claim !== null && claim !== proof(71))) return null;
              const normalized = "creator", skeleton = normalized;
              return { ...target, actor, claim, ownership, proof: proof(72),
                name: { raw: normalized, normalized, skeleton }, established: () => !!this.collision,
                evidence: { actor, owner: actor, normalized, skeleton,
                  issued: Date.now() - 1000, expires: Date.now() + 10000,
                  classification: "internal", ceiling: this.restricted ? "internal" : "private",
                  standing: this.badStanding ? "blocked" : "good", gate: "standard",
                  minAgeMs: 0, minActivity: 1, verification: null } };
            },
            ...(this.circles?.bindings() ?? { ...activity, notificationSource: activity.reviewSource }),
            accountReportMatter: event => this.matterChanged ? proof(42) :
              event.data.evidence.some(row => row.id === proof(5)) ? proof(40) : null,
            reportableAccount: (actor, id) => id !== this.unfollowable &&
              { id, proof: proof(39), classification: this.sealed === id ? "private" : "public" },
            canReadReview: (actor, ref) => ref !== this.revoked,
            canReadMail: (actor, ref) => !this.noMail && actor === "${operator}" && !!retained?.(ref),
            goodStanding: () => !this.badStanding,
            takedownPeer: home => home === this.peer,
            peerChannel: (home, actor) => env.OUTBOX && home === this.peer && actor === "${operator}" && {
              origin: "https://delivery.test", current: () => home === this.peer && !this.demoted,
              dispatch: request => env.OUTBOX.fetch(request),
            },
            peerSession: request => env.CHANNEL && request.headers.get("x-fixture-channel") === env.CHANNEL &&
              { home: this.peer, current: () => !!this.peer },
            membership: (group, actor, operation, ref, era) =>
              operation === "counter-takedown" && ref === era && this.represent?.actor === actor &&
              this.represent.group === group && this.represent.ref === ref ? proof(60) : null,
            objectOwner: () => this.owner ?? "${operator}",
            ongoingFraud: () => this.fraud ? { proof: proof(38), expires: Date.now() + 120000 } : null,
            publicText: text => text === "reviewed",
            publicTarget: target => ({ ...target, username: this.renamed ? "later-account" : "target-account",
              classification: this.sealed === target.id ? "internal" : "public" }),
            publicAccountDecision: item => ({ ...item, username: this.renamed ? "later-user" : "target-user",
              classification: this.sealed === item.account ? "private" : "public" }),
            reportConnection: ({ report, account, connection }) => {
              const pair = this.connection;
              if (pair?.report !== report || pair.account !== account || connection !== proof(201)) return null;
              if (pair.once) this.connection = null;
              return proof(207);
            },
            publicSpelling: () => "public-label",
            newTakedownEvidence: (actor, target, decision, refs) =>
              refs.find(ref => ref.id === proof(55))?.id,
            disputeEvidence: (actor, namespace, evidence, ground) =>
              ground === "takedown" && [proof(12),proof(13),proof(14)].includes(evidence),
            newEvidence: (id, evidence) => evidence === proof(14),
            reconsider: () => proof(42),
            pervasive: () => this.pervasive ? proof(66) : null,
            subject: target => target.id !== proof(99) &&
              { ...target, proof: proof(3), classification: target.id === proof(7) ? "private" : "public" },
            evidence: item => item.id !== proof(99) && {
              ...item, proof: item.id, classification: item.id === proof(4) ? "private" : "internal",
            },
            assess: event => {
              const ref = event.data.evidence.find(item => item.id === proof(2) && item.kind === "first-publish" ||
                item.id === proof(1) && item.kind === "provenance");
              return { matter: event.data.targets[0].id === proof(77) ? proof(77) : proof(40), grounds: proof(41),
                classification: "internal", tier: ref?.kind ?? "statement",
                basis: ref?.id, credible: event.data.reason !== "unassessed" };
            },
          };
          if (${!!accountHost || !!sharedReview}) {
            const bindAdministration = ${!!sharedReview} ? cases => {
              this.administration ??= new AdministrationFixture(this.storage, this.accounts, "${operator}", cases);
              return this.administration.admin;
            } : null;
            const mailboxes = ${!!mailReview} ? reviewMailbox(this) : null;
            const host = origin => createTakedownHost(this.accounts, {
              mailboxes,
              origin, trust, admit: () => true, circleFollows: ${!!circles}, bindAdministration,
            });
            this.host = host("${origin}");
            if (${!!sharedReview}) this.pm = host("https://pm.test");
          } else this.intake = new TakedownIntake(this.accounts, trust);
          if (retained) {
            this.mailSource = retained;
            this.notifyMail = mailNotifications({ accounts: this.accounts, notifications: {
              recordSource: ref => {
                const id = this.host.recordSource(ref);
                if (this.failDelivery) throw Error("notification-refused");
                return id;
              },
            } });
          }
          this.policy = this.host?.policy ?? new TakedownPolicy(this.accounts.namespaces);
        }
        async fetch(request) {
          const path = new URL(request.url).pathname;
          if (this.host && (path === "/private/takedowns" || Object.values(formPaths).includes(path))) {
            const pm = this.pm && new URL(request.url).origin === "https://pm.test";
            return (pm ? this.pm : this.host).handle(request);
          }
          if (path === "/takedowns/log") return this.intake.publicLogResponse(request);
          if (path === "/private/takedowns/notices") return this.intake.receivePeerDelivery(request);
          if (path === "/try/store/auth") return this.accounts.handle(request);
          if ((path === "/fixture/circles" || path === "/try/community/circles") && (this.circles || this.host?.indexCirclePost)) {
            const index = this.host?.indexCirclePost ?? this.circles.indexPost(this.intake.notifications);
            return circleResponse(request, this.storage, await this.accounts.actor(request), () => true, null, id => {
              const ok = index(id);
              return this.refusePost ? false : ok;
            });
          }
          if (path === "/fixture/people") {
            this.administration ??= new AdministrationFixture(this.storage, this.accounts, "${operator}", this.host ?? this.intake);
            return peopleResponse(request, this.storage, this.accounts, () => true, null, null,
              id => this.administration.admin.profileVisible(id));
          }
          // Test-only paths represent two distinct trusted network sources.
          // No address or client-provided header participates in a real gate.
          if (path.startsWith("/fixture/sign-in/")) {
            this.administration ??= new AdministrationFixture(this.storage, this.accounts, "${operator}", this.host ?? this.intake);
            const source = path.endsWith("/one") ? proof(201) : path.endsWith("/two") ? proof(202) : null;
            return this.accounts.handle(request, null, "", actor => this.administration.admin.loginAllowed(source, actor));
          }
          if (Object.values(formPaths).includes(path)) {
            const headers = { "cache-control": "no-store", "referrer-policy": "no-referrer" };
            if (request.method === "GET")
              return new Response(takedownForm(path), { headers: { ...headers, "content-type": "text/html" } });
            try {
              const text = await request.text();
              if (text.length > 100000) throw Error();
              const saved = await submitTakedownForm(this.intake, request, JSON.parse(text));
              return Response.json(saved, { headers });
            } catch { return Response.json({ refused: true }, { status: 400, headers }); }
          }
          const session = await this.accounts.sessionInfo(request);
          const { op, value, interrupt } = await request.json();
          const authority = this.accounts.namespaces;
          if (op === "administration" || op.startsWith("admin:")) {
            this.administration ??= new AdministrationFixture(this.storage, this.accounts, "${operator}", this.host ?? this.intake);
            return Response.json(await this.administration.handle(request, session, op, value, interrupt));
          }
          if (op === "id") {
            const primary = await authority.primary(session.id);
            return Response.json({ id: primary.genesis.id, era: primary.proof.id, home: primary.claim.event.home });
          }
          if (op === "model") {
            return Response.json({ freezes: authority.sql("SELECT COUNT(*) AS n FROM namespace_freeze")[0].n,
              count: authority.sql("SELECT COUNT(*) AS n FROM takedown_filings")[0].n });
          }
          if (op === "immutable") {
            const blocked = [];
            for (const sql of ["UPDATE takedown_filings SET actor='other'", "DELETE FROM takedown_filings"]) {
              try { authority.sql(sql); }
              catch (error) {
                if (!error.message.includes("immutable filing")) throw error;
                blocked.push(sql.split(" ")[0]);
              }
            }
            return Response.json(blocked);
          }
          // Fault injection is confined to this test worker.
          const original = authority.attestAction;
          const change = () => {
            if (interrupt === "logout")
              authority.sql("DELETE FROM web_sessions WHERE hash=?", session.sessionHash);
            if (interrupt === "switch") {
              this.accounts.links.join(session.root, "${operator}");
              this.accounts.links.choose(session.sessionHash, session.root, "${operator}");
            }
            if (interrupt === "standing") this.badStanding = true;
            if (interrupt === "matter") this.matterChanged = true;
            if (interrupt === "demote") this.demoted = true;
            if (interrupt === "scope") this.pervasive = false;
            if (interrupt === "fraud") this.fraud = false;
            if (interrupt === "ceiling") this.restricted = true;
            if (interrupt === "seal") this.sealed = proof(5);
          };
          if (interrupt) authority.attestAction = async (...args) => {
            const result = await original.call(authority, ...args);
            change();
            return result;
          };
          try {
            if (op === "restrict") this.restricted = value;
            else if (op === "demote") this.demoted = value;
            else if (op === "queue") return Response.json(await this.intake.queue(request, value));
            else if (op === "reports") return Response.json(await this.intake.reports(request, value.id, value.page));
            else if (op === "reportUser") return Response.json(await this.intake.reportUser(request, value));
            else if (op === "reviewUser") return Response.json(await this.intake.reviewUser(request, value));
            else if (op === "accountReport") return Response.json(await this.intake.accountReport(request, value.id, value.after));
            else if (op === "file") return Response.json(await this.intake.file(request, value));
            else if (op === "decide") return Response.json(await this.intake.decide(request, value));
            else if (op === "clock") offset = value;
            else if (op === "fraud") this.fraud = value;
            else if (op === "owner") this.owner = value;
            else if (op === "represent") this.represent = value;
            else if (op === "seal") this.sealed = value;
            else if (op === "connection") this.connection = value;
            else if (op === "rename") this.renamed = value;
            else if (op === "no-rights") this.noRights = value;
            else if (op === "collision") this.collision = value;
            else if (op === "contact") return Response.json(await this.intake.contact(request, value.id));
            else if (op === "contact-counts") return Response.json({
              contacts: authority.sql("SELECT count(*) AS n FROM takedown_contacts")[0].n,
              reads: authority.sql("SELECT count(*) AS n FROM takedown_contact_reads")[0].n });
            else if (op === "official") return Response.json(await this.intake.file(request, value.signed, value.contact));
            else if (op === "circle-choices") return Response.json(await this.circles.choices(request, value));
            else if (op === "circle-topics") return Response.json(await this.circles.topics(request, value));
            else if (op === "circle-open")
              return Response.json(await this.circles.open(request, this.intake.notifications, value));
            else if (op === "refuse-post") this.refusePost = value;
            else if (op === "notifications") return Response.json(await this.intake.notifications.handle(request, value));
            else if (this.evidenceCalls && op === "mail-calls") return Response.json(this.evidenceCalls);
            else if (this.evidenceCalls && op === "mail-mode") {
              this.mailMode = value;
              this.noMail = value === "deny";
            }
            else if (this.evidenceCalls && op === "probe-mail") {
              this.mailMode = interrupt;
              this.mailCancelled = false;
              this.revoked = null;
              const reply = await this.host.handle(new Request("${origin}/private/takedowns", {
                method: "POST", headers: { cookie: request.headers.get("cookie"), origin: "${origin}",
                  "content-type": "application/json" },
                body: JSON.stringify({ actor: session.id, op: "mail-file", value }),
              }));
              if (reply.status !== 200) return Response.json({ status: reply.status });
              const reader = reply.body.getReader();
              const first = (await reader.read()).value[0];
              if (interrupt === "cancel") {
                await reader.cancel();
                return Response.json({ first, cancelled: this.mailCancelled });
              }
              if (interrupt === "logout")
                authority.sql("DELETE FROM web_sessions WHERE hash=?", session.sessionHash);
              if (interrupt === "demote") this.demoted = true;
              let blocked = false;
              try { await reader.read(); } catch { blocked = true; }
              return Response.json({ first, blocked });
            }
            else if (this.notifyMail && op === "mail-deliver") {
              this.failDelivery = interrupt === "fail-delivery";
              try { return Response.json({ id: this.notifyMail(value) }); }
              finally { this.failDelivery = false; }
            }
            else if (this.mailSource && op === "mail-lookup") return Response.json(this.mailSource(value));
            else if (op === "source") {
              this.source = value;
              try {
                const records = this.host ?? this.intake.notifications;
                return Response.json({ id: records.recordSource(value.ref) });
              }
              finally { this.source = null; }
            }
            else if (op === "revoke") this.revoked = value;
            else if (op === "unfollowable") this.unfollowable = value;
            else if (op === "pending") return Response.json(await this.intake.pending(request, value));
            else if (op === "moderate") return Response.json(await this.intake.moderate(request, value));
            else if (op === "logReview") return Response.json(await this.intake.logReview(request, value));
            else if (op === "peer") this.peer = value;
            else if (op === "deliverPeerNotice") return Response.json(await this.intake.deliverPeerNotice(request, value));
            else if (op === "peerNotice") return Response.json(await this.intake.peerNotice(request, value));
            else if (op === "receivePeerNotice") return Response.json(await this.intake.receivePeerNotice(value));
            else if (op === "peerNotices") return Response.json(await this.intake.peerNotices(request, value));
            else if (op === "log") return Response.json(this.intake.publicLog(value));
            else if (op === "review") return Response.json(await this.intake.review(request, value));
            else if (op === "reviews") return Response.json(await this.intake.reviews(request, value.id, value.page));
            else if (op === "notices") return Response.json(await this.intake.notices(request, value));
            else if (op === "dispute") return Response.json(authority.sql(
              "SELECT case_id,namespace,status,freeze,round,deadline FROM namespace_disputes WHERE case_id=?", value)[0]);
            else if (op === "history") return Response.json(await this.intake.decisions(request, value.id, value.page));
            else if (op === "pervasive") this.pervasive = value;
            else if (op === "inspect") return Response.json(this.policy.inspect(value));
            else if (op === "publishable")
              return Response.json(this.policy.canPublish(value, row => row.denied !== true));
            else if (op === "rank") {
              const { namespace } = value;
              const row = { ...value, kind: "record", name: "notes", version: "1", created: 1, era: proof(9),
                signals: { home: "a".repeat(64), asOf: 1, era: proof(9), namespace, canonical: false,
                  classification: "public", claimClass: "standard" } };
              return Response.json(this.policy.rank({ namespace, name: "notes" }, [row],
                { asOf: 1, mode: "live", admit: () => true }));
            } else if (op === "bytes") return Response.json(await this.bytes());
            return Response.json({});
          } catch (error) {
            if (!["takedown-intake-refused", "notification-refused"].includes(error.message) &&
              error.code !== "dispute") throw error;
            return Response.json({ refused: true });
          } finally { authority.attestAction = original; }
        }
        async bytes() {
          const files = [5, 6].map(id => ({ kind: "file", format: "bytes", size: 1, label: "item " + id,
            hash: proof(id), sources: [] }));
          const objects = new Map(files.map(file => [descriptor(file), file]));
          const blobs = new Map(files.map((file, i) => [file.hash, Uint8Array.of(i + 5)]));
          const link = { kind: "link", from: descriptor(files[0]), to: descriptor(files[1]), relation: "next", note: "" };
          const property = { kind: "property", subject: descriptor(link), key: "label", value: "next" };
          for (const item of [link, property]) objects.set(descriptor(item), item);
          const packed = unpack(this.policy.pack({ objects, blobs }, true));
          const items = files.map((file, i) => ({ id: "i" + i, priority: "soon", args: { ref: descriptor(file) } }));
          const policy = "catalog", authorize = () => true, reads = [];
          const result = await loadBatch({ items, store: new Map(), policy, authorize,
            send: body => this.policy.batch(body, { policy, authorize, resolve: args => ({
              status: "ok", object: args.ref, file: objects.get(args.ref),
            }), source: row => { reads.push(row.hash); return blobs.get(row.hash); } }),
          });
          const held = { eligible: true, safe: true, held: true, publishable: true, retracted: false };
          return { packed: packed.objects.size, hashes: [...packed.blobs.keys()].sort(), reads,
            statuses: result.items.map(item => item.status),
            local: this.policy.local(descriptor(files[0]), held, files[0].hash) };
        }
      }
      export default {
        fetch(request, env) { return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request); },
      };
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-intake-"));
  let runtime;
  t.after(async () => {
    try { await runtime?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  async function restart() {
    await runtime?.dispose();
    const options = { cf: {}, ...(channel && { https: true, host: "127.0.0.1" }), resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        ...(channel && { bindings: { CHANNEL: channel } }),
        ...(outlet && { serviceBindings: { OUTBOX: outlet } }),
        name: "intake-fixture", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "catalog.mjs", contents: outputFiles[0].text }],
        durableObjects: { STORE: { className: "CatalogFixture", useSQLite: true } },
      }] };
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
  }
  async function send(user, op, value = {}, interrupt, site = origin) {
    const response = await runtime.dispatchFetch(origin + "/fixture", {
      method: "POST", headers: { cookie: user?.cookie ?? "", origin: site },
      body: JSON.stringify({ op, value, interrupt }),
    });
    if (!response.ok) assert.fail(response.status + " " + await response.text());
    return response.json();
  }
  function accountRequest(user, url, options) {
    const site = new URL(url).origin;
    assert.ok(site === origin || (sharedReview && site === "https://pm.test"));
    return runtime.dispatchFetch(url, {
      ...options, headers: { ...options.headers, cookie: user.cookie },
    });
  }
  function client(user, site = origin) {
    return takedownTransport(() => user, (path, options) => accountRequest(user, site + path, {
      ...options, headers: { ...options.headers, origin: site },
    }));
  }
  async function publicLog(query = {}, method = "GET") {
    const search = new URLSearchParams(query).toString();
    return runtime.dispatchFetch(origin + "/takedowns/log?" + search, { method });
  }
  async function circle(user, data, status = 200) {
    const response = await runtime.dispatchFetch(origin + "/fixture/circles", {
      method: "POST", headers: { cookie: user?.cookie ?? "", origin, "content-type": "application/json" },
      body: JSON.stringify({ viewer: user?.actor, ...data }),
    });
    assert.equal(response.status, status);
    assert.match(response.headers.get("cache-control"), /no-store/);
    return response.json();
  }
  async function form(user, path, packet) {
    const response = await runtime.dispatchFetch(origin + path, {
      method: packet ? "POST" : "GET", headers: { cookie: user?.cookie ?? "", origin, "content-type": "application/json" },
      ...(packet && { body: JSON.stringify(packet) }),
    });
    assert.equal(response.headers.get("cache-control"), "no-store");
    return packet ? response.json() : response.text();
  }
  async function login(keys, site = origin) {
    const user = await signIn(runtime, keys, site);
    if (site === origin) return { ...user, keys, ...await send(user, "id") };
    const response = await accountRequest(user, site + "/fixture", {
      method: "POST", headers: { origin: site }, body: JSON.stringify({ op: "id" }),
    });
    assert.equal(response.status, 200);
    return { ...user, keys, ...await response.json() };
  }
  // Exercise the real ID device challenge and session path. Only the
  // status and presence of a session are returned to the assertion.
  async function signInFrom(source, user, beforeFinish) {
    const denied = new Error("Sign-in denied");
    let result, first = true;
    try {
      await signIn({ dispatchFetch: async (_url, options) => {
        if (!first && beforeFinish) await beforeFinish();
        first = false;
        const response = await runtime.dispatchFetch(origin + "/fixture/sign-in/" + source, options);
        result = { status: response.status, issued: response.headers.has("set-cookie") };
        if (!response.ok) throw denied;
        return response;
      } }, user.keys);
    } catch (error) { if (error !== denied) throw error; }
    return result;
  }
  async function pairFrom(source, user, beforeFinish) {
    const post = (command, cookie = "") => runtime.dispatchFetch(origin + "/fixture/sign-in/" + source, {
      method: "POST", headers: { origin, cookie, "content-type": "application/json" },
      body: JSON.stringify(command),
    });
    const start = await post({ op: "android-start" });
    assert.equal(start.status, 200);
    const { ticket, code, verifier } = await start.json();
    const approval = await post({ op: "android-approve", ticket, owner: user.actor, response: { code } }, user.cookie);
    assert.equal(approval.status, 200);
    if (beforeFinish) await beforeFinish();
    const response = await post({ op: "android-finish", response: { verifier } });
    return { status: response.status, issued: response.headers.has("set-cookie") };
  }
  async function people(user, command) {
    const response = await runtime.dispatchFetch(origin + "/fixture/people", {
      method: "POST", headers: { cookie: user?.cookie ?? "", origin, "content-type": "application/json" },
      body: JSON.stringify(command),
    });
    assert.equal(response.status, 200);
    return response.json();
  }
  await restart();
  return { ...(sharedReview && { accountRequest }),
    endpoint: async () => (await runtime.ready).origin, send, client, publicLog, restart, login, signInFrom, pairFrom, people, form, circle, operator: await login(admin), a: await login(await pair()), b: await login(await pair()) };
}
