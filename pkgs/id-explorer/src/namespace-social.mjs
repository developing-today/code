// Private, live #32463 ranking inputs. Use only the authenticated reader's
// own directory and the accepted pair shared with a verified local owner.
import { validPersonID } from "./linked-ids.mjs";
import { matchesSignalOwner } from "./namespace-signals.mjs";
import { activeAccount, catalogRoot } from "./namespace-state.mjs";

function check(ok, code = "stale") {
  if (!ok) throw Object.assign(Error("Namespace search refused"), { code });
}

function relationship(sql, reader, owner) {
  if (reader === owner) return { own: true, friend: false, contact: false };
  // The social service creates both tables together on first use. An
  // unused directory is empty. Do not initialize it or scan any messages.
  const tables = sql("SELECT name FROM sqlite_master WHERE type='table' AND name IN ('social_edges','social_pairs')");
  if (tables.length === 0) return { own: false, friend: false, contact: false };
  check(tables.length === 2);
  const edge = sql("SELECT blocked FROM social_edges WHERE owner=? AND peer=?", reader, owner)[0];
  const [a, b] = [reader, owner].sort();
  const pair = sql("SELECT accepted FROM social_pairs WHERE a=? AND b=?", a, b)[0];
  check((!edge || edge.blocked === 0 || edge.blocked === 1) && (!pair || pair.accepted === 0 || pair.accepted === 1));
  // A block removes the pair. Never probe the peer's private block list.
  const friend = edge?.blocked !== 1 && pair?.accepted === 1;
  return { own: false, friend, contact: friend || edge?.blocked === 0 };
}

export async function socialReader(authority, trust, accounts, request) {
  const origin = new URL(request.url).origin;
  check(accounts.namespaces === authority && request.method === "POST" && origin.startsWith("https://") &&
    origin === trust.socialOrigin && request.headers.get("origin") === origin && !request.signal.aborted, "session");
  const session = await accounts.sessionInfo(request);
  const { sql } = authority, reader = session?.id;
  check(validPersonID(reader) && session.root === reader, "session");
  const observations = new Map();

  function active() {
    const current = accounts.links.identity(session.sessionHash);
    check(!request.signal.aborted && accounts.namespaces === authority && trust.socialOrigin === origin &&
      session.expires > Date.now() && current?.root === reader && current.id === reader && activeAccount(sql, reader));
  }

  function observe(facts) {
    const { namespace, era } = facts;
    const root = catalogRoot(sql, namespace);
    check(root?.era === era && root.freeze !== "full" && matchesSignalOwner(authority, facts, reader, root.owner));
    const owner = root.owner;
    if (owner.startsWith("group:")) return {};
    check(validPersonID(owner) && activeAccount(sql, owner) && trust.personalize?.(reader, namespace, owner) === true);
    return relationship(sql, reader, owner);
  }

  active();
  return {
    id: reader,
    read(facts, mode) {
      // A matching account spelling at a different home proves nothing
      // about local contacts. Never label live social data as pinned.
      if (facts.mirror) return null;
      check(mode === "live");
      active();
      const values = Object.freeze(observe(facts));
      observations.set(facts, values);
      return values;
    },
    current() {
      active();
      for (const [facts, values] of observations) {
        const next = observe(facts);
        check(next.own === values.own && next.friend === values.friend && next.contact === values.contact);
      }
      if (observations.size) active();
    },
  };
}
