import { Catalog } from "./catalog.mjs";
import { tools } from "./everyday.mjs";
import { bundled } from "./bundled.mjs";
import { MAX_PACKAGE, collectRetired, getPackage, putPackage, reserve, scheduleSweep } from "./r2.mjs";

const seeds = [
  ["flight", "Flight Simulator", "Steer live flocks of birds. Drag their starting points, route or orbit centers, and save your flight. Open Flight Recorder for playback.", "/try/flight/", "Simulation enthusiasts", ["Canvas"], "/try/flight.download"],
  ...tools.map(t=>[t.id,t.title,t.description,"/try/#"+t.id,t.audience,["WebAssembly"],"/try/everyday.download"]),
  ["crew-calls", "Crew Calls", "Pick game night times across time zones, invite friends, collect their replies and export a calendar event.", "/try/crew/", "Teams and friends", [], null],
  ["signal-loom", "Signal Loom", "Turn the relay tiles to light a star grid. Challenge friends on the same puzzle or play the daily board.", "/try/signal/", "Puzzle lovers", [], null],
  ["table-workshop", "Table Workshop", "Open a CSV or TSV, find rows, choose columns and remove duplicates. Export a clean CSV or JSON on this device.", "/try/tables/", "People working with spreadsheets", [], "/try/tables.download"],
  ["peers", "Compare Copies", "Compare two ID exports, send just the missing changes or save a combined copy.", "/try/peers/", "ID workspace owners", [], null],
  ["graph", "Connections", "Link files, annotate relationships and share a graph pack with or without source data.", "/try/graph/", "People organizing research and notes", [], null],
  ["web-wasm", "Roc Web Platform", "Download the JavaScript host for WebWasmApp modules. See it in action with the Everyday apps.", "/try/", "Roc developers", ["WebAssembly"], "/try/runtime.mjs"],
].map(([id,title,description,launch,audience,required,asset], i) => ({
  id, namespace:"id", name:id, title, description, launch, audience, required,
  kind: id === "web-wasm" ? "platform" : "app", platforms:["Web"],
  optional: asset === "/try/everyday.download" ? ["Local storage"] : [],
  degraded: asset === "/try/everyday.download" ? "Without storage, use JSON files to save your work." : "",
  topology:"local", shards:1, capacity:1, version:"Bundled", featured:i === 0,
  image:"", video:"", pages:[], asset, filename: {
    "/try/flight.download":"ID-Flight.html", "/try/tables.download":"ID-Tables.html", "/try/everyday.download":"ID-Everyday.html", "/try/runtime.mjs":"runtime.mjs",
  }[asset] ?? null
})).concat(bundled);

function check(ok, message, status = 400) {
  if (!ok) throw Object.assign(new Error(message), {status});
}
const digest = async bytes => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
  b => b.toString(16).padStart(2,"0")).join("");

export async function storeActor(subject, email, owner, members = "") {
  if (!subject || !email) return null;
  const key = email.toLowerCase();
  const admin = key === owner;
  if (!admin && !members.toLowerCase().split(",").map(x=>x.trim()).includes(key)) return null;
  return {id:"u-" + await digest(new TextEncoder().encode("id-explorer/store/v1\n" + subject)), admin};
}

function text(value, size, label, required = false) {
  const s = value ?? "";
  check(typeof s === "string" && s.length <= size && (!required || s.trim()) &&
    !s.includes("\0") && !/[\ud800-\udfff]/u.test(s), "Invalid " + label);
  return s;
}
function url(value, label) {
  const raw = text(value,1024,label).trim();
  if (!raw) return "";
  let u;
  try { u = new URL(raw); } catch {}
  check(u?.protocol === "https:" && !u.username && !u.password && u.href.length <= 1024, "Use an HTTPS URL for " + label);
  return u.href;
}
export function manifest(m) {
  check(m && ["app","platform"].includes(m.kind), "Choose app or platform");
  check(["local","global","sharded"].includes(m.topology), "Invalid topology");
  const list = key => {
    const a = m[key] ?? [];
    check(Array.isArray(a) && a.length <= 16 && (key !== "platforms" || a.length), "Invalid " + key);
    return [...new Set(a.map(x=>text(x,40,key,true).trim()))];
  };
  const number = (key,max=1000) => {
    const n = m[key];
    check(n == null || (Number.isSafeInteger(n) && n > 0 && n <= max), "Invalid " + key);
    return n ?? null;
  };
  const shards = number("shards",4096) ?? 1;
  check(m.topology === "sharded" ? shards >= 2 : shards === 1, "Shard count and topology disagree");
  const minFps = number("minFps"), recommendedFps = number("recommendedFps");
  check(!recommendedFps || !minFps || recommendedFps >= minFps, "Recommended FPS must meet the minimum");
  const pages = m.pages ?? [];
  check(Array.isArray(pages) && pages.length <= 5,"Up to five pages");
  const name = text(m.name,128,"name",true).normalize("NFC");
  return {
    namespace:text(m.namespace,66,"namespace",true), name,
    title:text(m.title,100,"title").trim() || Array.from(name).slice(0,100).join(""),
    description:text(m.description,2000,"description",true), version:text(m.version,40,"version",true),
    kind:m.kind, platforms:list("platforms"), required:list("required"), optional:list("optional"),
    degraded:text(m.degraded,500,"fallback"), audience:text(m.audience,200,"audience"),
    topology:m.topology, shards, capacity:number("capacity",1e9), tickRate:number("tickRate"),
    serverFps:number("serverFps"), minFps, recommendedFps,
    image:url(m.image,"image"), video:url(m.video,"video"), launch:url(m.launch,"launch"),
    pages:pages.map(p=>({title:text(p?.title,60,"page title",true),markdown:text(p?.markdown,5000,"Markdown",true)}))
  };
}

async function parse(request, actor) {
  check(request.method === "POST", "Use GET, POST or PUT",405);
  check((actor.apiToken === true || request.headers.get("origin") === new URL(request.url).origin) &&
    request.headers.get("content-type")?.split(";")[0].trim() === "application/json", "Expected same-origin JSON",403);
  const reader = request.body?.getReader();
  check(reader,"Missing command");
  let size = 0, body = "";
  const decoder = new TextDecoder();
  for (;;) {
    const {value,done} = await reader.read();
    if (done) break;
    size += value.byteLength;
    check(size <= 1500000,"Request too large",413);
    body += decoder.decode(value,{stream:true});
  }
  let c;
  try { c = JSON.parse(body + decoder.decode()); } catch {}
  check(typeof c?.op === "string","Invalid command");
  check(!actor.guest || c.op === "download", "Sign in to change the catalog.", 403);
  if (c.op !== "publish" && c.op !== "prepare") return c;
  const filename = text(c.filename,180,"filename",true);
  check(!/[/\\\x00-\x1f\x7f]/.test(filename) && !/^\.+$/.test(filename), "Invalid filename");
  if (c.op === "prepare") {
    return { op:c.op, listing:manifest(c.listing), filename, size:c.size, sha256:c.sha256 };
  }
  let raw;
  try { if (typeof c.base64 === "string") raw = atob(c.base64); } catch {}
  check(raw?.length && raw.length <= 1048576,"Choose a file up to 1 MiB");
  const bytes = Uint8Array.from(raw,x=>x.charCodeAt(0)).buffer;
  return {op:c.op, listing:manifest(c.listing),filename,bytes,sha256:await digest(bytes)};
}

function checkTokenScope(actor, op) {
  if (!actor?.apiToken) return;
  const scopes = actor.scopes ?? [];
  const required = op === "GET" || op === "releases" || op === "download"
    ? "read"
    : op === "PUT" || op === "prepare" || op === "publish"
      ? "publish"
      : op === "rollback"
        ? "rollback"
        : null;
  check(required && scopes.includes(required), "API token lacks permission for this action.", 403);
}

const hex = (bytes) => Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");

export async function authenticateStoreToken(storage, authorizationHeader) {
  if (!authorizationHeader) return null;
  const match = authorizationHeader.match(/^Bearer\s+(idp_[a-f0-9]{64})$/);
  if (!match) throw Object.assign(new Error("Invalid publisher token."), { status: 401 });
  let catalog = catalogs.get(storage);
  if (!catalog) {
    catalog = new Catalog(storage.sql, seeds);
    catalogs.set(storage, catalog);
  }
  const tokenHash = await digest(new TextEncoder().encode(match[1]));
  const verified = catalog.verifyToken(tokenHash);
  if (!verified) throw Object.assign(new Error("Invalid or revoked publisher token."), { status: 401 });
  return verified;
}

// Schema setup and seed indexing belong to the Durable Object lifetime.
// The authenticated actor and request bindings remain request-local.
const catalogs = new WeakMap();

export async function storeResponse(request, storage, actor, assets, bucket) {
  const headers = {"cache-control":"private, no-store","x-content-type-options":"nosniff",
    "content-security-policy":"default-src 'none'; sandbox"};
  try {
    check(actor?.id,"Sign in to open the store",403);
    let catalog = catalogs.get(storage);
    if (!catalog) {
      catalog = new Catalog(storage.sql, seeds);
      catalogs.set(storage, catalog);
    }
    if (request.method === "PUT") {
      checkTokenScope(actor, "PUT");
      return Response.json(await putPackage(request,catalog,storage,actor,bucket), {headers});
    }
    if (request.method === "GET") {
      checkTokenScope(actor, "GET");
      const maxPackageBytes = bucket ? MAX_PACKAGE : 1048576;
      return new Response(catalog.responseBody(actor, maxPackageBytes), {
        headers:{...headers, "content-type":"application/json"},
      });
    }
    const command = await parse(request, actor);
    checkTokenScope(actor, command.op);
    if (command.op === "prepare") {
      check(bucket, "Large uploads unavailable.", 503);
      await scheduleSweep(storage);
      const result = storage.transactionSync(()=>reserve(catalog,actor,command));
      return Response.json(result,{headers});
    }
    if (command.op === "download") {
      const seed = seeds.find(item => item.id === command.id);
      let asset;
      if (seed?.asset) {
        asset = await assets.fetch(new Request(new URL(seed.asset,request.url)));
        check(asset.ok,"Release unavailable",503);
      }
      const ref = catalog.remote(command.id);
      const stream = ref ? await getPackage(bucket, ref) : null;
      const item = storage.transactionSync(()=>catalog.download(command.id,ref?.token));
      const body = stream ?? asset?.body ?? item.bytes;
      return new Response(body,{headers:{...headers,"content-type":"application/octet-stream",
        "content-disposition":"attachment; filename*=UTF-8''"+encodeURIComponent(item.filename).replace(/['()*]/g,x=>"%"+x.charCodeAt(0).toString(16))}});
    }
    if (command.op === "releases") {
      return Response.json(catalog.releases(actor, command.id), {headers});
    }
    if (command.op === "rollback") {
      const result = storage.transactionSync(()=>catalog.rollback(actor, command));
      await collectRetired(catalog, bucket);
      return Response.json(result, {headers});
    }
    if (command.op === "token_create") {
      const rawToken = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
      const tokenHash = await digest(new TextEncoder().encode(rawToken));
      const prefix = rawToken.slice(0, 12);
      const created = storage.transactionSync(()=>catalog.createToken(actor, {
        tokenHash, prefix, label: command.label, scopes: command.scopes,
      }));
      return Response.json({ token: rawToken, ...created }, {headers});
    }
    if (command.op === "token_list") {
      return Response.json(catalog.listTokens(actor), {headers});
    }
    if (command.op === "token_revoke") {
      return Response.json(storage.transactionSync(()=>catalog.revokeToken(actor, command.prefix)), {headers});
    }
    if (command.op === "publish" && bucket) await scheduleSweep(storage);
    const result = storage.transactionSync(()=>catalog.write(actor,command));
    if (command.op === "publish") await collectRetired(catalog, bucket);
    return Response.json(result,{headers});
  } catch(error) {
    const status = error.status || 500;
    if (status >= 500) console.error("Launchpad request failed",error.message);
    return Response.json({error:status >= 500 ? "Store unavailable" : error.message},{headers,status});
  }
}
