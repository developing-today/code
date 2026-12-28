// Authenticated, isolated SQLite catalog. The fixture clock and membership
// projection support the same signed control path used by the private host.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { digest } from "../graph/pack.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
export const proof = n => digest(Uint8Array.of(n));
export const group = "group:" + proof(1);
export const day = 86_400_000;
const keys = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);

export async function ownerFixture(t) {
  const admin = await keys();
  const operator = "u-" + Buffer.from(await crypto.subtle.exportKey("raw", admin.publicKey)).toString("hex");
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { PublisherAccounts } from "./src/identity.mjs";
      import { NamedClaims } from "./src/namespace-claims.mjs";
      import { NamespaceControl } from "./src/namespace-control.mjs";
      import { AccountNotifications } from "./src/account-notifications.mjs";
      const now = Date.now;
      let offset = 0;
      Date.now = () => now() + offset;
      export class InboxTest {
        constructor(ctx) {
          this.accounts = new PublisherAccounts(ctx.storage);
          const authority = this.accounts.namespaces;
          this.sql = authority.sql;
          const trust = {
            key: id => id.slice(2), operator: id => id === "${operator}",
            ceiling: id => this.restricted === id ? "public" : "private",
            normalize: raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() }),
            membership: (principal, actor) => principal === "${group}" && this.members?.includes(actor) ?
              "${proof(2)}" : null,
            groupExists: id => id === "${group}",
            publicText: text => text === "Reviewed", disputeEvidence: (_, __, id) => id === "${proof(3)}",
            evidence(actor, normalized, skeleton) {
              return { actor, normalized, skeleton, owner: actor, classification: "private", ceiling: "private",
                issued: Date.now(), expires: Date.now() + 60000, standing: "good", gate: "standard",
                minAgeMs: 0, minActivity: 1, verification: null };
            },
          };
          this.claims = new NamedClaims(authority, trust);
          this.control = new NamespaceControl(authority, trust);
          this.inbox = new AccountNotifications(this.accounts, trust);
        }
        async fetch(request) {
          if (new URL(request.url).pathname === "/try/store/auth") return this.accounts.handle(request);
          const { op, data } = await request.json();
          const who = await this.accounts.sessionInfo(request);
          if (!who) return Response.json({ refused: true });
          if (op === "notify") {
            try { return Response.json(await this.inbox.handle(request, data)); }
            catch (err) {
              if (err.message === "notification-refused") return Response.json({ refused: true });
              throw err;
            }
          }
          if (op === "claim") {
            const value = await this.claims.claim(who.id, "Maple");
            return Response.json({ namespace: value.genesis.id, era: value.proof.id });
          }
          if (op === "control" && data.event.actor === who.id) {
            const { id, outcome } = await this.control.commit(data);
            return Response.json({ id, ...outcome });
          }
          if (who.id !== "${operator}") throw Error("Fixture operator required");
          if (op === "clock") offset = data;
          if (op === "members") this.members = data;
          if (op === "restrict") this.restricted = data;
          if (op === "status") return Response.json({
            events: this.sql("SELECT count(*) AS n FROM notification_events")[0].n,
            pending: this.sql("SELECT count(*) AS n FROM namespace_dispute_notices WHERE delivered IS NULL")[0].n +
              this.sql("SELECT count(*) AS n FROM namespace_dormancy_notices WHERE delivered IS NULL")[0].n,
          });
          return Response.json(true);
        }
      }
      export default { fetch(request, env) { return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request); } };
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-owner-inbox-"));
  let runtime, offset = 0;
  t.after(async () => {
    try { await runtime?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  async function restart() {
    await runtime?.dispose();
    const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        name: "namespace-inbox", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "catalog.mjs", contents: outputFiles[0].text }],
        durableObjects: { STORE: { className: "InboxTest", useSQLite: true } },
      }] };
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
  }
  async function send(user, op, data, site = origin) {
    const response = await runtime.dispatchFetch(origin + "/fixture", { method: "POST",
      headers: { origin: site, cookie: user.cookie }, body: JSON.stringify({ op, data }) });
    if (!response.ok) assert.fail(response.status + " " + (await response.text()).slice(0, 260));
    return response.json();
  }
  await restart();
  const login = async pair => ({ ...await signIn(runtime, pair), keys: pair });
  const owner = await login(await keys()), reporter = await login(await keys()), adminUser = await login(admin);
  const scope = await send(owner, "claim");
  async function act(user, operation, data) {
    const signed = await signControl(user.keys.privateKey, { schema: "id.namespace.control/v1",
      actor: user.actor, ...scope, at: Date.now() + offset, nonce: crypto.randomUUID(), operation, data });
    const result = await send(user, "control", signed);
    if (result.era) scope.era = result.era;
    return result;
  }
  async function advance(amount) {
    offset += amount;
    await send(adminUser, "clock", offset);
    for (const user of [owner, reporter, adminUser]) Object.assign(user, await login(user.keys));
  }
  const file = () => act(reporter, "file", { ground: "abuse", evidence: proof(3) });
  const screen = (caseId, accepted = true) => act(adminUser, "screen", { caseId, accepted, rationale: "Reviewed" });
  const notify = (user, op, data = {}) => send(user, "notify", { op, owner: user.actor, ...data });
  return { owner, reporter, admin: adminUser, scope, act, file, screen, notify, advance, send, restart };
}
