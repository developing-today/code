import { validPersonID } from "../linked-ids.mjs";

const principal = value => typeof value === "string" && /^[!-~]{1,128}$/.test(value);
function requireValue(value) {
  if (!value) throw Error("Mail notifications unavailable");
}
function exact(object, keys) {
  return object && typeof object === "object" && !Array.isArray(object) &&
    Object.keys(object).length === keys.length && keys.every(k => Object.hasOwn(object,k));
}

// Both bindings must refer to the same reviewed person. No implicit
// identity match by email, certificate, local nickname, or PM admin role.
export function reviewedGrants(env) {
  const grants = JSON.parse(env.MAIL_NOTIFICATION_GRANTS);
  requireValue(Array.isArray(grants) && grants.length > 0 && grants.length <= 128);
  const actors = new Set(), subjects = new Set();
  for (const entry of grants) {
    requireValue(exact(entry,["actor","issuer","subject","expiresAt"]));
    const {actor, issuer, subject, expiresAt} = entry;
    const pair = JSON.stringify([issuer,subject]);
    requireValue(validPersonID(actor) && principal(issuer) && principal(subject) &&
      !/^(tailscale-serve|loopback|mtls)$/i.test(issuer) && Number.isSafeInteger(expiresAt) &&
      !subjects.has(pair) && !actors.has(actor));
    actors.add(actor);
    subjects.add(pair);
  }
  return grants;
}

export function resolveGrant(env, session, pm) {
  let found;
  for (const entry of reviewedGrants(env)) {
    const {actor, issuer, subject} = entry;
    if (pm ? issuer === pm.issuer && subject === pm.subject : actor === session?.id && actor === session.root)
      found = entry;
  }
  requireValue(found && found.expiresAt > Date.now());
  return found;
}
