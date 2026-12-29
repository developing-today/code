// Exercise the public Worker, its real account session and isolated D1/R2.
// No production bindings, network clients or test-only authentication routes.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { build } from "esbuild";


const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
export const origin = "https://id.test";

export async function worker(t, google, rooms, atlas) {
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true,
    write: false, external: ["cloudflare:*", "node:*"],
  });
  const everyday = readFileSync(new URL("../starter/index.html", import.meta.url), "utf8");
  const layouts = ["reach","crew","signal","haven","realms","tables"];
  const pages = new Map(layouts.map(app=>["/try/"+app+"/",
    readFileSync(new URL("../"+app+"/index.html",import.meta.url),"utf8")]));
  pages.set("/try/",everyday);
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      ...(google ? {bindings:{GOOGLE_CLIENT_ID:google.clientId},outboundService:google.fetch} : {}),
      ...(rooms ? {bindings:{ROOM_DIRECTORY_ORIGINS:rooms.origin},outboundService:rooms.fetch} : {}),
      ...(atlas?.external ? { bindings: { ATLAS_DOOR_URL: "https://door.test", ATLAS_DOOR_TOKEN: "synthetic" },
        outboundService: atlas.external } : {}),
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      ...(atlas?.service ? { bindings: { ATLAS_DOOR_TOKEN: "synthetic" },
        outboundService: () => new Response(null, { status: 502 }) } : {}),
      serviceBindings: { ...(atlas?.service ? { PM_SEARCH_DOOR_SVC: atlas.service } : {}), STARTER: req => new Response(pages.get(new URL(req.url).pathname) ?? '<html><body><div id="notice"></div><a href="/try/player/?app=irc">Chat</a></body></html>',
        {headers:{"content-type":"text/html"}}) },
      d1Databases: { GRAPH: "graph-test" },
      r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t?.after(() => mf.dispose());
  return mf;
}

export async function ok(pending) {
  const response = await pending;
  if (!response.ok) assert.fail(response.status + " " + await response.text());
  return response;
}

export async function signIn(mf, signingPair, site = origin) {
  const auth = command => ok(mf.dispatchFetch(site + "/try/store/auth", {
    method: "POST", body: JSON.stringify(command), headers: { origin: site, "content-type": "application/json" },
  }));
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const keys = signingPair ?? await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const signature = Buffer.from(await crypto.subtle.sign(
    "Ed25519", keys.privateKey, Buffer.from(options.challenge),
  )).toString("hex");
  const session = await auth({ op: "finish", ticket, response: { id, signature } });
  return { actor: "u-" + id, cookie: session.headers.get("set-cookie").split(";")[0] };
}
