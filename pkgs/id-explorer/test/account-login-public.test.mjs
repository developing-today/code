// Oracle: only a signed user decision gates issuance of a new session.
// All auth and profile requests traverse the actual public Worker. The
// isolated test origin alone can submit signed private administration.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const adminPath = "/fixture/administration";
const device = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const pin = async keys => Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");

async function catalog(t, admin, target) {
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import launchpad, { PublicLaunchpad } from "./src/public.ts";
      import { AccountAdministration } from "./src/account-administration.mjs";
      import { Catalog } from "./src/catalog.mjs";
      const path = "${adminPath}", reviewer = "u-${admin}", subject = "u-${target}";
      export class LoginCatalog extends PublicLaunchpad {
        constructor(state, env) {
          super(state, env);
          this.storage = state.storage;
        }
        async fetch(request) {
          if (new URL(request.url).pathname !== path) return super.fetch(request);
          const session = await this.accounts.sessionInfo(request);
          if (session?.id !== reviewer || session.root !== reviewer) return new Response(null, { status: 403 });
          const command = await request.json();
          if (command.op === "primary") {
            const { genesis, proof } = await this.accounts.namespaces.primary(reviewer);
            return Response.json({ namespace: genesis.id, era: proof.id });
          }
          this.admin ??= new AccountAdministration(this.accounts, new Catalog(this.storage.sql, []), {
            authorize: (actor, area) => actor === reviewer && area === "accounts",
            ceiling: () => "private", key: actor => actor === reviewer ? "${admin}" : null,
            policies: [], loginSubjects: () => [{ kind: "user", id: subject, label: "Device account" }],
          });
          try { return Response.json(await this.admin.handle(request, command)); }
          catch { return new Response(null, { status: 403 }); }
        }
      }
      export default {
        fetch(request, env, ctx) {
          if (new URL(request.url).pathname === path)
            return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request);
          return launchpad.fetch(request, env, ctx);
        },
      };
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const options = { cf: {}, workers: [{ name: "public-login", compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    modules: [{ type: "ESModule", path: "login.mjs", contents: outputFiles[0].text }],
    durableObjects: { STORE: { className: "LoginCatalog", useSQLite: true } },
  }] };
  const site = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => site.dispose());
  return site;
}

test("workerd: signed account blocks and restorations apply to public device and Android session issuance", async t => {
  const admin = await device(), target = await device();
  const site = await catalog(t, await pin(admin), await pin(target));
  // Both direct logins precede installation of the private journal.
  const reviewer = await signIn(site, admin), user = await signIn(site, target);
  const post = (path, command, cookie = "") => site.dispatchFetch(origin + path, {
    method: "POST", headers: { origin, cookie, "content-type": "application/json" }, body: JSON.stringify(command),
  });
  const auth = (command, cookie) => post("/try/store/auth", command, cookie);
  const manage = command => post(adminPath, command, reviewer.cookie);
  const primary = await (await manage({ op: "primary" })).json();
  const change = async (blocked, prior) => ({
    op: "admission", owner: reviewer.actor, signed: await signControl(admin.privateKey, {
      schema: "id.namespace.control/v1", ...primary, actor: reviewer.actor, at: Date.now(),
      nonce: crypto.randomUUID(), operation: "set-login-access",
      data: { kind: "user", id: user.actor, prior, blocked, until: null, reason: "Private sign-in review" },
    }),
  });
  const unavailable = async response => {
    assert.equal(response.status, 403);
    assert.equal(response.headers.has("set-cookie"), false);
    assert.match(response.headers.get("cache-control"), /no-store/);
    assert.deepEqual(await response.json(), { error: "Sign-in is unavailable." });
  };
  const pair = await (await auth({ op: "android-start" })).json();
  const approval = await auth({ op: "android-approve", owner: user.actor,
    ticket: pair.ticket, response: { code: pair.code } }, user.cookie);
  assert.equal(approval.status, 200);
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const block = await change(true, null);
  const receipt = await (await manage(block)).json();
  assert.ok(receipt.id);
  const signature = Buffer.from(await crypto.subtle.sign(
    "Ed25519", target.privateKey, Buffer.from(options.challenge),
  )).toString("hex");
  await unavailable(await auth({ op: "finish", ticket, response: { id: await pin(target), signature } }));
  await unavailable(await auth({ op: "android-finish", response: { verifier: pair.verifier } }));

  const profile = await site.dispatchFetch(origin + "/try/player/profile", { headers: { cookie: user.cookie } });
  assert.deepEqual(await profile.json(), { id: user.actor });
  assert.notEqual((await signIn(site)).actor, user.actor);
  assert.equal((await manage(await change(false, null))).status, 403);
  const restore = await manage(await change(false, receipt.id));
  assert.equal(restore.status, 200);
  assert.equal((await manage(block)).status, 403);
  assert.equal((await signIn(site, target)).actor, user.actor);
});
