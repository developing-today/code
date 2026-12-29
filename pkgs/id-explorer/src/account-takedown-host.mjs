// #32529–31. Construct once in the account catalog. Nothing in the
// browser selects an authority, signs as the home or sets a clearance.
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";
import { PublisherAccounts } from "./identity.mjs";
import { formPaths, submitTakedownForm } from "./takedown-form.mjs";
import { TakedownIntake } from "./takedown-intake.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";
import { reviewPath } from "./account-takedown-transport.mjs";

const headers = { "cache-control": "private, no-store", "referrer-policy": "no-referrer",
  "x-content-type-options": "nosniff", "cross-origin-resource-policy": "same-origin" };
const refuse = status => Response.json({ refused: true }, { status, headers });
const fields = (value, names) => value && typeof value === "object" && !Array.isArray(value) &&
  Object.keys(value).length === names.length && names.every(name => Object.hasOwn(value, name));

// Never dispatch arbitrary method names. In particular, peer ingestion,
// activity sources and policy queries are not account commands.
function dispatch(intake, request, op, value) {
  switch (op) {
    case "notifications": return intake.notifications.handle(request, value);
    case "queue": return intake.queue(request, value);
    case "pending": return intake.pending(request, value);
    case "reports": return intake.reports(request, value.id, value.page);
    case "history": return intake.decisions(request, value.id, value.page);
    case "reviews": return intake.reviews(request, value.id, value.page);
    case "contact": return intake.contact(request, value.id);
    case "logReview": return intake.logReview(request, value);
    case "notices": return intake.notices(request, value);
    case "peerNotices": return intake.peerNotices(request, value);
    case "deliverPeerNotice": return intake.deliverPeerNotice(request, value);
    case "accountReport": return intake.accountReport(request, value.id, value.after);
    case "reportUser": return intake.reportUser(request, value);
    case "reviewUser": return intake.reviewUser(request, value);
    case "decide": return intake.decide(request, value);
    case "moderate": return intake.moderate(request, value);
    case "review": return intake.review(request, value);
    default: throw Error("Unknown account command");
  }
}

export function createTakedownHost(accounts, { origin, trust, admit, admitPublicLog = null }) {
  if (!(accounts instanceof PublisherAccounts) || typeof admit !== "function" ||
    (admitPublicLog !== null && (typeof admitPublicLog !== "function" || typeof trust?.publicTarget !== "function")) ||
    new URL(origin).origin !== origin || new URL(origin).protocol !== "https:" ||
    !["key", "operator", "ceiling", "goodStanding", "subject", "evidence", "assess", "objectOwner",
      "reconsider"].every(name => typeof trust?.[name] === "function"))
    throw Error("Incomplete takedown host");

  // Bind the original authenticated session to the request. Shared catalog
  // instances may handle several accounts while signatures are pending.
  // Intake rechecks the active identity, authority and policy at commit.
  const sessions = new WeakMap();
  const intake = new TakedownIntake({ namespaces: accounts.namespaces, links: accounts.links,
    sessionInfo: request => sessions.get(request) ?? null }, trust);
  const policy = new TakedownPolicy(accounts.namespaces);
  async function handle(request) {
    const url = new URL(request.url);
    if (url.origin !== origin || url.hash) return refuse(404);
    // An explicit public budget and independent target projection are
    // required. Never consult login cookies or elevate an operator view.
    if (url.pathname === "/takedowns/log") {
      if (!admitPublicLog) return refuse(404);
      try {
        if (admitPublicLog() !== true) return refuse(429);
        return intake.publicLogResponse(request);
      } catch { return refuse(503); }
    }
    const form = url.pathname === formPaths.filing || url.pathname === formPaths.official;
    if (url.search || (!form && url.pathname !== reviewPath)) return refuse(404);
    if (request.method !== "POST") return refuse(405);
    if (request.headers.get("origin") !== origin) return refuse(403);
    if (request.headers.get("content-type")?.split(";")[0].trim().toLowerCase() !== "application/json")
      return refuse(415);
    try {
      const session = await accounts.sessionInfo(request);
      if (!session || session.id !== session.root) return refuse(403);
      if (admit(session.id) !== true) return refuse(429);
      const packet = await readBoundedJson(request, 100000);
      if (form ? !fields(packet, ["contact", "signed"]) : !fields(packet, ["actor", "op", "value"])) return refuse(400);
      // The claimed actor is only a stale-page guard. It confers no rights.
      const expected = form ? packet.signed?.event?.actor : packet.actor;
      const current = () => {
        const active = accounts.links.identity(session.sessionHash);
        return !request.signal.aborted && session.id === expected && session.expires > Date.now() &&
          active?.id === session.id && active.root === session.root;
      };
      if (!current()) return refuse(403);
      sessions.set(request, session);
      const result = await (form ? submitTakedownForm(intake, request, packet) :
        dispatch(intake, request, packet.op, packet.value));
      return current() ? Response.json(result, { headers }) : refuse(403);
    } catch (error) {
      return refuse(error instanceof BoundedBodyError ? error.status : 403);
    } finally {
      sessions.delete(request);
    }
  }
  return Object.freeze({ handle, policy });
}
