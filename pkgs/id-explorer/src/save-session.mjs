// A device can recover a private save without granting the page permission
// to publish, sign messages, use someone else's ID, or change a link.
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";
export const sessionPath = "/try/store/save-session";
const cookie = "__Host-id-saves";
const maxSaveAccessPerOwner = 8;
const maxSaveAccessGlobal = 16384;
const encoder = new TextEncoder();
const hex = bytes => Array.from(new Uint8Array(bytes),b=>b.toString(16).padStart(2,"0")).join("");
const random = () => hex(crypto.getRandomValues(new Uint8Array(32)));
const digest = async value => hex(await crypto.subtle.digest("SHA-256",encoder.encode(value)));
const decode = value => Uint8Array.from(value.match(/../g),b=>parseInt(b,16));
const valid = value => typeof value==="string" && /^[0-9a-f]{64}$/.test(value);
const response = (body,status=200,extra={})=>Response.json(body,{status,headers:{
  "cache-control":"private, no-store","x-content-type-options":"nosniff",...extra,
}});
const unauthorized = ()=>response({error:"Reopen this page to confirm the save ID."},401);
const ttl = 86400;

async function lookup(request,accounts) {
  const token = request.headers.get("cookie")?.match(/(?:^|;\s*)__Host-id-saves=([0-9a-f]{64})(?:;|$)/)?.[1];
  if (!token) return;
  // Deliberately never insert a save credential into web_sessions.
  const hash = await digest(token);
  if (!accounts.sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='save_access'").length) return;
  return accounts.sql("SELECT owner FROM save_access WHERE hash=? AND expires>?",hash,Date.now())[0]?.owner;
}

export async function saveActor(request,accounts) {
  const actor = await accounts.actor(request);
  if (!actor.guest) return actor;
  const owner = await lookup(request,accounts);
  return owner ? {id:owner,guest:false,admin:false} : actor;
}

export async function saveSession(request,accounts,admit) {
  const {origin} = new URL(request.url);
  if (request.method!=="POST" || request.headers.get("origin")!==origin ||
      request.headers.get("content-type")?.split(";")[0]!=="application/json") return response({},403);
  let command;
  try {
    command = await readBoundedJson(request, 1024);
  } catch (err) {
    if (err instanceof BoundedBodyError && err.status === 413) return response({}, 413);
    return response({}, 400);
  }
  if (!command || !["status","begin","finish"].includes(command.op)) return response({},400);
  const actor=await accounts.actor(request);
  if (command.op==="status") return response({account:actor.guest ? null : actor.id,device:await lookup(request,accounts) ?? null});
  if (!actor.guest) return response({error:"The active ID changed."},409);
  if (!admit()) return response({error:"Please retry in a minute."},429);
  const {id,op,ticket,signature}=command;
  if (!valid(id) || /^0+$/.test(id)) return unauthorized();
  const {sql}=accounts;
  sql("CREATE TABLE IF NOT EXISTS save_access(hash TEXT PRIMARY KEY, owner TEXT NOT NULL, expires INTEGER NOT NULL)");
  sql("CREATE INDEX IF NOT EXISTS save_expiry ON save_access(expires)");
  sql("CREATE TABLE IF NOT EXISTS save_challenge(ticket TEXT PRIMARY KEY, key TEXT NOT NULL, challenge TEXT NOT NULL, expires INTEGER NOT NULL)");
  sql("CREATE INDEX IF NOT EXISTS save_nonce_expiry ON save_challenge(expires)");
  const now=Date.now();
  sql("DELETE FROM save_access WHERE expires<=?",now);
  sql("DELETE FROM save_challenge WHERE expires<=?",now);
  if (op==="begin") {
    if (sql("SELECT count(*) AS n FROM save_challenge")[0].n>=2048) return response({},429);
    const ticket=random(), challenge="ID Launchpad private saves\n"+origin+"\n"+random();
    sql("INSERT INTO save_challenge VALUES(?,?,?,?)",ticket,id,challenge,now+90000);
    return response({ticket,challenge});
  }
  if (!valid(ticket) || typeof signature!=="string" || !/^[a-f0-9]{128}$/.test(signature))
    return unauthorized();
  const row=sql("DELETE FROM save_challenge WHERE ticket=? AND key=? AND expires>? RETURNING challenge",ticket,id,now)[0];
  if (!row || !row.challenge.startsWith("ID Launchpad private saves\n"+origin+"\n")) return unauthorized();
  try {
    const key=await crypto.subtle.importKey("raw",decode(id),"Ed25519",false,["verify"]);
    if (!await crypto.subtle.verify("Ed25519",key,decode(signature),encoder.encode(row.challenge))) return unauthorized();
  } catch { return unauthorized(); }
  const token=random(), owner="u-"+id;
  const ownerRows = sql("SELECT hash FROM save_access WHERE owner=? ORDER BY expires DESC", owner);
  for (const stale of ownerRows.slice(maxSaveAccessPerOwner - 1)) {
    sql("DELETE FROM save_access WHERE hash=?", stale.hash);
  }
  if (sql("SELECT count(*) AS n FROM save_access")[0].n >= maxSaveAccessGlobal) {
    return response({error:"Please retry in a minute."},429);
  }
  sql("INSERT INTO save_access VALUES(?,?,?)",await digest(token),owner,now+ttl*1000);
  return response({device:owner},200,{"set-cookie":cookie+"="+token+"; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age="+ttl});
}
