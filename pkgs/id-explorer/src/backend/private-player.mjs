// #32516. One approved client, account catalog and private world per mount.
// The authenticated player gets a disclosure and bounded turns, never the
// operator API, caller selection, deployment configuration or checkpoints.
import { readBoundedJson } from "../bounded-body.mjs";
import { validPersonID } from "../linked-ids.mjs";
import { activeAccount, initializeControl } from "../namespace-state.mjs";
import { hostedWorld } from "./world.mjs";

const check = ok => { if (!ok) throw Error("backend-player-unavailable"); };
const key = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const headers = {
  "cache-control": "private, no-store", "referrer-policy": "no-referrer",
  "x-content-type-options": "nosniff", "cross-origin-resource-policy": "same-origin",
};

export function privateBackendPlayer({ accounts, origin, artifact, authority, ...options }) {
  check(new URL(origin).origin === origin && origin.startsWith("https://") && key(artifact) &&
    typeof authority?.allowed === "function" && typeof authority.admitted === "function");
  initializeControl(accounts.namespaces.sql);
  const seats = new Map();

  async function dispatch(request) {
    check(request.method === "POST" && request.url === origin + "/private/backend-player" &&
      request.headers.get("origin") === origin && !request.headers.has("authorization") &&
      request.headers.get("content-type")?.split(";")[0] === "application/json");
    const identity = await accounts.sessionInfo(request);
    check(validPersonID(identity?.id) && identity.root === identity.id);
    const message = await readBoundedJson(request, 8192);
    check(Array.isArray(message) && message.length === 3 && Array.isArray(message[2]));
    const [token, op, args] = message;
    const opening = op === "open";
    if (opening) check(token === null && args.length === 1 && args[0] === identity.id);
    const seat = opening ? { account: identity.id, hash: identity.sessionHash,
      expires: Math.min(identity.expires, Date.now() + 600000) } : seats.get(token);
    check(seat && !seat.busy && seat.hash === identity.sessionHash && seat.account === identity.id);
    const actor = { id: identity.id.slice(2), kind: "app", artifact };
    // This runs inside hostedWorld's transaction as well as before the
    // executor starts. A session lost during execution cannot commit.
    function current() {
      const live = accounts.links.identity(seat.hash);
      check(!request.signal.aborted && Date.now() < seat.expires && (opening || seats.get(token) === seat) &&
        live?.id === seat.account && live.root === seat.account && activeAccount(accounts.namespaces.sql, seat.account));
    }
    current();
    const world = hostedWorld({ ...options, authority: {
      admitted: (...args) => authority.admitted(...args),
      interval: manifest => authority.interval?.(manifest),
      region: instance => authority.region?.(instance),
      caller() { current(); return actor; },
      allowed(grant) {
        current();
        if (grant.action !== "join" && grant.action !== "meter") check(seat.joined === grant.version);
        return authority.allowed(grant) === true;
      },
    } });
    if (opening) {
      world.reviewJoin();
      const token = crypto.randomUUID();
      if (seats.size >= 256) seats.delete(seats.keys().next().value);
      seats.set(token, seat);
      return { token, account: seat.account };
    }

    seat.busy = true;
    try {
      if (op === "reviewJoin" && !args.length) {
        const disclosure = world.reviewJoin();
        seat.reviewed = disclosure.version;
        return disclosure;
      }
      let input = {};
      if (op === "join") {
        check(args.length === 1 && key(args[0]) && args[0] === seat.reviewed);
        input = { ack: args[0] };
      } else {
        check(key(seat.joined));
        if (op === "call") {
          check(args.length === 2 && Number.isSafeInteger(args[0]) && typeof args[1] === "string");
          input = { sequence: args[0], payload: args[1] };
        } else check((op === "view" || op === "leave") && !args.length);
      }
      const { status, turn, view } = await world.turn(op, input);
      current();
      if (status === "disclose") seat.reviewed = seat.joined = null;
      if (status === "join") seat.joined = seat.reviewed;
      if (status === "left") seats.delete(token);
      if (status === "view") return { status, view };
      if (status === "call" || status === "duplicate") return { status, turn };
      return { status };
    } finally {
      seat.busy = false;
    }
  }

  return Object.freeze({
    async fetch(request) {
      try {
        return Response.json(await dispatch(request), { headers });
      } catch {
        return Response.json({ error: "backend-player-unavailable" }, { status: 403, headers });
      }
    },
  });
}
