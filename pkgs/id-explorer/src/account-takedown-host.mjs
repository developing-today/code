// #32529–31. Construct once in the account catalog. Nothing in the
// browser selects an authority, signs as the home or sets a clearance.
import { AccountAdministration } from "./account-administration.mjs";
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";
import { CircleActivity } from "./circle-activity.mjs";
import { PublisherAccounts } from "./identity.mjs";
import { mailSource } from "./mail/account.mjs";
import { readMail } from "./mail/review.mjs";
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
function dispatch(intake, circles, administration, request, { actor, op, value }) {
  // A direct account session was admitted for actor. A nested command must
  // name that same actor even if the session changes during revalidation.
  if (administration && op === "administration" && value?.owner === actor)
    return administration.handle(request, value);
  if (circles) {
    if (op === "circle-choices") return circles.choices(request, value);
    if (op === "circle-topics") return circles.topics(request, value);
    if (op === "circle-open") return circles.open(request, intake.notifications, value);
  }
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

export function createTakedownHost(accounts, { origin, trust, admit, admitPublicLog = null,
  circleFollows = false, bindAdministration = null, mailboxes = null }) {
  if (!(accounts instanceof PublisherAccounts) || typeof admit !== "function" ||
    (bindAdministration !== null && typeof bindAdministration !== "function") ||
    typeof circleFollows !== "boolean" || (circleFollows &&
      (typeof trust?.canFollow !== "function" || typeof trust?.canReadActivity !== "function")) ||
    (admitPublicLog !== null && (typeof admitPublicLog !== "function" || typeof trust?.publicTarget !== "function")) ||
    new URL(origin).origin !== origin || new URL(origin).protocol !== "https:" ||
    !["key", "operator", "ceiling", "goodStanding", "subject", "evidence", "assess", "objectOwner",
      "reconsider"].every(name => typeof trust?.[name] === "function"))
    throw Error("Incomplete takedown host");

  // Bind the original authenticated session to the request. Shared catalog
  // instances may handle several accounts while signatures are pending.
  // Intake rechecks the active identity, authority and policy at commit.
  const sessions = new WeakMap();
  const bound = { namespaces: accounts.namespaces, links: accounts.links,
    sessionInfo: request => sessions.get(request) ?? null };
  // In Circles mode only an actual post can produce community activity.
  // Retained review receipts still use the independent trusted resolver.
  const circles = circleFollows ? new CircleActivity(bound, {
    ceiling: actor => trust.ceiling(actor),
    canFollow: (actor, kind, ref) => trust.canFollow(actor, kind, ref),
    canReadActivity: (actor, ref) => trust.canReadActivity(actor, ref),
    reviewSource: ref => trust.notificationSource?.(ref),
  }) : null;
  const intake = new TakedownIntake(bound, trust, circles?.bindings());
  const policy = new TakedownPolicy(accounts.namespaces);
  const source = mailboxes ? mailSource(accounts) : null;
  // One long-lived writer for both private surfaces and connected leases.
  // The optional server binding never comes from a request or a UI flag.
  const cases = Object.freeze({ prepareAccountDisposition: intake.prepareAccountDisposition.bind(intake) });
  const administration = bindAdministration?.(cases);
  if (bindAdministration && !AccountAdministration.serves(administration, accounts))
    throw Error("Mismatched account administration");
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
      if (!form && (packet.op === "mail-summary" || packet.op === "mail-file")) {
        // Streaming can outlive handle(). Bind only the original direct
        // session for each resolve and release it before awaiting mailbox I/O.
        const resolve = async id => {
          if (!current()) throw Error("Account changed");
          sessions.set(request, session);
          try {
            return await intake.notifications.handle(request, { op: "resolve", owner: session.id, id });
          } finally {
            sessions.delete(request);
          }
        };
        return await readMail({ mailboxes, source, trust, actor: session.id, resolve, current,
          op: packet.op, value: packet.value, headers });
      }
      sessions.set(request, session);
      const result = await (form ? submitTakedownForm(intake, request, packet) :
        dispatch(intake, circles, administration, request, packet));
      return current() ? Response.json(result, { headers }) : refuse(403);
    } catch (error) {
      return refuse(error instanceof BoundedBodyError ? error.status : 403);
    } finally {
      sessions.delete(request);
    }
  }
  // Server callbacks only. Neither the account dispatcher nor a public
  // reader can create events, supply message bodies or assert delivery.
  return Object.freeze({ handle, policy, ...cases,
    ...(circles && { indexCirclePost: circles.indexPost(intake.notifications) }),
    ...(typeof trust.notificationSource === "function" && { recordSource: ref => intake.notifications.recordSource(ref) }),
  });
}
