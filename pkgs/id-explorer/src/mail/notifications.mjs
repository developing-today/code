// Two authenticated origins, one private receipt ledger. This projection
// cannot fetch evidence, assert delivery, or perform a moderation action.
import { readBoundedJson } from "../bounded-body.mjs";
import { validPersonID } from "../linked-ids.mjs";
import { graphRecord, stableId } from "../namespace-registry.mjs";
import { activeAccount, initializeControl } from "../namespace-state.mjs";

export const notificationPath = "/private/mail-notifications";
const pmOrigin = "https://mail-review.internal";
const headers = { "cache-control":"private, no-store", "x-content-type-options":"nosniff",
  "cross-origin-resource-policy":"same-origin", "referrer-policy":"no-referrer" };
const refuse = () => new Response(null, {status:404, headers});
const pmHeaders = ["x-pm-review-token","x-mail-issuer","x-mail-subject"];
const token = value => typeof value === "string" && /^[!-~]{32,512}$/.test(value);
const principal = value => typeof value === "string" && /^[!-~]{1,128}$/.test(value);
const identifier = value => typeof value === "string" && stableId.test(value);
function requireValue(value) {
  if (!value) throw Error("Mail notifications unavailable");
}
function exact(object, keys) {
  return object && typeof object === "object" && !Array.isArray(object) &&
    Object.keys(object).length === keys.length && keys.every(k => Object.hasOwn(object,k));
}

function checkRoute(request, env) {
  const url = new URL(request.url);
  requireValue(env.MAIL_NOTIFICATION_GRANTS && request.method === "POST" &&
    request.url === url.origin + notificationPath && url.protocol === "https:" &&
    request.headers.get("content-type") === "application/json" &&
    !request.headers.has("authorization") && !request.headers.has("content-encoding"));
  if (url.origin === pmOrigin) {
    requireValue(!request.headers.has("cookie") && !request.headers.has("origin") &&
      pmHeaders.every(name => request.headers.has(name)));
    return "pm";
  }
  requireValue(url.origin === env.RUN_ISSUER_ORIGIN && request.headers.get("origin") === url.origin &&
    !pmHeaders.some(name => request.headers.has(name)));
  const cookies = (request.headers.get("cookie") ?? "").split(";").map(part => part.trim())
    .filter(part => part.startsWith("__Host-launchpad="));
  requireValue(cookies.length === 1 && /^__Host-launchpad=[a-f0-9]{64}$/.test(cookies[0]));
  return "id";
}

export async function routeNotifications(request, env) {
  try {
    checkRoute(request, env);
    const catalog = env.STORE.get(env.STORE.idFromName("catalog"));
    return await catalog.fetch(request);
  } catch { return refuse(); }
}

async function pmIdentity(request, env) {
  const expected = env.MAIL_PM_READER_TOKEN;
  const supplied = request.headers.get("x-pm-review-token");
  requireValue(token(expected) && token(supplied) && expected !== env.MAIL_RECEIPT_TOKEN);
  const hash = value => crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  requireValue(crypto.subtle.timingSafeEqual(await hash(expected), await hash(supplied)));
  return { issuer:request.headers.get("x-mail-issuer"), subject:request.headers.get("x-mail-subject") };
}

// Both bindings must refer to the same reviewed person. No implicit
// identity match by email, certificate, local nickname, or PM admin role.
function resolveGrant(env, session, pm) {
  const grants = JSON.parse(env.MAIL_NOTIFICATION_GRANTS);
  requireValue(Array.isArray(grants) && grants.length > 0 && grants.length <= 128);
  const actors = new Set(), subjects = new Set();
  let found;
  for (const entry of grants) {
    requireValue(exact(entry,["actor","issuer","subject","expiresAt"]));
    const {actor, issuer, subject, expiresAt} = entry;
    const pair = JSON.stringify([issuer,subject]);
    requireValue(validPersonID(actor) && principal(issuer) && principal(subject) &&
      !["tailscale-serve","loopback"].includes(issuer) && Number.isSafeInteger(expiresAt) &&
      !subjects.has(pair) && !actors.has(actor));
    actors.add(actor);
    subjects.add(pair);
    if (pm ? issuer === pm.issuer && subject === pm.subject : actor === session?.id && actor === session.root)
      found = entry;
  }
  requireValue(found && found.expiresAt > Date.now());
  return found;
}

const receipts = `FROM notification_events e
  JOIN mail_review_receipts m ON e.ref=m.ref AND e.at=m.at
  WHERE e.kind='dmca-email' AND e.classification='private'
    AND e.recipient IS NULL AND e.actor IS NULL`;

function project(sql, grant, packet) {
  const { actor, issuer, subject, expiresAt } = grant;
  const viewer = graphRecord({schema:"id.mail.viewer/v1",actor,issuer,subject,expiresAt}).id;
  const first = exact(packet,["op"]) && packet.op === "list";
  requireValue(first || packet?.viewer === viewer);
  const ready = sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='mail_review_receipts'").length;
  const sequence = id => {
    requireValue(ready && identifier(id));
    const row = sql("SELECT e.seq " + receipts + " AND e.id=?", id)[0];
    requireValue(row);
    return row.seq;
  };
  if (packet.op === "mark") {
    requireValue(exact(packet,["op","viewer","id","read"]) && typeof packet.read === "boolean");
    const { id, read } = packet;
    sequence(id);
    if (read) sql("INSERT OR IGNORE INTO notification_reads(owner,event,seen) VALUES(?,?,?)",actor,id,Date.now());
    else sql("DELETE FROM notification_reads WHERE owner=? AND event=?",actor,id);
    return {id,read};
  }
  requireValue(packet.op === "list" && (first || exact(packet,["op","viewer"]) ||
    exact(packet,["op","viewer","before"])));
  const before = Object.hasOwn(packet,"before") ? sequence(packet.before) : null;
  const rows = ready ? sql(`SELECT e.id,e.ref,e.at,
    EXISTS(SELECT 1 FROM notification_reads r WHERE r.owner=?1 AND r.event=e.id) AS seen
    ${receipts} AND (?2 IS NULL OR e.seq<?2) ORDER BY e.seq DESC LIMIT 21`,actor,before) : [];
  const items = rows.slice(0,20).map(({id,ref,at,seen}) => ({id,ref,at,read:!!seen}));
  return {viewer,items,next:rows.length > items.length ? items.at(-1).id : null};
}

export async function catalogNotifications(request, env, state, accounts, admit) {
  try {
    const site = checkRoute(request, env);
    requireValue(state.id.equals(env.STORE.idFromName("catalog")));
    const pm = site === "pm" ? await pmIdentity(request, env) : null;
    const packet = await readBoundedJson(request,1024);
    const session = pm ? null : await accounts.sessionInfo(request);
    const {sql,atomic} = accounts.namespaces;
    const grant = resolveGrant(env,session,pm);
    requireValue(admit(grant.actor) === true);
    const result = atomic(() => {
      initializeControl(sql);
      requireValue(!request.signal.aborted && grant.expiresAt > Date.now() && activeAccount(sql, grant.actor));
      if (!pm) {
        const live = accounts.links.identity(session.sessionHash);
        requireValue(session.expires > Date.now() && live?.id === grant.actor && live.root === grant.actor);
      }
      return project(sql,grant,packet);
    });
    return Response.json(result,{headers});
  } catch { return refuse(); }
}
